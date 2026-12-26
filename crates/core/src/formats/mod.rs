//! Format-aware editing.
//!
//! Every parser reports the string-like values of a document together with the exact text range
//! they occupy. An edit replaces only those ranges, so comments, ordering, whitespace and number
//! formatting survive untouched. The result is parsed again and compared with the original; any
//! unexpected difference rejects the edit.

mod ini;
mod json;
mod lines;
pub mod text;
mod toml;
mod xml;
mod yaml;

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Far beyond real files. Deeper ones are refused, because addresses grow with every level.
const MAX_DEPTH: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Json,
    Jsonl,
    Toml,
    Yaml,
    Ini,
    Xml,
    /// One value per line.
    Lines,
}

impl Format {
    pub fn from_extension(ext: &str) -> Option<Format> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "json" | "jsonc" | "code-workspace" => Format::Json,
            "jsonl" | "ndjson" => Format::Jsonl,
            "toml" => Format::Toml,
            "yaml" | "yml" => Format::Yaml,
            "ini" | "cfg" | "conf" | "pls" => Format::Ini,
            "xml" | "config" | "props" | "xspf" | "wpl" | "zpl" => Format::Xml,
            "m3u" | "m3u8" => Format::Lines,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Format::Json => "JSON",
            Format::Jsonl => "JSON Lines",
            Format::Toml => "TOML",
            Format::Yaml => "YAML",
            Format::Ini => "INI",
            Format::Xml => "XML",
            Format::Lines => "Playlist",
        }
    }
}

/// How a value is written in the source text; decides how a replacement is escaped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    JsonString,
    TomlBasic,
    TomlLiteral,
    TomlBareKey,
    YamlPlain,
    YamlSingle,
    YamlDouble,
    IniRaw,
    IniQuoted,
    XmlText,
    XmlAttr(char),
    Line,
    /// Found but not safely editable (multi-line strings, block scalars, CDATA).
    ReadOnly,
}

/// A string-like value (or key) inside a document.
#[derive(Debug, Clone)]
pub struct Node {
    /// Slash separated address. Keys end in `#key`; JSON Lines addresses start with `L<line>`.
    pub locator: String,
    pub is_key: bool,
    pub value: String,
    pub(crate) span: Range<usize>,
    pub(crate) style: Style,
}

impl Node {
    pub fn editable(&self) -> bool {
        self.style != Style::ReadOnly
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    pub locator: String,
    pub old: String,
    pub new: String,
}

pub(crate) fn esc(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// Splits a locator into unescaped segments (without the `#key` marker).
pub fn segments(locator: &str) -> Vec<String> {
    locator.trim_end_matches("#key").split('/').skip(1).map(|s| s.replace("~1", "/").replace("~0", "~")).collect()
}

pub(crate) fn parse_err(format: &'static str, offset: usize, message: impl ToString) -> Error {
    Error::Parse { format, offset, message: message.to_string() }
}

/// Lists all string values and keys of a document. Fails if the document is malformed.
pub fn scan(format: Format, text: &str) -> Result<Vec<Node>> {
    match format {
        Format::Json => json::scan(text),
        Format::Jsonl => json::scan_lines(text, None),
        Format::Toml => toml::scan(text),
        Format::Yaml => yaml::scan(text),
        Format::Ini => ini::scan(text),
        Format::Xml => xml::scan(text),
        Format::Lines => Ok(lines::scan(text)),
    }
}

/// Like [`scan`] for JSON Lines, but only parses lines for which `keep` returns true.
pub fn scan_jsonl_filtered(text: &str, keep: &dyn Fn(&str) -> bool) -> Result<Vec<Node>> {
    json::scan_lines(text, Some(keep))
}

fn render(style: Style, value: &str) -> Result<String> {
    if value.chars().any(|c| c.is_control()) {
        return Err(Error::Refused("paths must not contain control characters".into()));
    }
    let refuse = |m: &str| Err(Error::Refused(m.to_string()));
    Ok(match style {
        Style::JsonString => serde_json::to_string(value).expect("string"),
        Style::TomlBasic => format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"")),
        Style::TomlLiteral if !value.contains('\'') => format!("'{value}'"),
        Style::TomlLiteral => render(Style::TomlBasic, value)?,
        Style::TomlBareKey => render(Style::TomlLiteral, value)?,
        Style::YamlPlain if yaml::plain_ok(value) => value.to_string(),
        Style::YamlPlain | Style::YamlSingle => format!("'{}'", value.replace('\'', "''")),
        Style::YamlDouble => format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"")),
        Style::IniRaw => {
            if value.trim() != value || value.contains([';', '#', '"']) {
                return refuse("this path cannot be written to an unquoted INI value");
            }
            value.to_string()
        }
        Style::IniQuoted if !value.contains('"') => format!("\"{value}\""),
        Style::IniQuoted => return refuse("INI values cannot contain quotes"),
        Style::Line => value.to_string(),
        Style::XmlText => xml::escape(value, None),
        Style::XmlAttr(q) => xml::escape(value, Some(q)),
        Style::ReadOnly => return refuse("this value is written in a form PathRescue does not edit"),
    })
}

