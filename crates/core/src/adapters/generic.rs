//! Plain configuration files in folders chosen by the user.
//!
//! PathRescue cannot know what a string in an arbitrary file means. These adapters therefore only
//! look at values that are a complete absolute path, and only suggest, unless the user explicitly
//! allows edits in the settings. Each change still has to be approved individually.

use super::*;

pub const FORMATS: &[Format] = &[Format::Json, Format::Yaml, Format::Toml, Format::Ini, Format::Xml, Format::Lines];
const MAX_FILES: usize = 20_000;
const MAX_SIZE: u64 = 8 << 20;

pub struct Generic(pub Format);

impl Generic {
    fn files(&self, cx: &Ctx) -> Result<Vec<(PathBuf, Format)>> {
        let mut v = vec![];
        let mut take = |f: PathBuf| {
            let format = f.extension().and_then(|e| Format::from_extension(&e.to_string_lossy()));
            let mine = format == Some(self.0) || self.0 == Format::Json && format == Some(Format::Jsonl);
            if mine && std::fs::metadata(&f).is_ok_and(|m| m.len() <= MAX_SIZE) {
                v.push((f, format.unwrap_or(self.0)));
            }
        };
        for p in &cx.settings.config_paths {
            if p.is_file() {
                take(p.clone());
            } else if p.is_dir() {
                walk(p, MAX_FILES, cx.control, &mut take)?;
            }
        }
        Ok(v)
    }
}

impl Adapter for Generic {
    fn info(&self) -> Info {
        Info {
            id: format!("{:?}", self.0).to_lowercase(),
            name: format!("{} files", self.0.name()),
            capability: Capability::ScanOnly,
            verified_with: String::new(),
            processes: vec![],
            builtin: true,
        }
    }

    fn detect(&self, cx: &Ctx) -> Detection {
        let locations = cx.settings.config_paths.clone();
        Detection { installed: !locations.is_empty(), version: None, locations }
    }

    fn collect(&self, cx: &Ctx, out: &mut Collected) -> Result<()> {
        for (f, format) in self.files(cx)? {
            cx.control.checkpoint()?;
            match read_nodes(&f, format) {
                Ok(nodes) => {
                    collect_nodes(&f, &nodes, out, |_| Some((Category::Config, cx.settings.edit_config_files)))
                }
                Err(e) => out.problem(&f, e),
            }
        }
        Ok(())
    }

    fn propose(&self, cx: &Ctx, fixes: &[Fix], out: &mut Proposal) -> Result<()> {
        if !cx.settings.edit_config_files {
            return Err(crate::Error::Refused("editing plain configuration files is turned off".into()));
        }
        for (f, format) in self.files(cx)? {
            let Ok(nodes) = read_nodes(&f, format) else { continue };
            let edits = edits_for(&nodes, fixes, &mut out.notes, true, |_| true);
            push_text_op(out, &f, format, edits, false);
        }
        Ok(())
    }
}
