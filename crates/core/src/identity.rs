//! What a file or folder looked like while it still existed.

use crate::error::{IoExt, Result};
use crate::platform::{self, FileId, Presence};
use crate::store::{now, Store};
use crate::{git, paths};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Facts about a missing path, from the application that refers to it or from earlier sightings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Hints {
    pub is_dir: Option<bool>,
    pub size: Option<u64>,
    pub mtime: Option<i64>,
    pub ctime: Option<i64>,
    pub id: Option<FileId>,
    pub hash: Option<String>,
    pub git_remote: Option<String>,
    pub git_commit: Option<String>,
    /// Relative paths that existed below a folder.
    #[serde(default)]
    pub children: Vec<String>,
    /// Name and [`partial_hash`] of some files directly inside a folder.
    #[serde(default)]
    pub samples: Vec<(String, String)>,
}

const MAX_SAMPLES: usize = 8;

impl Hints {
    /// Fills gaps from another source; existing facts win.
    pub fn merge(&mut self, o: Hints) {
        fn fill<T>(a: &mut Option<T>, b: Option<T>) {
            if a.is_none() {
                *a = b;
            }
        }
        fill(&mut self.is_dir, o.is_dir);
        fill(&mut self.size, o.size);
        fill(&mut self.mtime, o.mtime);
        fill(&mut self.ctime, o.ctime);
        fill(&mut self.id, o.id);
        fill(&mut self.hash, o.hash);
        fill(&mut self.git_remote, o.git_remote);
        fill(&mut self.git_commit, o.git_commit);
        if self.samples.is_empty() {
            self.samples = o.samples;
        }
        for c in o.children {
            if self.children.len() >= 64 {
                break;
            }
            if !self.children.contains(&c) {
                self.children.push(c);
            }
        }
    }
}

const SAMPLE: u64 = 64 * 1024;

/// Hash of the size, the first and the last 64 KiB. Files up to 128 KiB are covered completely.
pub fn partial_hash(path: &Path) -> Result<String> {
    let mut f = File::open(path).at(path)?;
    let len = f.metadata().at(path)?.len();
    let mut h = blake3::Hasher::new();
    h.update(&len.to_le_bytes());
    let mut buf = Vec::with_capacity(SAMPLE as usize);
    f.by_ref().take(SAMPLE).read_to_end(&mut buf).at(path)?;
    h.update(&buf);
    if len > SAMPLE {
        f.seek(SeekFrom::Start(len.saturating_sub(SAMPLE).max(SAMPLE))).at(path)?;
        buf.clear();
        f.take(SAMPLE).read_to_end(&mut buf).at(path)?;
        h.update(&buf);
    }
    Ok(h.finalize().to_hex().to_string())
}

pub fn full_hash(path: &Path) -> Result<String> {
    let mut h = blake3::Hasher::new();
    let f = File::open(path).at(path)?;
    h.update_reader(f).at(path)?;
    Ok(h.finalize().to_hex().to_string())
}

pub fn describe(path: &Path) -> Result<Hints> {
    let m = platform::meta(path)?;
    let mut h = Hints { is_dir: Some(m.is_dir), ctime: Some(m.ctime), id: m.id, ..Default::default() };
    if m.is_dir {
        if let Some(r) = git::read(path) {
            h.git_remote = r.remote;
            h.git_commit = r.head;
        }
        let mut names = vec![];
        let mut files = vec![];
        platform::list_dir(path, &mut |e| {
            // Tiny files are often equal by chance.
            if !e.meta.is_dir && !e.meta.is_link && !e.meta.is_remote && e.meta.size >= 256 {
                files.push(e.name.clone());
            }
            names.push(e.name);
        })?;
        files.sort();
        files.truncate(MAX_SAMPLES);
        h.samples = files.into_iter().filter_map(|n| partial_hash(&path.join(&n)).ok().map(|x| (n, x))).collect();
        names.sort();
        names.truncate(64);
        h.children = names;
    } else {
        h.size = Some(m.size);
        h.mtime = Some(m.mtime);
        if !m.is_remote && !m.is_link {
            h.hash = partial_hash(path).ok();
        }
    }
    Ok(h)
}

