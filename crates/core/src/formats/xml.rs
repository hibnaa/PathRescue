use super::{esc, parse_err, Node, Style, MAX_DEPTH};
use crate::error::Result;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;

pub fn escape(v: &str, quote: Option<char>) -> String {
    let mut s = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' if quote == Some('"') => s.push_str("&quot;"),
            '\'' if quote == Some('\'') => s.push_str("&apos;"),
            c => s.push(c),
        }
    }
    s
}

struct Level {
    path: String,
    children: HashMap<String, usize>,
    /// Byte range of the text directly inside this element, if it is one uninterrupted run.
    text: Option<std::ops::Range<usize>>,
    mixed: bool,
}

fn level(path: String) -> Level {
    Level { path, children: HashMap::new(), text: None, mixed: false }
}

pub fn scan(text: &str) -> Result<Vec<Node>> {
    let mut r = Reader::from_str(text);
    r.config_mut().check_end_names = true;
    let mut out = vec![];
    let mut stack = vec![level(String::new())];
    let mut roots = 0;
    loop {
        let start = r.buffer_position() as usize;
        let ev = r.read_event().map_err(|e| parse_err("XML", r.error_position() as usize, e))?;
        let end = r.buffer_position() as usize;
        let top = stack.last_mut().expect("root level");
        match ev {
            Event::Start(ref e) | Event::Empty(ref e) => {
                if stack.len() == 1 {
                    roots += 1;
                }
                let lvl = open(&mut stack, e, text, start, end, &mut out)?;
                if matches!(ev, Event::Start(_)) {
                    if stack.len() > MAX_DEPTH {
                        return Err(parse_err("XML", start, "nested too deeply"));
                    }
                    stack.push(lvl);
                }
            }
            Event::End(_) => {
                let lvl = stack.pop().expect("matched end tag");
                if let (Some(span), false) = (lvl.text, lvl.mixed) {
                    let raw = &text[span.clone()];
                    let trimmed = raw.trim();
                    if !trimmed.is_empty() {
                        let s = span.start + (raw.len() - raw.trim_start().len());
                        let value = quick_xml::escape::unescape(trimmed).map_err(|e| parse_err("XML", s, e))?;
                        out.push(Node {
                            locator: lvl.path,
                            is_key: false,
                            value: value.into_owned(),
                            span: s..s + trimmed.len(),
                            style: Style::XmlText,
                        });
                    }
                }
            }
            Event::Text(_) | Event::GeneralRef(_) => match &mut top.text {
                Some(t) if t.end == start => t.end = end,
                Some(_) => top.mixed = true,
                None => top.text = Some(start..end),
            },
            Event::CData(_) => top.mixed = true,
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 || roots != 1 {
        return Err(parse_err("XML", text.len(), "document must have exactly one closed root element"));
    }
    if stack[0].text.clone().is_some_and(|t| !text[t].trim().is_empty()) {
        return Err(parse_err("XML", 0, "text outside the root element"));
    }
    out.sort_by_key(|n| n.span.start);
    Ok(out)
}

fn open(
    stack: &mut [Level],
    e: &BytesStart,
    text: &str,
    start: usize,
    end: usize,
    out: &mut Vec<Node>,
) -> Result<Level> {
    let top = stack.last_mut().expect("root level");
    top.mixed |= top.text.clone().is_some_and(|t| !text[t].trim().is_empty());
    top.text = None;
    let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
    let n = top.children.entry(name.clone()).or_insert(0);
    let path =
        if *n == 0 { format!("{}/{}", top.path, esc(&name)) } else { format!("{}/{}[{n}]", top.path, esc(&name)) };
    *n += 1;
    let tag = &text[start..end];
    let mut from = 1 + name.len();
    for a in e.attributes() {
        let a = a.map_err(|e| parse_err("XML", start, e))?;
        let key = String::from_utf8_lossy(a.key.as_ref()).into_owned();
        let raw = std::str::from_utf8(&a.value).map_err(|e| parse_err("XML", start, e))?;
        // Locate the raw value: attributes appear in order, so search forward from the last one.
        let miss = || parse_err("XML", start, "attribute position");
        let k = from + tag[from..].find(&key).ok_or_else(miss)?;
        let eq = k + tag[k..].find('=').ok_or_else(miss)?;
        let q = eq + tag[eq..].find(['"', '\'']).ok_or_else(miss)?;
        let quote = tag.as_bytes()[q] as char;
        let s = q + 1;
        if !tag[s..].starts_with(raw) {
            return Err(miss());
        }
        from = s + raw.len() + 1;
        let value = quick_xml::escape::unescape(raw).map_err(|e| parse_err("XML", start, e))?;
        out.push(Node {
            locator: format!("{path}/@{}", esc(&key)),
            is_key: false,
            value: value.into_owned(),
            span: start + s..start + s + raw.len(),
            style: Style::XmlAttr(quote),
        });
    }
    Ok(level(path))
}