/// Applies edits and proves that nothing else changed.
///
/// Returns the new text and, for every edit, the locator under which the new value can be found
/// (renaming a key changes its own address), which makes a later rollback possible.
pub fn apply(format: Format, text: &str, edits: &[TextEdit]) -> Result<(String, Vec<String>)> {
    use std::collections::{HashMap, HashSet};
    // For JSON Lines only the affected lines are parsed; the others are copied byte for byte.
    let lines: Option<HashSet<usize>> =
        (format == Format::Jsonl).then(|| edits.iter().filter_map(|e| json::line_of(&e.locator)).collect());
    let parse = |t: &str| match &lines {
        Some(lines) => json::scan_selected(t, lines),
        None => scan(format, t),
    };
    let before = parse(text)?;
    let mut by_locator: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, n) in before.iter().enumerate() {
        by_locator.entry(&n.locator).or_default().push(i);
    }
    let mut chosen: HashMap<usize, &TextEdit> = HashMap::new();
    for e in edits {
        let hit = match by_locator.get(e.locator.as_str()).map(Vec::as_slice) {
            Some([one]) => *one,
            Some(_) => return Err(Error::Refused(format!("{} is ambiguous", e.locator))),
            None => return Err(Error::Refused(format!("{} no longer exists", e.locator))),
        };
        if before[hit].value != e.old {
            return Err(Error::Refused(format!("{} no longer has the expected value", e.locator)));
        }
        if chosen.insert(hit, e).is_some() {
            return Err(Error::Refused(format!("{} is edited twice", e.locator)));
        }
    }
    let mut order: Vec<usize> = chosen.keys().copied().collect();
    order.sort_by_key(|i| before[*i].span.start);
    let mut out = String::with_capacity(text.len() + 64 * order.len());
    let mut pos = 0;
    for i in &order {
        let n = &before[*i];
        if n.span.start < pos {
            return Err(Error::Refused("overlapping edits".into()));
        }
        out.push_str(&text[pos..n.span.start]);
        out.push_str(&render(n.style, &chosen[i].new)?);
        pos = n.span.end;
    }
    out.push_str(&text[pos..]);

    let after = parse(&out)?;
    if after.len() != before.len() {
        return Err(Error::Refused("edit would change the document structure".into()));
    }
    for (i, (a, b)) in after.iter().zip(&before).enumerate() {
        let want = chosen.get(&i).map_or(&b.value, |e| &e.new);
        if &a.value != want || a.is_key != b.is_key {
            return Err(Error::Refused(format!("edit would alter {}", b.locator)));
        }
    }
    // A renamed key must not collide with a sibling.
    if chosen.keys().any(|i| before[*i].is_key) {
        let mut seen = HashSet::new();
        for n in after.iter().filter(|n| n.is_key) {
            if !seen.insert(&n.locator) {
                return Err(Error::Refused(format!("key already exists: {}", n.value)));
            }
        }
    }
    let position: HashMap<*const TextEdit, usize> = chosen.iter().map(|(i, e)| (*e as *const TextEdit, *i)).collect();
    let locators = edits.iter().map(|e| after[position[&(e as *const _)]].locator.clone()).collect();
    Ok((out, locators))
}
