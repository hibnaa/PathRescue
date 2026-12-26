//! Position-tracking JSON reader. Accepts comments and trailing commas (JSONC), because VS Code
//! and several other tools write them.

use super::{esc, parse_err, Node, Style};
use crate::error::{Error, Result};
use std::collections::HashSet;

const MAX_DEPTH: usize = 256;

struct P<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
    base: usize,
    out: Vec<Node>,
    path: String,
}

pub fn scan(text: &str) -> Result<Vec<Node>> {
    scan_at(text, 0, String::new())
}

fn scan_at(s: &str, base: usize, prefix: String) -> Result<Vec<Node>> {
    let mut p = P { s, b: s.as_bytes(), i: 0, base, out: vec![], path: prefix };
    p.ws()?;
    p.value(0)?;
    p.ws()?;
    if p.i != p.b.len() {
        return Err(p.err("trailing characters"));
    }
    Ok(p.out)
}

fn each_line(text: &str, mut f: impl FnMut(usize, usize, &str) -> Result<()>) -> Result<()> {
    let mut start = 0;
    for (no, line) in text.split_inclusive('\n').enumerate() {
        let body = line.trim_end_matches(['\n', '\r']);
        if !body.trim().is_empty() {
            f(no, start, body)?;
        }
        start += line.len();
    }
    Ok(())
}

pub fn scan_lines(text: &str, keep: Option<&dyn Fn(&str) -> bool>) -> Result<Vec<Node>> {
    let mut out = vec![];
    each_line(text, |no, start, body| {
        if keep.is_none_or(|k| k(body)) {
            out.extend(scan_at(body, start, format!("L{no}"))?);
        }
        Ok(())
    })?;
    Ok(out)
}

pub fn scan_selected(text: &str, lines: &HashSet<usize>) -> Result<Vec<Node>> {
    let mut out = vec![];
    each_line(text, |no, start, body| {
        if lines.contains(&no) {
            out.extend(scan_at(body, start, format!("L{no}"))?);
        }
        Ok(())
    })?;
    Ok(out)
}

pub fn line_of(locator: &str) -> Option<usize> {
    locator.strip_prefix('L')?.split('/').next()?.parse().ok()
}

impl P<'_> {
    fn err(&self, m: &str) -> Error {
        parse_err("JSON", self.base + self.i, m)
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn ws(&mut self) -> Result<()> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => self.i += 1,
                Some(b'/') if self.b.get(self.i + 1) == Some(&b'/') => {
                    while self.peek().is_some_and(|c| c != b'\n') {
                        self.i += 1;
                    }
                }
                Some(b'/') if self.b.get(self.i + 1) == Some(&b'*') => {
                    let end = self.s[self.i + 2..].find("*/").ok_or_else(|| self.err("open comment"))?;
                    self.i += end + 4;
                }
                _ => return Ok(()),
            }
        }
    }

    fn string(&mut self) -> Result<(String, std::ops::Range<usize>)> {
        let start = self.i;
        self.i += 1;
        let mut plain = true;
        loop {
            match self.peek() {
                None => return Err(self.err("unterminated string")),
                Some(b'"') => break,
                Some(b'\\') => {
                    plain = false;
                    self.i += 2;
                }
                Some(c) if c < 0x20 => return Err(self.err("control character in string")),
                Some(_) => self.i += 1,
            }
        }
        self.i += 1;
        let raw = self.s.get(start..self.i).ok_or_else(|| self.err("invalid escape"))?;
        let value = if plain {
            raw[1..raw.len() - 1].to_string()
        } else {
            serde_json::from_str(raw).map_err(|e| self.err(&e.to_string()))?
        };
        Ok((value, self.base + start..self.base + self.i))
    }

    fn push(&mut self, is_key: bool, value: String, span: std::ops::Range<usize>) {
        let locator = if is_key { format!("{}#key", self.path) } else { self.path.clone() };
        self.out.push(Node { locator, is_key, value, span, style: Style::JsonString });
    }

    fn value(&mut self, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(self.err("nested too deeply"));
        }
        let parent = self.path.len();
        match self.peek() {
            Some(b'"') => {
                let (v, span) = self.string()?;
                self.push(false, v, span);
            }
            Some(b'{') => {
                self.i += 1;
                loop {
                    self.ws()?;
                    match self.peek() {
                        Some(b'}') => break,
                        Some(b'"') => {}
                        _ => return Err(self.err("expected a key")),
                    }
                    let (key, span) = self.string()?;
                    self.path.push('/');
                    self.path.push_str(&esc(&key));
                    self.push(true, key, span);
                    self.ws()?;
                    if self.peek() != Some(b':') {
                        return Err(self.err("expected ':'"));
                    }
                    self.i += 1;
                    self.ws()?;
                    self.value(depth + 1)?;
                    self.path.truncate(parent);
                    if !self.comma(b'}')? {
                        break;
                    }
                }
                self.i += 1;
            }
            Some(b'[') => {
                self.i += 1;
                let mut n = 0;
                loop {
                    self.ws()?;
                    if self.peek() == Some(b']') {
                        break;
                    }
                    self.path.push_str(&format!("/{n}"));
                    self.value(depth + 1)?;
                    self.path.truncate(parent);
                    n += 1;
                    if !self.comma(b']')? {
                        break;
                    }
                }
                self.i += 1;
            }
            Some(_) => {
                let start = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c)) {
                    self.i += 1;
                }
                let tok = &self.s[start..self.i];
                if tok.is_empty() || serde_json::from_str::<serde_json::Value>(tok).is_err() {
                    self.i = start;
                    return Err(self.err("unexpected token"));
                }
            }
            None => return Err(self.err("unexpected end")),
        }
        Ok(())
    }

    /// Consumes a comma; returns false when positioned on the closing bracket.
    fn comma(&mut self, close: u8) -> Result<bool> {
        self.ws()?;
        match self.peek() {
            Some(b',') => {
                self.i += 1;
                Ok(true)
            }
            Some(c) if c == close => Ok(false),
            _ => Err(self.err("expected ',' or a closing bracket")),
        }
    }
}
