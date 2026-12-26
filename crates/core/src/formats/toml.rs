use super::{esc, parse_err, Node, Style};
use crate::error::Result;
use std::ops::Range;
use toml_edit::{Document, Item, Key, Table, TableLike, Value};

struct Ctx<'a> {
    text: &'a str,
    out: Vec<Node>,
}

pub fn scan(text: &str) -> Result<Vec<Node>> {
    let doc = Document::parse(text)
        .map_err(|e| parse_err("TOML", e.span().map_or(0, |s| s.start), e.message()))?;
    let mut c = Ctx { text, out: vec![] };
    c.table(doc.as_table(), "");
    c.out.sort_by_key(|n| n.span.start);
    Ok(c.out)
}

impl Ctx<'_> {
    fn style(&self, span: &Range<usize>, key: bool) -> Style {
        let raw = &self.text[span.clone()];
        match raw.as_bytes() {
            [b'"', b'"', b'"', ..] | [b'\'', b'\'', b'\'', ..] => Style::ReadOnly,
            [b'"', ..] => Style::TomlBasic,
            [b'\'', ..] => Style::TomlLiteral,
            _ if key => Style::TomlBareKey,
            _ => Style::ReadOnly,
        }
    }

    fn key(&mut self, key: &Key, path: &str) {
        if let Some(span) = key.span() {
            let style = self.style(&span, true);
            self.out.push(Node {
                locator: format!("{path}#key"),
                is_key: true,
                value: key.get().to_string(),
                span,
                style,
            });
        }
    }

    fn table(&mut self, t: &Table, path: &str) {
        self.like(t, path, |k| t.key(k));
    }

    fn like<'k>(&mut self, t: &dyn TableLike, path: &str, key: impl Fn(&str) -> Option<&'k Key>) {
        for (k, item) in t.iter() {
            let p = format!("{path}/{}", esc(k));
            if let Some(key) = key(k) {
                self.key(key, &p);
            }
            match item {
                Item::Value(v) => self.value(v, &p),
                Item::Table(t) => self.table(t, &p),
                Item::ArrayOfTables(a) => {
                    for (i, t) in a.iter().enumerate() {
                        self.table(t, &format!("{p}/{i}"));
                    }
                }
                Item::None => {}
            }
        }
    }

    fn value(&mut self, v: &Value, path: &str) {
        match v {
            Value::String(s) => {
                if let Some(span) = v.span() {
                    let style = self.style(&span, false);
                    self.out.push(Node {
                        locator: path.to_string(),
                        is_key: false,
                        value: s.value().clone(),
                        span,
                        style,
                    });
                }
            }
            Value::Array(a) => {
                for (i, v) in a.iter().enumerate() {
                    self.value(v, &format!("{path}/{i}"));
                }
            }
            Value::InlineTable(t) => self.like(t, path, |k| t.key(k)),
            _ => {}
        }
    }
}
