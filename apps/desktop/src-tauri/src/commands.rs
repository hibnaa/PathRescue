use crate::background;
use crate::state::{self, App, LastCheck};
use crate::views::{self, Preview};
use pathrescue_core::adapters::Problem;
use pathrescue_core::analysis::{AdapterStatus, Analysis, Selection};
use pathrescue_core::index::IndexStats;
use pathrescue_core::matcher::Matches;
use pathrescue_core::platform::{self, Presence, Volume};
use pathrescue_core::repair::{Fix, Record, State as RepairState};
use pathrescue_core::settings::Settings;
use pathrescue_core::tracker::Move;
use pathrescue_core::{diagnostics as diag, paths, Error};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, State};

#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    code: String,
    message: String,
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Failure { code: e.code().into(), message: e.to_string() }
    }
}

type Reply<T> = Result<T, Failure>;

#[derive(Serialize)]
pub struct Status {
    version: &'static str,
    settings: Settings,
    index: IndexStats,
    last_check: Option<LastCheck>,
    running: bool,
    paused: bool,
    has_analysis: bool,
    interrupted: Vec<Record>,
    volumes: Vec<Volume>,
    can_run_in_background: bool,
}

#[tauri::command(async)]
pub fn status(app: State<App>) -> Reply<Status> {
    let store = app.rescue.store()?;
    let control = app.control();
    let interrupted = app.rescue.engine().history()?.into_iter().filter(|r| r.state == RepairState::Incomplete);
    Ok(Status {
        version: env!("CARGO_PKG_VERSION"),
        settings: Settings::load(&store)?,
        index: store.index_stats()?,
        last_check: store.get("last_check")?,
        running: control.is_some(),
        paused: control.is_some_and(|c| c.is_paused()),
        has_analysis: app.analysis.lock().unwrap().is_some(),
        interrupted: interrupted.collect(),
        volumes: platform::volumes(),
        can_run_in_background: app.installed,
    })
}

#[tauri::command(async)]
pub fn save_settings(app: State<App>, settings: Settings) -> Reply<Settings> {
    let store = app.rescue.store()?;
    let old = Settings::load(&store)?;
    settings.save(&store)?;
    let new = Settings::load(&store)?;
    if new.roots != old.roots {
        if app.control().is_some() {
            old.save(&store)?;
            return Err(Error::Refused("folders cannot be changed while a check is running".into()).into());
        }
        store.retain_roots(&new.roots)?;
    }
    if app.installed && new.background != old.background {
        let exe = std::env::current_exe().ok().filter(|_| new.background);
        if let Err(e) = crate::win::set_autostart(exe.as_deref()) {
            old.save(&store)?;
            return Err(Error::Refused(e).into());
        }
        if new.background {
            background::start(&app.rescue.data_dir);
        }
    }
    Ok(new)
}

#[derive(Serialize)]
pub struct Adapters {
    adapters: Vec<AdapterStatus>,
    problems: Vec<Problem>,
}

#[tauri::command(async)]
pub fn adapters(app: State<App>) -> Reply<Adapters> {
    let settings = Settings::load(&app.rescue.store()?)?;
    let (adapters, problems) = app.rescue.adapter_status(&settings);
    Ok(Adapters { adapters, problems })
}

#[tauri::command]
pub fn start_check(handle: AppHandle, full: bool) -> Reply<()> {
    Ok(state::start_check(&handle, full, false)?)
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Pause,
    Resume,
    Cancel,
}

#[tauri::command]
pub fn control(app: State<App>, action: Action) {
    if let Some(c) = app.control() {
        match action {
            Action::Pause => c.set_paused(true),
            Action::Resume => c.set_paused(false),
            Action::Cancel => c.cancel(),
        }
    }
}

#[tauri::command(async)]
pub fn analysis(app: State<App>) -> Option<Analysis> {
    app.analysis.lock().unwrap().clone()
}

#[tauri::command(async)]
pub fn suggest(app: State<App>, path: String) -> Reply<Matches> {
    Ok(app.rescue.suggest(&app.rescue.store()?, &path)?)
}

/// Lets the UI validate a manually entered location.
#[tauri::command(async)]
pub fn path_kind(path: String) -> Option<Presence> {
    let p = paths::parse(path.trim())?;
    Some(platform::presence(&p.path))
}

#[derive(Deserialize)]
pub struct Choice {
    adapter: String,
    old: PathBuf,
    new: PathBuf,
}

