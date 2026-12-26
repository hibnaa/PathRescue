//! Windows shortcuts on the desktop, in the Start menu, on the taskbar and in chosen folders.

use super::*;
use crate::repair::Change;

pub struct Shortcuts;

fn links(cx: &Ctx, out: &mut dyn FnMut(PathBuf, bool)) -> Result<()> {
    let extra = cx.settings.shortcut_dirs.iter().map(|p| (p.clone(), false));
    let mut seen = std::collections::HashSet::new();
    for (dir, shared) in cx.env.shortcut_dirs.iter().cloned().chain(extra) {
        walk(&dir, 20_000, cx.control, &mut |f| {
            if f.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) && seen.insert(paths::key(&f)) {
                out(f, shared);
            }
        })?;
    }
    Ok(())
}

impl Adapter for Shortcuts {
    fn info(&self) -> Info {
        Info {
            id: "shortcuts".into(),
            name: "Windows shortcuts".into(),
            capability: Capability::Repair,
            verified_with: "Windows 11 26300".into(),
            processes: vec![],
            builtin: true,
        }
    }

    fn detect(&self, cx: &Ctx) -> Detection {
        let locations: Vec<PathBuf> = cx.env.shortcut_dirs.iter().map(|d| d.0.clone()).filter(|d| d.is_dir()).collect();
        Detection { installed: !locations.is_empty(), version: None, locations }
    }

    fn collect(&self, cx: &Ctx, out: &mut Collected) -> Result<()> {
        let mut files = vec![];
        links(cx, &mut |f, shared| files.push((f, shared)))?;
        cx.control.checkpoint()?;
        let read = parallel(&files, |(f, _)| platform::read_shortcut(f));
        for ((f, shared), s) in files.into_iter().zip(read) {
            let s = match s {
                Ok(s) => s,
                Err(e) => {
                    out.problem(&f, e);
                    continue;
                }
            };
            // Advertised (MSI) shortcuts and shell items have no file target; Windows manages them.
            for (value, locator) in [(&s.target, "target"), (&s.working_dir, "working_dir"), (&s.icon, "icon")] {
                let Some(p) = paths::parse(value) else { continue };
                let hints = match locator {
                    "target" => {
                        Hints { is_dir: s.is_dir, size: s.size, mtime: s.mtime, ctime: s.ctime, ..Default::default() }
                    }
                    "icon" => Hints { is_dir: Some(false), ..Default::default() },
                    _ => Hints { is_dir: Some(true), ..Default::default() },
                };
                out.refs.push(Reference {
                    path: p.path,
                    source: f.clone(),
                    locator: locator.into(),
                    category: Category::Shortcut,
                    count: 1,
                    repairable: !shared,
                    hints,
                });
            }
        }
        Ok(())
    }

    fn propose(&self, cx: &Ctx, fixes: &[Fix], out: &mut Proposal) -> Result<()> {
        let mut files = vec![];
        links(cx, &mut |f, shared| {
            if !shared {
                files.push(f)
            }
        })?;
        for path in files {
            let Ok(s) = platform::read_shortcut(&path) else { continue };
            let change = |v: &str| rebase_live(v, fixes).map(|new| Change { old: v.into(), new });
            let target = change(&s.target);
            let icon = change(&s.icon);
            // A program that moved to another folder is usually started from its own folder.
            let working_dir = change(&s.working_dir).or_else(|| {
                let c = target.as_ref()?;
                let (old, new) = (paths::parse(&c.old)?.path, paths::parse(&c.new)?.path);
                let wd = paths::parse(&s.working_dir)?;
                (missing(&wd.path) && old.parent() == Some(&wd.path)).then(|| Change {
                    old: s.working_dir.clone(),
                    new: paths::format(new.parent().unwrap_or(&new), &wd.shape),
                })
            });
            if target.is_some() || working_dir.is_some() || icon.is_some() {
                out.ops.push(Op::EditShortcut { path, target, working_dir, icon });
            }
        }
        Ok(())
    }
}
