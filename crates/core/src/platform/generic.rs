use super::*;
use crate::error::{Error, IoExt, Result};
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

const EPOCH_DIFF: i64 = 116_444_736_000_000_000;

pub fn presence(path: &Path) -> Presence {
    match fs::metadata(path) {
        Ok(m) if m.is_dir() => Presence::Dir,
        Ok(_) => Presence::File,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Presence::Missing,
        Err(_) => Presence::Denied,
    }
}

fn convert(m: &fs::Metadata) -> Meta {
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| EPOCH_DIFF + (d.as_nanos() / 100) as i64);
    Meta {
        is_dir: m.is_dir(),
        size: m.len(),
        mtime,
        ctime: 0,
        id: None,
        is_link: m.file_type().is_symlink(),
        is_remote: false,
    }
}

pub fn meta(path: &Path) -> Result<Meta> {
    Ok(convert(&fs::symlink_metadata(path).at(path)?))
}

pub fn list_dir(path: &Path, each: &mut dyn FnMut(Entry)) -> Result<()> {
    for e in fs::read_dir(path).at(path)?.flatten() {
        if let Ok(m) = e.metadata() {
            each(Entry { name: e.file_name().to_string_lossy().into_owned(), meta: convert(&m) });
        }
    }
    Ok(())
}

pub fn path_by_id(_: &Path, _: u64) -> Option<PathBuf> {
    None
}
pub fn volume(_: &Path) -> Option<Volume> {
    None
}
pub fn volumes() -> Vec<Volume> {
    vec![]
}
pub fn journal_position(_: &Path) -> Result<(JournalPos, i64)> {
    Err(Error::Unsupported("change journal".into()))
}
pub fn read_journal(_: &Path, _: JournalPos, _: &mut dyn FnMut(JournalRecord)) -> Result<JournalPos> {
    Err(Error::Unsupported("change journal".into()))
}
pub fn open_guarded(path: &Path) -> Result<fs::File> {
    fs::File::open(path).at(path)
}
pub fn replace_file(target: &Path, replacement: &Path) -> Result<()> {
    if let Ok(m) = fs::metadata(target) {
        fs::set_permissions(replacement, m.permissions()).at(replacement)?;
    }
    fs::rename(replacement, target).at(target)
}
pub fn rename_new(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        return Err(Error::Refused(format!("{} already exists", to.display())));
    }
    fs::rename(from, to).at(from)
}
pub fn free_space(_: &Path) -> Option<u64> {
    None
}
pub fn running_processes() -> Vec<String> {
    vec![]
}
pub fn lower_thread_priority() {}
pub fn read_shortcut(_: &Path) -> Result<Shortcut> {
    Err(Error::Unsupported("shortcuts".into()))
}
pub fn write_shortcut(_: &Path, _: &Path, _: Option<&str>, _: Option<&str>, _: Option<&str>) -> Result<()> {
    Err(Error::Unsupported("shortcuts".into()))
}
pub fn link_count(_: &Path) -> Result<u32> {
    Ok(1)
}
pub fn shortcut_folders() -> Vec<(PathBuf, bool)> {
    vec![]
}
