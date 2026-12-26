use crate::error::{Error, Result};
use crate::index::{distinct_roots, DEFAULT_EXCLUDES};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// `system`, `en` or `tr`.
    pub language: String,
    /// Folders searched for moved files and watched for moves.
    pub roots: Vec<PathBuf>,
    pub excludes: Vec<String>,
    /// Built-in adapters the user switched off.
    pub disabled_adapters: Vec<String>,
    /// Manifest adapters the user switched on.
    pub enabled_adapters: Vec<String>,
    pub shortcut_dirs: Vec<PathBuf>,
    /// Files and folders inspected by the plain JSON/YAML/TOML/INI/XML adapters.
    pub config_paths: Vec<PathBuf>,
    pub edit_config_files: bool,
    /// Follow moves while PathRescue is open. Off until the user turns it on.
    pub watch: bool,
    pub watch_interval_secs: u64,
    /// Follow moves in a small process of its own after the window is closed and after signing in.
    pub background: bool,
    /// Checking UNC paths can block for a long time when a server is unreachable.
    pub check_network: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            language: "system".into(),
            roots: vec![],
            excludes: DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect(),
            disabled_adapters: vec![],
            enabled_adapters: vec![],
            shortcut_dirs: vec![],
            config_paths: vec![],
            edit_config_files: false,
            watch: false,
            watch_interval_secs: 15,
            background: false,
            check_network: false,
        }
    }
}

impl Settings {
    pub fn load(s: &Store) -> Result<Settings> {
        Ok(s.get("settings")?.unwrap_or_default())
    }

    pub fn save(&self, s: &Store) -> Result<()> {
        for p in self.roots.iter().chain(&self.shortcut_dirs).chain(&self.config_paths) {
            if crate::paths::parse(&p.to_string_lossy()).is_none() {
                return Err(Error::Refused(format!("{} is not an absolute path", p.display())));
            }
        }
        let mut v = self.clone();
        v.roots = distinct_roots(&self.roots);
        v.background &= v.watch;
        v.watch_interval_secs = self.watch_interval_secs.clamp(5, 3600);
        s.set("settings", &v)
    }
}