impl Store {
    /// Records the identity of a path that applications refer to, so it can be recognised later.
    pub fn remember(&self, path: &Path) -> Result<()> {
        let key = paths::key(path);
        let m = platform::meta(path)?;
        let prev: Option<(Option<i64>, Option<i64>, i64)> = self
            .conn
            .prepare_cached("SELECT size,mtime,seen_at FROM known WHERE key=?")?
            .query_row([&key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        if let Some((size, mtime, seen)) = prev {
            let same =
                if m.is_dir { now() - seen < 24 * 3600 } else { size == Some(m.size as i64) && mtime == Some(m.mtime) };
            if same {
                return Ok(());
            }
        }
        let h = describe(path)?;
        self.conn.prepare_cached("INSERT OR REPLACE INTO known VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)")?.execute(
            params![
                key,
                path.to_string_lossy(),
                m.is_dir,
                h.id.map(|i| i.volume as i64),
                h.id.map(|i| i.id as i64),
                h.size.map(|v| v as i64),
                h.mtime,
                h.ctime,
                h.hash,
                h.git_remote,
                h.git_commit,
                serde_json::to_string(&h.children).expect("strings"),
                now()
            ],
        )?;
        self.conn.prepare_cached("DELETE FROM samples WHERE key=?")?.execute([&key])?;
        for (name, hash) in &h.samples {
            self.conn.prepare_cached("INSERT INTO samples VALUES(?,?,?)")?.execute([&key, name, hash])?;
        }
        Ok(())
    }

    /// Everything PathRescue itself knows about a path that may no longer exist.
    pub fn recall(&self, path: &Path) -> Result<Hints> {
        let mut h: Hints = self
            .conn
            .prepare_cached(
                "SELECT is_dir,volume,fid,size,mtime,ctime,hash,remote,head,children FROM known WHERE key=?",
            )?
            .query_row([paths::key(path)], |r| {
                let id = match (r.get::<_, Option<i64>>(1)?, r.get::<_, Option<i64>>(2)?) {
                    (Some(v), Some(i)) => Some(FileId { volume: v as u32, id: i as u64 }),
                    _ => None,
                };
                Ok(Hints {
                    is_dir: r.get(0)?,
                    id,
                    size: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                    mtime: r.get(4)?,
                    ctime: r.get(5)?,
                    hash: r.get(6)?,
                    git_remote: r.get(7)?,
                    git_commit: r.get(8)?,
                    children: serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default(),
                    samples: vec![],
                })
            })
            .optional()?
            .unwrap_or_default();
        h.samples = self
            .conn
            .prepare_cached("SELECT name,hash FROM samples WHERE key=? ORDER BY name")?
            .query_map([paths::key(path)], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if let Some(id) = self.entry_at(path)? {
            let from_index = self
                .conn
                .prepare_cached("SELECT kind,size,mtime,ctime,volume,fid FROM entries WHERE id=?")?
                .query_row([id], |r| {
                    let dir = r.get::<_, i64>(0)? == 1;
                    let fid: i64 = r.get(5)?;
                    Ok(Hints {
                        is_dir: Some(dir),
                        size: if dir { None } else { Some(r.get::<_, i64>(1)? as u64) },
                        mtime: if dir { None } else { r.get(2)? },
                        ctime: r.get(3)?,
                        id: (fid != 0).then_some(FileId { volume: r.get::<_, i64>(4)? as u32, id: fid as u64 }),
                        ..Default::default()
                    })
                })?;
            let children = self.child_names(id, 64)?;
            let repo: Option<(Option<String>, Option<String>)> = self
                .conn
                .query_row("SELECT remote,head FROM repos WHERE entry=?", [id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            let (git_remote, git_commit) = repo.unwrap_or_default();
            h.merge(Hints { children, git_remote, git_commit, ..from_index });
        }
        Ok(h)
    }
}

/// True if the path exists right now, in the expected form.
pub fn exists_as(path: &Path, is_dir: Option<bool>) -> bool {
    match platform::presence(path) {
        Presence::Dir => is_dir != Some(false),
        Presence::File => is_dir != Some(true),
        _ => false,
    }
}
