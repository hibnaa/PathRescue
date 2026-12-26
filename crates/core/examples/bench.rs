//! Measures the core on synthetic files. Usage: `cargo run --release --example bench -- <files> [folder]`
//! Prints one JSON object. The folder is created by this program and removed at the end.

#[cfg(windows)]
fn main() {
    imp::main()
}
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod imp {
    use pathrescue_core::formats::{Format, TextEdit};
    use pathrescue_core::identity::Hints;
    use pathrescue_core::index::{Control, ScanOptions};
    use pathrescue_core::repair::{Engine, Fix, Op};
    use pathrescue_core::{paths, platform, Store};
    use serde_json::{json, Map, Value};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::Instant;
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, GetProcessTimes, IO_COUNTERS};

    struct Usage {
        cpu_ms: f64,
        read: u64,
        written: u64,
        peak_mb: f64,
    }

    fn usage() -> Usage {
        unsafe {
            let p = GetCurrentProcess();
            let mut m = PROCESS_MEMORY_COUNTERS::default();
            let _ = K32GetProcessMemoryInfo(p, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
            let mut io = IO_COUNTERS::default();
            let _ = GetProcessIoCounters(p, &mut io);
            let mut t = [FILETIME::default(); 4];
            let [a, b, c, d] = &mut t;
            let _ = GetProcessTimes(p, a, b, c, d);
            let ms = |f: FILETIME| (((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64) as f64 / 1e4;
            Usage {
                cpu_ms: ms(t[2]) + ms(t[3]),
                read: io.ReadTransferCount,
                written: io.WriteTransferCount,
                peak_mb: m.PeakWorkingSetSize as f64 / 1048576.0,
            }
        }
    }

    fn round(v: f64) -> f64 {
        (v * 10.0).round() / 10.0
    }

    struct Out(Map<String, Value>);
    impl Out {
        fn measure<T>(&mut self, name: &str, f: impl FnOnce() -> T) -> T {
            let (a, t) = (usage(), Instant::now());
            let r = f();
            let ms = t.elapsed().as_secs_f64() * 1e3;
            let b = usage();
            self.0.insert(
                name.into(),
                json!({"ms": round(ms), "cpu_ms": round(b.cpu_ms - a.cpu_ms), "read_mb": round((b.read - a.read) as f64 / 1048576.0),
                       "written_mb": round((b.written - a.written) as f64 / 1048576.0), "peak_mb": round(b.peak_mb)}),
            );
            eprintln!("{name}: {ms:.0} ms");
            r
        }
    }

    const PER_DIR: usize = 20;
    const EXT: [&str; 5] = ["rs", "txt", "png", "json", "md"];

    /// 20 files per folder, 25 folders per project; a tenth of the names repeats everywhere.
    fn dir_of(root: &Path, d: usize) -> PathBuf {
        root.join(format!("area{:03}", d / 2500))
            .join(format!("project{:05}", d / 25))
            .join(format!("part{:02}", d % 25))
    }
    fn name_of(i: usize) -> String {
        match i % 10 {
            0 => ["README.md", "index.txt"][i / 10 % 2].into(),
            _ => format!("file{i:07}.{}", EXT[i % 5]),
        }
    }

    pub fn main() {
        let mut args = std::env::args().skip(1);
        let n: usize = args.next().and_then(|a| a.parse().ok()).expect("number of files");
        let parent = args.next().map_or_else(std::env::temp_dir, PathBuf::from);
        let t = tempfile::Builder::new().prefix("pathrescue-bench-").tempdir_in(parent).unwrap();
        let base = paths::parse(t.path().canonicalize().unwrap().to_str().unwrap()).unwrap().path;
        let (root, data) = (base.join("files"), base.join("data"));
        let dirs = n / PER_DIR;
        let mut out = Out(Map::new());

        let threads = 8;
        out.measure("create_files", || {
            std::thread::scope(|s| {
                for w in 0..threads {
                    let root = &root;
                    s.spawn(move || {
                        for d in (w..dirs).step_by(threads) {
                            let dir = dir_of(root, d);
                            fs::create_dir_all(&dir).unwrap();
                            for i in d * PER_DIR..(d + 1) * PER_DIR {
                                fs::write(dir.join(name_of(i)), &b"0123456789abcdef0123456789abcdef"[..i % 32])
                                    .unwrap();
                            }
                        }
                    });
                }
            })
        });

        let c = Control::default();
        let scan = |full: bool| {
            let mut o = ScanOptions::new(vec![root.clone()]);
            o.full = full;
            Store::open(&data).unwrap().scan(&o, &c, &mut |_| {}).unwrap()
        };
        out.measure("first_index", || scan(false));
        let stats = Store::open(&data).unwrap().index_stats().unwrap();
        out.measure("rescan_unchanged", || scan(false));
        out.measure("rescan_full", || scan(true));

        let store = Store::open(&data).unwrap();
        out.measure("poll_without_changes_x100", || (0..100).for_each(|_| drop(store.poll_moves(&c).unwrap())));

        // Move 100 folders (or as many as there are) to a new place and recover the moves by file id.
        let moved = 100.min(dirs / 2);
        fs::create_dir_all(root.join("moved")).unwrap();
        let pairs: Vec<(PathBuf, PathBuf)> = (0..moved)
            .map(|k| (dir_of(&root, k * (dirs / moved)), root.join("moved").join(format!("part-{k}"))))
            .collect();
        scan(false);
        pairs.iter().for_each(|(a, b)| fs::rename(a, b).unwrap());
        let r = out.measure("recover_100_moved_folders", || store.poll_moves(&c).unwrap());
        out.0.insert("moves_found".into(), json!([r.moves.len(), moved]));
        scan(false);

        let queries = 1000.min(n / 2);
        let step = n / queries;
        out.measure("lookup_1000_paths", || {
            for k in 0..queries {
                let i = k * step;
                let _ = store.entry_at(&dir_of(&root, i / PER_DIR).join(name_of(i))).unwrap();
            }
        });
        // Links to files that were moved with their folder, and links to files nobody has seen.
        let missing: Vec<PathBuf> = (0..queries)
            .map(|k| match k % 2 {
                0 => pairs[k / 2 % moved].0.join(name_of((k / 2 % moved) * (dirs / moved) * PER_DIR + k / 2 / moved)),
                _ => PathBuf::from(format!(r"C:\Gone\place{k}\{}", name_of(k * step + k % 10))),
            })
            .collect();
        let hit = out.measure("match_1000_broken_links", || {
            let f = |p: &PathBuf| store.find_matches(p, &Hints::default(), &[]).unwrap();
            missing.iter().filter(|p| f(p).preselected().is_some()).count()
        });
        out.0.insert("matched_with_proof".into(), json!([hit, queries.div_ceil(2)]));

        // A repair of 200 session logs of 1 MB, with journal, backups and verification.
        let logs = base.join("logs");
        fs::create_dir_all(&logs).unwrap();
        let line = format!("{{\"cwd\":\"C:\\\\Old\",\"text\":\"{}\"}}\n", "x".repeat(1000));
        let ops: Vec<Op> = (0..200)
            .map(|i| {
                let p = logs.join(format!("{i}.jsonl"));
                fs::write(&p, line.repeat(1000)).unwrap();
                let edits = (0..1000).map(|l| TextEdit {
                    locator: format!("L{l}/cwd"),
                    old: "C:\\Old".into(),
                    new: "C:\\Windows".into(),
                });
                Op::EditText { path: p, format: Format::Jsonl, keep_mtime: true, edits: edits.collect() }
            })
            .collect();
        let engine = Engine::new(&data).with_processes(Vec::new);
        let fix = Fix { old: "C:\\Old".into(), new: "C:\\Windows".into() };
        let plan = engine.seal("bench", vec![fix], ops, vec![], vec![]).unwrap();
        let rec = out.measure("repair_200_logs_of_1_mb", || engine.apply(&plan).unwrap());
        out.measure("restore_200_logs_of_1_mb", || engine.rollback(&rec.id).unwrap());

        out.0.insert("entries".into(), json!(stats.entries));
        out.0.insert("database_mb".into(), json!(round(stats.db_bytes as f64 / 1048576.0)));
        out.0.insert(
            "volumes".into(),
            json!(platform::volumes().into_iter().map(|v| v.file_system).collect::<Vec<_>>()),
        );
        out.0.insert("logical_cpus".into(), json!(std::thread::available_parallelism().map_or(0, |n| n.get())));
        println!("{}", serde_json::to_string_pretty(&out.0).unwrap());
    }
}
