//! One path per line: M3U playlists, Blender's recent files and bookmarks.

use super::{Node, Style};

/// Every line becomes a value, addressed by its number. Lines that are no paths, such as comments and
/// section headers, are never edited because callers only touch absolute paths.
pub fn scan(text: &str) -> Vec<Node> {
    let mut start = 0;
    let mut out = vec![];
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let body = line.trim_end_matches(['\n', '\r']);
        out.push(Node {
            locator: format!("/{i}"),
            is_key: false,
            value: body.into(),
            span: start..start + body.len(),
            style: Style::Line,
        });
        start += line.len();
    }
    out
}
