//! Everything that depends on the operating system.
//!
//! The Windows implementation is complete. The generic one supports scanning and text repairs so
//! that the crate builds and its logic can be tested elsewhere; file identities, change journals
//! and shortcuts are reported as unavailable there.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
mod generic;
#[cfg(not(windows))]
pub use generic::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    File,
    Dir,
    Missing,
    /// The drive or share itself is not available, so nothing can be said about the path.
    Offline,
    Denied,
}

/// Identity of a file on a volume. Only meaningful on file systems with persistent identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileId {
    pub volume: u32,
    pub id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub is_dir: bool,
    pub size: u64,
    /// Windows FILETIME ticks (100 ns since 1601), which is what applications store as well.
    pub mtime: i64,
    pub ctime: i64,
    pub id: Option<FileId>,
    /// Junction, symbolic link or another entry that redirects elsewhere.
    pub is_link: bool,
    /// Reading the content would trigger a download (OneDrive and similar).
    pub is_remote: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub meta: Meta,
}

#[derive(Debug, Clone, Serialize)]
pub struct Volume {
    pub root: PathBuf,
    pub serial: u32,
    pub file_system: String,
    /// NTFS and ReFS keep file identifiers across renames; FAT family does not.
    pub persistent_ids: bool,
    pub fixed: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct JournalPos {
    pub journal: u64,
    pub usn: i64,
}

#[derive(Debug, Clone, Copy)]
pub struct JournalRecord {
    pub file: u64,
    pub parent: u64,
    pub reason: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Shortcut {
    pub target: String,
    pub working_dir: String,
    pub arguments: String,
    pub icon: String,
    pub description: String,
    /// Size and times of the target as recorded when the shortcut was last saved.
    pub size: Option<u64>,
    pub mtime: Option<i64>,
    pub ctime: Option<i64>,
    pub is_dir: Option<bool>,
}
