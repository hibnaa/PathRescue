use super::{esc, parse_err, Node, Style, MAX_DEPTH};
use crate::error::Result;
use saphyr_parser::{Event, Parser, ScalarStyle};

enum Frame {
    Map { base: usize, key_next: bool },
    Seq { base: usize, n: usize },
}

/// Whether a value can be written as a plain scalar without changing its meaning.
pub fn plain_ok(v: &str) -> bool {
    let first = v.chars().next();
    !(v.is_empty()
        || v.trim() != v
        || v.contains(": ")
        || v.contains(" #")
        || v.ends_with(':')
        || v.contains([',', '[', ']', '{', '}'])
        || first.is_some_and(|c| "-?:,[]{}#&*!|>'\"%@`~".contains(c)))
}

pub fn scan(text: &str) -> Result<Vec<Node>> {
    // Parser positions count characters; map them to byte offsets.
    let mut offsets: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    offsets.push(text.len());
    let at = |i: usize| offsets[i.min(offsets.len() - 1)];

    let mut out: Vec<Node> = vec![];
    let mut stack: Vec<Frame> = vec![];
    let mut path = String::new();
    let mut doc = 0;

    for ev in Parser::new_from_str(text) {
        let (ev, span) = ev.map_err(|e| parse_err("YAML", at(e.marker().index()), e.info()))?;
        if stack.len() > MAX_DEPTH {
            return Err(parse_err("YAML", at(span.start.index()), "nested too deeply"));
        }
        match ev {
            Event::DocumentStart(_) => {
                path = if doc == 0 { String::new() } else { format!("/---{doc}") };
                doc += 1;
            }
            Event::Scalar(value, style, _, _) => {
                let is_key = begin(&mut stack, &mut path, Some(&value));
                let (s, e) = (at(span.start.index()), at(span.end.index()));
                let raw = &text[s..e];
                let one_line = !raw.trim_end().contains('\n');
                let e = s + raw.trim_end().len();
                let s = s + properties_len(&text[s..e]);
                let raw = &text[s..e];
                let style = match style {
                    ScalarStyle::Plain if one_line && raw == value => Style::YamlPlain,
                    ScalarStyle::SingleQuoted if one_line && quoted(raw, '\'') => Style::YamlSingle,
                    ScalarStyle::DoubleQuoted if one_line && quoted(raw, '"') => Style::YamlDouble,
                    _ => Style::ReadOnly,
                };
                let locator = if is_key { format!("{path}#key") } else { path.clone() };
                out.push(Node { locator, is_key, value: value.into_owned(), span: s..e, style });
                if !is_key {
                    end(&mut stack, &mut path);
                }
            }
            Event::Alias(_) => {
                if !begin(&mut stack, &mut path, Some("*alias")) {
                    end(&mut stack, &mut path);
                }
            }
            Event::SequenceStart(..) => {
                begin(&mut stack, &mut path, None);
                stack.push(Frame::Seq { base: path.len(), n: 0 });
            }
            Event::MappingStart(..) => {
                begin(&mut stack, &mut path, None);
                stack.push(Frame::Map { base: path.len(), key_next: true });
            }
            Event::SequenceEnd | Event::MappingEnd => {
                stack.pop();
                end(&mut stack, &mut path);
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Length of leading anchors and tags, which the parser counts as part of the scalar.
fn properties_len(raw: &str) -> usize {
    let mut rest = raw;
    while rest.starts_with(['&', '!']) {
        match rest.find(char::is_whitespace) {
            Some(i) => rest = rest[i..].trim_start(),
            None => return 0,
        }
    }
    raw.len() - rest.len()
}

fn quoted(raw: &str, q: char) -> bool {
    raw.len() >= 2 && raw.starts_with(q) && raw.ends_with(q)
}

/// Extends the path for the next node; returns true if that node is a mapping key.
fn begin(stack: &mut [Frame], path: &mut String, scalar: Option<&str>) -> bool {
    match stack.last_mut() {
        Some(Frame::Map { base, key_next }) => {
            if *key_next {
                path.truncate(*base);
                path.push('/');
                path.push_str(&esc(scalar.unwrap_or("?complex")));
                *key_next = false;
                // Complex keys keep the address but are walked like values.
                return scalar.is_some();
            }
            *key_next = true;
            false
        }
        Some(Frame::Seq { base, n }) => {
            path.truncate(*base);
            path.push_str(&format!("/{n}"));
            *n += 1;
            false
        }
        None => false,
    }
}

fn end(stack: &mut [Frame], path: &mut String) {
    match stack.last() {
        Some(Frame::Map { base, key_next: true }) | Some(Frame::Seq { base, .. }) => path.truncate(*base),
        _ => {}
    }
}
