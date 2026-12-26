//! `pathrescue-cli`: scriptable access to the same engine the desktop app uses.

use clap::{Parser, Subcommand};
use pathrescue_core::analysis::{Analysis, Rescue, Selection, Status};
use pathrescue_core::env::Env;
use pathrescue_core::index::{Control, ScanOptions};
use pathrescue_core::repair::{CellEdit, Fix, Op, Plan, State};
use pathrescue_core::settings::Settings;
use pathrescue_core::Result;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "pathrescue-cli", version, about = "Find and safely repair references to moved files and folders")]
struct Cli {
    /// Use another user profile folder instead of the current user's.
    #[arg(long, global = true, value_name = "DIR")]
    home: Option<PathBuf>,
    /// Keep the index and backups in this folder.
    #[arg(long, global = true, value_name = "DIR")]
    data_dir: Option<PathBuf>,
    /// Print JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Index folders so that moved items can be found (incremental)
    Index {
        /// Folders to index; remembered for later runs
        roots: Vec<PathBuf>,
        /// Re-read every folder
        #[arg(long)]
        full: bool,
    },
    /// List broken references and possible new locations
    Check,
    /// Suggest new locations for one path
    Find { path: String },
    /// Show what a repair would change; add --yes to perform it
    Repair {
        #[arg(long)]
        adapter: String,
        #[arg(long)]
        old: PathBuf,
        #[arg(long)]
        new: PathBuf,
        /// Apply the changes instead of only showing them
        #[arg(long)]
        yes: bool,
    },
    /// Replay the change journal and list recorded moves
    Moves,
    /// List repairs
    History,
    /// Undo a repair
    Restore { id: String },
    /// List adapters and what they detected
    Adapters,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn print_json(v: &impl serde::Serialize) {
    println!("{}", serde_json::to_string_pretty(v).expect("serialisable"));
}

fn run(cli: Cli) -> Result<ExitCode> {
    let mut rescue = Rescue::new(cli.home.as_deref().map_or_else(Env::system, Env::at));
    if let Some(d) = cli.data_dir {
        rescue.data_dir = d;
    }
    let store = rescue.store()?;
    let mut settings = Settings::load(&store)?;
    let control = Control::default();
    match cli.command {
        Command::Index { roots, full } => {
            if !roots.is_empty() {
                settings.roots = roots.into_iter().map(|r| std::path::absolute(&r).unwrap_or(r)).collect();
                settings.save(&store)?;
                settings = Settings::load(&store)?;
                store.retain_roots(&settings.roots)?;
            }
            let mut opt = ScanOptions::new(settings.roots.clone());
            opt.excludes = settings.excludes.clone();
            opt.full = full;
            let r = store.scan(&opt, &control, &mut |_| {})?;
            if cli.json {
                print_json(&r);
            } else {
                println!(
                    "{} entries read in {} folders ({} unchanged), {} added, {} removed, {} moved, {} not accessible, {:.1} s",
                    r.progress.entries, r.progress.dirs, r.progress.unchanged_dirs, r.added, r.removed, r.moved,
                    r.progress.denied, r.millis as f64 / 1000.0
                );
            }
        }
        Command::Check => {
            let _ = store.poll_moves(&control)?;
            let a = rescue.analyze(&store, &settings, &control, &mut |_| {})?;
            let broken = a.issues.iter().any(|i| i.status == Status::Broken);
            if cli.json {
                print_json(&a);
            } else {
                print_analysis(&a);
            }
            return Ok(ExitCode::from(broken as u8));
        }
        Command::Find { path } => {
            let m = rescue.suggest(&store, &path)?;
            if cli.json {
                print_json(&m);
            } else {
                for c in m.candidates {
                    println!("{:?}\t{}\t{}", c.level, c.points, c.path.display());
                }
            }
        }
        Command::Repair { adapter, old, new, yes } => {
            let plans = rescue.plan(&settings, vec![Selection { adapter, fix: Fix { old, new } }])?;
            let engine = rescue.engine();
            for p in plans {
                if cli.json && !yes {
                    print_json(&p);
                } else if !yes {
                    print_plan(&p);
                    println!("\nNothing was changed. Run again with --yes to apply.");
                } else {
                    let r = engine.apply(&p)?;
                    if cli.json {
                        print_json(&r);
                    } else {
                        println!("Repaired. To undo: pathrescue-cli restore {}", r.id);
                    }
                }
            }
        }
        Command::Moves => {
            let r = store.poll_moves(&control)?;
            let moves = store.moves(500)?;
            if cli.json {
                print_json(&moves);
            } else {
                for m in moves {
                    println!("{}\t{} -> {}", m.method, m.old_path.display(), m.new_path.display());
                }
            }
            for p in r.needs_rescan {
                eprintln!("note: {} needs `pathrescue-cli index` to catch up", p.display());
            }
        }
        Command::History => {
            let h = rescue.engine().history()?;
            if cli.json {
                print_json(&h);
            } else {
                for r in h {
                    println!("{}\t{:?}\t{}\t{} changes", r.id, r.state, r.adapter, r.ops);
                }
            }
        }
        Command::Restore { id } => {
            let r = rescue.engine().rollback(&id)?;
            if cli.json {
                print_json(&r);
            } else {
                println!("{:?}", r.state);
                r.conflicts.iter().for_each(|c| println!("  {c}"));
            }
            return Ok(ExitCode::from((r.state != State::RolledBack) as u8));
        }
        Command::Adapters => {
            let (v, problems) = rescue.adapter_status(&settings);
            if cli.json {
                print_json(&v);
            } else {
                for a in v {
                    let on = if a.enabled { "on" } else { "off" };
                    let found = if a.detection.installed { "detected" } else { "-" };
                    println!("{:<16}{on:<5}{found:<10}{}", a.info.id, a.info.name);
                }
            }
            for p in problems {
                eprintln!("note: {}: {}", p.path.display(), p.message);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn print_analysis(a: &Analysis) {
    for i in &a.issues {
        println!("[{}] {:?} {}", i.adapter, i.status, i.path.display());
        for c in i.matches.candidates.iter().take(3) {
            println!("    {:?}: {}", c.level, c.path.display());
        }
    }
    for s in &a.adapters {
        println!("{}: {} references, {} broken", s.id, s.references, s.broken);
        for p in &s.problems {
            println!("    problem: {}", p.message);
        }
    }
}

fn print_plan(p: &Plan) {
    let change = |place: &str, old: &str, new: &str| println!("    {place}\n      - {old}\n      + {new}");
    for op in &p.ops {
        match op {
            Op::EditText { path, edits, .. } => {
                println!("edit {}", path.display());
                edits.iter().take(20).for_each(|e| change(&e.locator, &e.old, &e.new));
                if edits.len() > 20 {
                    println!("    ... and {} more", edits.len() - 20);
                }
            }
            Op::EditShortcut { path, target, working_dir, icon } => {
                println!("edit {}", path.display());
                for (n, c) in [("target", target), ("working directory", working_dir), ("icon", icon)] {
                    if let Some(c) = c {
                        change(n, &c.old, &c.new);
                    }
                }
            }
            Op::EditSqlite { path, cells } => {
                println!("update {}", path.display());
                for c in cells {
                    let place = format!("{}.{} [{}]", c.table, c.column, c.key);
                    match &c.edit {
                        CellEdit::Value(v) => change(&place, &v.old, &v.new),
                        CellEdit::Json(e) => {
                            e.iter().for_each(|e| change(&format!("{place}{}", e.locator), &e.old, &e.new))
                        }
                    }
                }
            }
            Op::CreateDir { path } => println!("create folder {}", path.display()),
            Op::Rename { from, to } => println!("move {}\n  to {}", from.display(), to.display()),
            Op::RemoveDir { path } => println!("remove folder if empty {}", path.display()),
        }
    }
    for n in &p.notes {
        println!("note: {} {}", n.code, n.arg);
    }
}
