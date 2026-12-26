//! Ties adapters, matching and repairs together.

use crate::adapters::{
    self, Adapter, Capability, Category, Collected, Ctx, Detection, Info, Problem, Proposal, Reference,
};
use crate::env::Env;
use crate::error::{Error, Result};
use crate::identity::Hints;
use crate::index::Control;
use crate::matcher::{common_relocation, Level, Matches, Relocation};
use crate::paths;
use crate::platform::{self, Presence};
use crate::repair::{Engine, Fix, Plan};
use crate::settings::Settings;
use crate::store::Store;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Broken,
    /// Drive or server not reachable: possibly fine, so never treated as broken.
    Offline,
}

#[derive(Debug, Clone, Serialize)]
pub struct Place {
    pub source: PathBuf,
    pub locator: String,
}

/// One missing path as seen by one application.
#[derive(Debug, Clone, Serialize)]
pub struct Issue {
    pub id: String,
    pub adapter: String,
    pub path: PathBuf,
    pub status: Status,
    pub category: Category,
    pub count: usize,
    pub repairable: bool,
    pub is_dir: Option<bool>,
    pub places: Vec<Place>,
    pub matches: Matches,
    #[serde(skip)]
    pub hints: Hints,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdapterStatus {
    #[serde(flatten)]
    pub info: Info,
    pub enabled: bool,
    pub detection: Detection,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct AdapterSummary {
    pub id: String,
    pub references: usize,
    pub broken: usize,
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Analysis {
    pub issues: Vec<Issue>,
    pub adapters: Vec<AdapterSummary>,
    pub cancelled: bool,
    pub finished_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum AnalysisProgress {
    Reading { adapter: String },
    Checking { done: usize, total: usize },
    Matching { done: usize, total: usize },
}

pub struct Selection {
    pub adapter: String,
    pub fix: Fix,
}

pub struct Rescue {
    pub env: Env,
    pub data_dir: PathBuf,
}

const MAX_PLACES: usize = 50;

/// Matches paths on several threads, each with its own database connection.
fn match_all(
    store: &Store,
    keys: &[(String, PathBuf)],
    hints: &HashMap<String, Hints>,
    moved: &[Relocation],
    control: &Control,
    progress: &mut dyn FnMut(AnalysisProgress),
) -> Result<Vec<Matches>> {
    let mut out = Vec::with_capacity(keys.len());
    let dir = store.dir();
    for chunk in keys.chunks(96) {
        control.checkpoint()?;
        progress(AnalysisProgress::Matching { done: out.len(), total: keys.len() });
        let parts: Vec<&[(String, PathBuf)]> = chunk.chunks(8).collect();
        let done = adapters::parallel(&parts, |part| -> Result<Vec<Matches>> {
            let s = Store::open(dir)?;
            part.iter().map(|(k, p)| s.find_matches(p, &hints[k], moved)).collect()
        });
        for d in done {
            out.extend(d?);
        }
    }
    Ok(out)
}

impl Rescue {
    pub fn new(env: Env) -> Rescue {
        let data_dir = env.data_dir();
        Rescue { env, data_dir }
    }

    pub fn store(&self) -> Result<Store> {
        Store::open(&self.data_dir)
    }

    pub fn engine(&self) -> Engine {
        Engine::new(&self.data_dir)
    }

    pub fn manifest_dir(&self) -> PathBuf {
        self.data_dir.join("adapters")
    }

    fn adapters(&self) -> (Vec<Box<dyn Adapter>>, Vec<Problem>) {
        adapters::all(&self.manifest_dir())
    }

    fn enabled(s: &Settings, i: &Info) -> bool {
        if i.builtin {
            !s.disabled_adapters.contains(&i.id)
        } else {
            s.enabled_adapters.contains(&i.id)
        }
    }

    pub fn adapter_status(&self, settings: &Settings) -> (Vec<AdapterStatus>, Vec<Problem>) {
        let control = Control::default();
        let cx = Ctx { env: &self.env, settings, control: &control };
        let (all, problems) = self.adapters();
        let v = all
            .iter()
            .map(|a| {
                let info = a.info();
                AdapterStatus { enabled: Self::enabled(settings, &info), detection: a.detect(&cx), info }
            })
            .collect();
        (v, problems)
    }

    /// Reads all enabled applications, finds missing paths and looks for their new locations.
    /// Read-only with respect to everything except PathRescue's own database.
    pub fn analyze(
        &self,
        store: &Store,
        settings: &Settings,
        control: &Control,
        progress: &mut dyn FnMut(AnalysisProgress),
    ) -> Result<Analysis> {
        let mut out = Analysis::default();
        match self.analyze_inner(store, settings, control, progress, &mut out) {
            Err(Error::Cancelled) => out.cancelled = true,
            r => r?,
        }
        out.finished_at = crate::store::now();
        Ok(out)
    }

    fn analyze_inner(
        &self,
        store: &Store,
        settings: &Settings,
        control: &Control,
        progress: &mut dyn FnMut(AnalysisProgress),
        out: &mut Analysis,
    ) -> Result<()> {
        let cx = Ctx { env: &self.env, settings, control };
        let mut refs: Vec<(String, Reference)> = vec![];
        for a in self.adapters().0 {
            let info = a.info();
            if !Self::enabled(settings, &info) || !a.detect(&cx).installed {
                continue;
            }
            control.checkpoint()?;
            progress(AnalysisProgress::Reading { adapter: info.name.clone() });
            let mut c = Collected::default();
            match a.collect(&cx, &mut c) {
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => {
                    c.problems.push(Problem { path: PathBuf::new(), code: e.code().into(), message: e.to_string() })
                }
                Ok(()) => {}
            }
            out.adapters.push(AdapterSummary {
                id: info.id.clone(),
                references: c.refs.iter().map(|r| r.count).sum(),
                broken: 0,
                problems: c.problems,
            });
            refs.extend(c.refs.into_iter().map(|r| (info.id.clone(), r)));
        }

        let total = refs.len();
        let mut presence: HashMap<String, Presence> = HashMap::new();
        let mut offline: HashMap<PathBuf, bool> = HashMap::new();
        let mut issues: HashMap<(String, String), Issue> = HashMap::new();
        for (n, (adapter, r)) in refs.into_iter().enumerate() {
            if n % 64 == 0 {
                control.checkpoint()?;
                progress(AnalysisProgress::Checking { done: n, total });
            }
            let key = paths::key(&r.path);
            let state = match presence.get(&key) {
                Some(p) => *p,
                None => {
                    let root = paths::root(&r.path);
                    let p = if paths::is_unc(&r.path) && !settings.check_network || offline.contains_key(&root) {
                        Presence::Offline
                    } else {
                        platform::presence(&r.path)
                    };
                    if p == Presence::Offline {
                        // Ask an unreachable server only once.
                        offline.insert(root, true);
                    } else if matches!(p, Presence::File | Presence::Dir) {
                        let _ = store.remember(&r.path);
                    }
                    presence.insert(key.clone(), p);
                    p
                }
            };
            let status = match state {
                Presence::Missing => Status::Broken,
                Presence::Offline => Status::Offline,
                // Exists, or exists but is not ours to look at.
                _ => continue,
            };
            let issue = issues.entry((adapter.clone(), key.clone())).or_insert_with(|| Issue {
                id: blake3::hash(format!("{adapter}\n{key}").as_bytes()).to_hex()[..16].to_string(),
                adapter,
                path: r.path.clone(),
                status,
                category: r.category,
                count: 0,
                repairable: false,
                is_dir: None,
                places: vec![],
                matches: Matches::default(),
                hints: Hints::default(),
            });
            issue.category = issue.category.min(r.category);
            // Sessions are what people count; bookkeeping entries of the same path are not added up.
            issue.count = issue.count.max(r.count);
            issue.repairable |= r.repairable;
            if issue.places.len() < MAX_PLACES {
                issue.places.push(Place { source: r.source, locator: r.locator });
            }
            issue.hints.merge(r.hints);
            issue.is_dir = issue.hints.is_dir;
        }
        let mut issues: Vec<Issue> = issues.into_values().collect();
        issues.sort_by(|a, b| (a.category, &a.path, &a.adapter).cmp(&(b.category, &b.path, &b.adapter)));
        for a in &mut out.adapters {
            a.broken = issues.iter().filter(|i| i.adapter == a.id && i.status == Status::Broken).count();
        }

        // Applications share what they know about a path, e.g. Codex knows the git remote.
        let mut shared: HashMap<String, Hints> = HashMap::new();
        for i in &issues {
            shared.entry(paths::key(&i.path)).or_default().merge(i.hints.clone());
        }
        // The same path may be missing in several applications; look for it once.
        let mut keys: Vec<(String, PathBuf)> = vec![];
        let mut known = std::collections::HashSet::new();
        for i in issues.iter().filter(|i| i.status == Status::Broken) {
            let k = paths::key(&i.path);
            if known.insert(k.clone()) {
                keys.push((k, i.path.clone()));
            }
        }
        let mut found: HashMap<String, Matches> = HashMap::new();
        let first = match_all(store, &keys, &shared, &[], control, progress);
        let mut result = Ok(());
        let mut moved: Vec<Relocation> = vec![];
        match first {
            Ok(m) => {
                for ((k, path), m) in keys.iter().zip(m) {
                    if let Some(c) = m.candidates.first().filter(|c| c.level >= Level::Strong && !m.ambiguous) {
                        if let Some(r) = common_relocation(path, &c.path) {
                            if !moved.iter().any(|x| {
                                paths::key(&x.old) == paths::key(&r.old) && paths::key(&x.new) == paths::key(&r.new)
                            }) {
                                moved.push(r);
                            }
                        }
                    }
                    found.insert(k.clone(), m);
                }
                // Second pass: let established relocations support undecided paths below them.
                keys.retain(|(k, p)| {
                    found[k].preselected().is_none() && moved.iter().any(|r| paths::strip(p, &r.old).is_some())
                });
                match match_all(store, &keys, &shared, &moved, control, progress) {
                    Ok(m) => found.extend(keys.into_iter().map(|k| k.0).zip(m)),
                    Err(e) => result = Err(e),
                }
            }
            Err(e) => result = Err(e),
        }
        for i in &mut issues {
            if let Some(m) = found.get(&paths::key(&i.path)) {
                i.matches = m.clone();
            }
        }
        out.issues = issues;
        result
    }

    /// Ranks possible locations for a single path, for use outside a full analysis.
    pub fn suggest(&self, store: &Store, path: &str) -> Result<Matches> {
        let p = paths::parse(path).ok_or_else(|| Error::Refused("not an absolute path".into()))?;
        store.find_matches(&p.path, &Hints::default(), &[])
    }

    /// Builds one independent plan per application. Nothing is modified.
    pub fn plan(&self, settings: &Settings, selections: Vec<Selection>) -> Result<Vec<Plan>> {
        let control = Control::default();
        let cx = Ctx { env: &self.env, settings, control: &control };
        let mut by_adapter: Vec<(String, Vec<Fix>)> = vec![];
        for s in selections {
            let (Some(old), Some(new)) =
                (paths::parse(&s.fix.old.to_string_lossy()), paths::parse(&s.fix.new.to_string_lossy()))
            else {
                return Err(Error::Refused("only absolute paths can be used".into()));
            };
            let fix = Fix { old: old.path, new: new.path };
            if paths::key(&fix.old) == paths::key(&fix.new) {
                return Err(Error::Refused("old and new location are the same".into()));
            }
            if platform::presence(&fix.old) != Presence::Missing && platform::presence(&fix.old) != Presence::Offline {
                return Err(Error::Refused(format!("{} exists; nothing to repair", fix.old.display())));
            }
            if !matches!(platform::presence(&fix.new), Presence::File | Presence::Dir) {
                return Err(Error::Refused(format!("{} does not exist", fix.new.display())));
            }
            match by_adapter.iter_mut().find(|(a, _)| *a == s.adapter) {
                Some((_, v)) => v.push(fix),
                None => by_adapter.push((s.adapter, vec![fix])),
            }
        }
        let adapters = self.adapters().0;
        let mut plans = vec![];
        for (id, fixes) in by_adapter {
            let a = adapters
                .iter()
                .find(|a| a.info().id == id)
                .ok_or_else(|| Error::Refused(format!("unknown adapter {id}")))?;
            let info = a.info();
            if !Self::enabled(settings, &info) {
                return Err(Error::Refused(format!("{} is turned off", info.name)));
            }
            if info.capability == Capability::ScanOnly && !settings.edit_config_files {
                return Err(Error::Refused(format!("{} only reports problems", info.name)));
            }
            let mut p = Proposal::default();
            a.propose(&cx, &fixes, &mut p)?;
            plans.push(self.engine().seal(&id, fixes, p.ops, info.processes, p.notes)?);
        }
        Ok(plans)
    }
}
