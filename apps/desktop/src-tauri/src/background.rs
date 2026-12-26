//! `PathRescue.exe --background`: follows moves without a window or web view.
//!
//! Optional and off by default. It reads the change journal like the open application does, checks the
//! known references when something moved, and reports newly broken ones. It never repairs anything.

use crate::state::LastCheck;
use crate::win::{self, Presence, TrayHandle, TrayTexts};
use pathrescue_core::analysis::Rescue;
use pathrescue_core::index::{Control, ScanOptions};
use pathrescue_core::settings::Settings;
use pathrescue_core::store::now;
use pathrescue_core::{platform, Result};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Names are tied to the data folder, so that a portable copy and the installed one do not meet.
pub fn window_name(data_dir: &Path) -> String {
    name("window", data_dir)
}

fn name(what: &str, data_dir: &Path) -> String {
    let key = pathrescue_core::paths::key(data_dir);
    let sum = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("Local\\PathRescue-{what}-{sum:016x}")
}

pub fn is_running(data_dir: &Path) -> bool {
    Presence::is_claimed(&name("background", data_dir))
}

/// Starts the background process if it is not there yet.
pub fn start(data_dir: &Path) {
    if !is_running(data_dir) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg("--background").spawn();
        }
    }
}

pub fn is_turkish(language: &str) -> bool {
    match language {
        "tr" => true,
        "en" => false,
        _ => win::turkish(),
    }
}

fn texts(tr: bool) -> TrayTexts {
    if tr {
        TrayTexts {
            tip: "PathRescue taşımaları izliyor".into(),
            open: "PathRescue'yu aç".into(),
            quit: "Bu oturumda izlemeyi durdur".into(),
            news: Box::new(|n| format!("Taşınan dosyalar yüzünden {n} bağlantı bozuk. Düzeltmek için tıkla.")),
        }
    } else {
        TrayTexts {
            tip: "PathRescue is following moves".into(),
            open: "Open PathRescue".into(),
            quit: "Stop following for this session".into(),
            news: Box::new(|n| {
                format!("{n} broken {} after files were moved. Click to repair.", if n == 1 { "link" } else { "links" })
            }),
        }
    }
}

pub fn run(rescue: Rescue) {
    let Some(_here) = Presence::claim(&name("background", &rescue.data_dir)) else { return };
    let Some(settings) = load(&rescue).filter(|s| s.background) else { return };
    let rescue = Arc::new(rescue);
    let control = Arc::new(Control::default());
    let window = window_name(&rescue.data_dir);
    let open = move || {
        if Presence::is_claimed(&window) && win::show_open_window() {
            return;
        }
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg("--check").spawn();
        }
    };
    let (r, c) = (rescue.clone(), control.clone());
    let worker = move |tray: TrayHandle| {
        std::thread::spawn(move || {
            platform::lower_thread_priority();
            follow(&r, &c, tray);
            tray.close();
        });
    };
    let _ = win::run_tray(texts(is_turkish(&settings.language)), Box::new(open), worker);
    control.cancel();
}

fn load(rescue: &Rescue) -> Option<Settings> {
    Settings::load(&rescue.store().ok()?).ok()
}

/// Returns when the user switched following in the background off.
fn follow(rescue: &Rescue, control: &Control, tray: TrayHandle) {
    let window = window_name(&rescue.data_dir);
    let mut failures = 0;
    loop {
        // An open window follows moves itself; two readers would only repeat the work.
        let wait = if Presence::is_claimed(&window) {
            Duration::from_secs(5)
        } else {
            match load(rescue) {
                Some(s) if !s.background => return,
                Some(s) => {
                    failures = 0;
                    let rare = step(rescue, &s, control, tray).unwrap_or(false);
                    Duration::from_secs(if rare { s.watch_interval_secs.max(600) } else { s.watch_interval_secs })
                }
                // The database can be busy for a moment. If it stays unreadable, do not run forever.
                None if failures > 20 => return,
                None => {
                    failures += 1;
                    Duration::from_secs(30)
                }
            }
        };
        let until = Instant::now() + wait;
        while Instant::now() < until {
            if control.checkpoint().is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1000).min(wait));
            // Notice the switch without waiting for a long interval to pass.
            if wait > Duration::from_secs(60) && Presence::is_claimed(&window) {
                break;
            }
        }
    }
}

/// Returns whether a drive can only be followed by scanning it, which should happen rarely.
fn step(rescue: &Rescue, settings: &Settings, control: &Control, tray: TrayHandle) -> Result<bool> {
    if settings.roots.is_empty() {
        return Ok(false);
    }
    let store = rescue.store()?;
    let r = store.poll_moves(control)?;
    let rare = !r.needs_rescan.is_empty();
    if r.moves.is_empty() && !rare {
        return Ok(false);
    }
    let mut opt = ScanOptions::new(settings.roots.clone());
    opt.excludes = settings.excludes.clone();
    opt.background = true;
    opt.threads = 1;
    if store.scan(&opt, control, &mut |_| {})?.cancelled {
        return Ok(rare);
    }
    let a = rescue.analyze(&store, settings, control, &mut |_| {})?;
    if a.cancelled {
        return Ok(rare);
    }
    let before = store.get::<LastCheck>("last_check")?.map_or(0, |l| l.broken);
    let broken = a.adapters.iter().map(|x| x.broken).sum();
    let references = a.adapters.iter().map(|x| x.references).sum();
    store.set("last_check", &LastCheck { finished_at: now(), broken, references })?;
    if broken > before {
        tray.news(broken);
    }
    Ok(rare)
}