#[tauri::command(async)]
pub fn preview(app: State<App>, choices: Vec<Choice>) -> Reply<Vec<Preview>> {
    let settings = Settings::load(&app.rescue.store()?)?;
    let engine = app.rescue.engine();
    let mut out = vec![];
    let mut kept = std::collections::HashMap::new();
    let mut groups: Vec<(String, Vec<Fix>)> = vec![];
    for c in choices {
        let fix = Fix { old: c.old, new: c.new };
        match groups.iter_mut().find(|g| g.0 == c.adapter) {
            Some(g) => g.1.push(fix),
            None => groups.push((c.adapter, vec![fix])),
        }
    }
    // One application that cannot be planned must not hide the plans of the others.
    for (adapter, fixes) in groups {
        let selections = fixes.iter().map(|f| Selection { adapter: adapter.clone(), fix: f.clone() }).collect();
        match app.rescue.plan(&settings, selections) {
            Ok(plans) => {
                for p in plans {
                    let mut v = views::preview(&p);
                    v.blocked_by = engine.blocking_processes(&p);
                    if v.blocked_by.is_empty() {
                        v.error = engine.preflight(&p).err().map(Failure::from);
                    }
                    out.push(v);
                    kept.insert(p.id.clone(), p);
                }
            }
            Err(e) => out.push(Preview {
                id: String::new(),
                adapter,
                fixes,
                notes: vec![],
                steps: vec![],
                files: 0,
                values: 0,
                blocked_by: vec![],
                error: Some(e.into()),
            }),
        }
    }
    *app.plans.lock().unwrap() = kept;
    Ok(out)
}

#[derive(Serialize)]
pub struct Applied {
    adapter: String,
    record: Option<Record>,
    error: Option<Failure>,
}

/// Applies previewed plans. Each is its own transaction; the first failure does not undo others.
#[tauri::command(async)]
pub fn apply(app: State<App>, ids: Vec<String>) -> Reply<Vec<Applied>> {
    if app.control().is_some() {
        return Err(Error::Refused("wait until the check has finished".into()).into());
    }
    let engine = app.rescue.engine();
    let mut out = vec![];
    for id in ids {
        let plan = app.plans.lock().unwrap().remove(&id);
        let Some(plan) = plan else {
            return Err(Error::Refused("this preview is no longer valid; create it again".into()).into());
        };
        let r = engine.apply(&plan);
        if r.is_ok() {
            if let Some(a) = app.analysis.lock().unwrap().as_mut() {
                let done = |i: &pathrescue_core::analysis::Issue| {
                    i.adapter == plan.adapter && plan.fixes.iter().any(|f| paths::strip(&i.path, &f.old) == Some(""))
                };
                a.issues.retain(|i| !done(i));
            }
        } else {
            app.plans.lock().unwrap().insert(id, plan.clone());
        }
        let (record, error) = match r {
            Ok(r) => (Some(r), None),
            Err(e) => (None, Some(e.into())),
        };
        out.push(Applied { adapter: plan.adapter, record, error });
    }
    Ok(out)
}

#[tauri::command(async)]
pub fn history(app: State<App>) -> Reply<Vec<Record>> {
    Ok(app.rescue.engine().history()?)
}

#[derive(Serialize)]
pub struct Restored {
    id: String,
    record: Option<Record>,
    error: Option<Failure>,
}

/// Undoes repairs, newest first, so that dependent changes unwind in the right order.
#[tauri::command(async)]
pub fn restore(app: State<App>, ids: Vec<String>) -> Reply<Vec<Restored>> {
    let engine = app.rescue.engine();
    let order: Vec<String> = engine.history()?.into_iter().map(|r| r.id).filter(|id| ids.contains(id)).collect();
    let out = order
        .into_iter()
        .map(|id| match engine.rollback(&id) {
            Ok(r) => Restored { id, record: Some(r), error: None },
            Err(e) => Restored { id, record: None, error: Some(e.into()) },
        })
        .collect();
    // Restored files refer to the old locations again, so earlier results no longer hold.
    *app.analysis.lock().unwrap() = None;
    Ok(out)
}

#[tauri::command(async)]
pub fn forget(app: State<App>, id: String) -> Reply<()> {
    Ok(app.rescue.engine().forget(&id)?)
}

#[tauri::command(async)]
pub fn moves(app: State<App>) -> Reply<Vec<Move>> {
    Ok(app.rescue.store()?.moves(2000)?)
}

#[tauri::command(async)]
pub fn clear_moves(app: State<App>) -> Reply<()> {
    Ok(app.rescue.store()?.clear_moves()?)
}

#[tauri::command(async)]
pub fn diagnostics(app: State<App>) -> Reply<String> {
    let store = app.rescue.store()?;
    let settings = Settings::load(&store)?;
    let last = app.analysis.lock().unwrap().clone();
    let v = diag::report(&app.rescue, &store, &settings, last.as_ref())?;
    Ok(serde_json::to_string_pretty(&v).expect("json"))
}

/// Selects an item in Explorer. Never opens or runs it.
#[tauri::command(async)]
pub fn reveal(path: String) -> Reply<()> {
    let p = paths::parse(&path).ok_or_else(|| Error::Refused("not an absolute path".into()))?.path;
    if !matches!(platform::presence(&p), Presence::File | Presence::Dir) {
        return Err(Error::Refused(format!("{} does not exist", p.display())).into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // `paths::parse` rejects quotes, so the argument cannot be broken out of.
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", p.display()))
            .spawn()
            .map_err(|e| Error::io(&p, e))?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn open_adapter_folder(app: State<App>) -> Reply<()> {
    let d = app.rescue.manifest_dir();
    std::fs::create_dir_all(&d).map_err(|e| Error::io(&d, e))?;
    #[cfg(windows)]
    std::process::Command::new("explorer.exe").arg(&d).spawn().map_err(|e| Error::io(&d, e))?;
    Ok(())
}
