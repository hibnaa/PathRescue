//! Where applications keep their data. Fully injectable, so tests never see the real profile.

use crate::platform;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Env {
    pub home: PathBuf,
    pub app_data: PathBuf,
    pub local_app_data: PathBuf,
    /// `~/.claude`, or `CLAUDE_CONFIG_DIR`.
    pub claude_dir: PathBuf,
    /// `~/.claude.json`; lives inside the directory when `CLAUDE_CONFIG_DIR` is set.
    pub claude_json: PathBuf,
    pub codex_dir: PathBuf,
    /// Folder and whether it is shared between users (usually not writable without elevation).
    pub shortcut_dirs: Vec<(PathBuf, bool)>,
}

impl Env {
    pub fn system() -> Env {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = var("USERPROFILE").or_else(|| var("HOME")).unwrap_or_default();
        let app_data = var("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"));
        let local_app_data = var("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"));
        let mut e = Env::at(&home);
        e.app_data = app_data;
        e.local_app_data = local_app_data;
        if let Some(d) = var("CLAUDE_CONFIG_DIR") {
            e.claude_json = d.join(".claude.json");
            e.claude_dir = d;
        }
        if let Some(d) = var("CODEX_HOME") {
            e.codex_dir = d;
        }
        e.shortcut_dirs = platform::shortcut_folders();
        e
    }

    /// Default locations below an arbitrary home directory, ignoring environment variables.
    pub fn at(home: &Path) -> Env {
        Env {
            home: home.into(),
            app_data: home.join("AppData").join("Roaming"),
            local_app_data: home.join("AppData").join("Local"),
            claude_dir: home.join(".claude"),
            claude_json: home.join(".claude.json"),
            codex_dir: home.join(".codex"),
            shortcut_dirs: vec![(home.join("Desktop"), false)],
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        // The installer puts the program in `PathRescue`. Backups must not sit among its files.
        self.local_app_data.join("PathRescue Data")
    }
}
