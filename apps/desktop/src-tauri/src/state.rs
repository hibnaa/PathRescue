use pathrescue_core::analysis::{Analysis, Rescue};
use pathrescue_core::index::{Control, ScanOptions};
use pathrescue_core::platform;
use pathrescue_core::repair::Plan;
use pathrescue_core::settings::Settings;
use pathrescue_core::store::now;
use pathrescue_core::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub struct App {
    pub rescue: Rescue,
    /// Present while a check runs.
    task: Mutex<Option<Arc<Control>>>,
    pub analysis: Mutex<Option<Analysis>>,
    /// Plans shown in the preview. The web view only ever refers to them by id.
    pub plans: Mutex<HashMap<String, Plan>>,
    quit: AtomicBool,
    /// Whether signing in may start this program: not for portable copies and test profiles.
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastCheck {
    pub finished_at: i64,
    pub broken: usize,
    pub references: usize,
}

impl App {
    pub fn new(rescue: Rescue, installed: bool) -> App {
        App {
            rescue,
            task: Mutex::new(None),
            analysis: Mutex::new(None),
            plans: Mutex::new(HashMap::new()),
            quit: AtomicBool::new(false),
            installed,
        }
    }

    pub fn control(&self) -> Option<Arc<Control>> {
        self.task.lock().unwrap().clone()
    }

    pub fn stop(&self) {
        self.quit.store(true, Ordering::Relaxed);
        if let Some(c) = self.control() {
            c.cancel();
        }
    }

    fn begin(&self) -> Result<Arc<Control>> {
        let mut t = self.task.lock().unwrap();
        if t.is_some() {
            return Err(Error::Refused("a check is already running".into()));
        }
        let c = Arc::new(Control::default());
        *t = Some(c.clone());
        Ok(c)
    }
}

/// Runs index update and analysis on a background thread and reports through events.
pub fn start_check(app: &AppHandle, full: bool, background: bool) -> Result<()> {
    let control = app.state::<App>().begin()?;
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<App>();
        if background {
            platform::lower_thread_priority();
        }
        let _ = app.emit("check-started", json!({ "background": background }));
        let r = check(&app, &state, &control, full, background);
        *state.task.lock().unwrap() = None;
        let _ = match r {
            Ok(cancelled) => app.emit("check-finished", json!({ "cancelled": cancelled })),
            Err(e) => app.emit("check-finished", json!({ "error": { "code": e.code(), "message": e.to_string() } })),
        };
    });
    Ok(())
}

fn check(app: &AppHandle, state: &App, control: &Control, full: bool, background: bool) -> Result<bool> {
    let store = state.rescue.store()?;
    let settings = Settings::load(&store)?;
    if !settings.roots.is_empty() {
        store.poll_moves(control).map(drop).or_else(ignore_cancel)?;
        let mut opt = ScanOptions::new(settings.roots.clone());
        opt.excludes = settings.excludes.clone();
        opt.full = full;
        opt.background = background;
        if background {
            opt.threads = 1;
        }
        let r = store.scan(&opt, control, &mut |p| {
            let _ = app.emit("check-progress", json!({ "step": "indexing", "detail": p }));
        })?;
        let _ = app.emit("index-updated", &r);
        if r.cancelled {
            return Ok(true);
        }
    }
    let mut last = Instant::now() - Duration::from_secs(1);
    let a = state.rescue.analyze(&store, &settings, control, &mut |p| {
        if last.elapsed() > Duration::from_millis(60) {
            let _ = app.emit("check-progress", &p);
            last = Instant::now();
        }
    })?;
    if a.cancelled {
        return Ok(true);
    }
    let broken = a.adapters.iter().map(|x| x.broken).sum();
    let references = a.adapters.iter().map(|x| x.references).sum();
    store.set("last_check", &LastCheck { finished_at: now(), broken, references })?;
    *state.analysis.lock().unwrap() = Some(a);
    Ok(false)
}

fn ignore_cancel(e: Error) -> Result<()> {
    match e {
        Error::Cancelled => Ok(()),
        e => Err(e),
    }
}

/// Follows moves while the app is open. Does nothing at all unless the user turned it on; moves made
/// while the app was closed are recovered from the change journal by the next poll.
pub fn spawn_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        platform::lower_thread_priority();
        let mut next = Instant::now() + Duration::from_secs(2);
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let state = app.state::<App>();
            if state.quit.load(Ordering::Relaxed) {
                return;
            }
            if Instant::now() < next || state.control().is_some() {
                continue;
            }
            next = Instant::now() + Duration::from_secs(10);
            let Ok(store) = state.rescue.store() else { continue };
            let Ok(settings) = Settings::load(&store) else { continue };
            if !settings.watch || settings.roots.is_empty() {
                continue;
            }
            next = Instant::now() + Duration::from_secs(settings.watch_interval_secs);
            let Ok(r) = store.poll_moves(&Control::default()) else { continue };
            // Without a journal (FAT, some network drives) only a scan can find moves; do it rarely.
            if !r.needs_rescan.is_empty() {
                next = Instant::now() + Duration::from_secs(settings.watch_interval_secs.max(600));
            }
            if !r.moves.is_empty() {
                let _ = app.emit("moves-detected", r.moves.len());
            }
            if !r.moves.is_empty() || !r.needs_rescan.is_empty() {
                let _ = start_check(&app, false, true);
            }
        }
    });
}
