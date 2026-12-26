use super::{esc, parse_err, Node, Style};
use crate::error::Result;

pub fn scan(text: &str) -> Result<Vec<Node>> {
    let mut out = vec![];
    let mut section = String::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let base = start;
        start += line.len();
        let body = line.trim();
        if body.is_empty() || body.starts_with([';', '#']) {
            continue;
        }
        if let Some(rest) = body.strip_prefix('[') {
            let name = rest
                .split_once(']')
                .ok_or_else(|| parse_err("INI", base, "unterminated section header"))?
                .0;
            section = format!("/{}", esc(name));
            continue;
        }
        // Lines without '=' are legal in many INI dialects; they carry no value to inspect.
        let Some((key, raw)) = line.split_once('=') else { continue };
        let value = raw.trim();
        let s = base + key.len() + 1 + (raw.len() - raw.trim_start().len());
        let (value, style) = match value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
            Some(v) if !v.contains('"') => (v, Style::IniQuoted),
            Some(_) => (value, Style::ReadOnly),
            None if value.contains([';', '#', '"']) => (value, Style::ReadOnly),
            None => (value, Style::IniRaw),
        };
        out.push(Node {
            locator: format!("{section}/{}", esc(key.trim())),
            is_key: false,
            value: value.to_string(),
            span: s..s + raw.trim().len(),
            style,
        });
    }
    Ok(out)
}
