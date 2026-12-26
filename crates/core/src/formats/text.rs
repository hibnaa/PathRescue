//! Lossless decoding of text files. Only encodings that round-trip exactly are accepted.

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

pub fn decode(bytes: &[u8]) -> Result<(Encoding, String)> {
    let unsupported = |m: &str| Error::Unsupported(m.to_string());
    let utf16 = |body: &[u8], conv: fn([u8; 2]) -> u16| -> Result<String> {
        if body.len() % 2 != 0 {
            return Err(unsupported("truncated UTF-16 text"));
        }
        let units: Vec<u16> = body.chunks_exact(2).map(|c| conv([c[0], c[1]])).collect();
        String::from_utf16(&units).map_err(|_| unsupported("invalid UTF-16 text"))
    };
    if let Some(body) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        let s = std::str::from_utf8(body).map_err(|_| unsupported("invalid UTF-8 text"))?;
        return Ok((Encoding::Utf8Bom, s.to_string()));
    }
    if let Some(body) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return Ok((Encoding::Utf16Le, utf16(body, u16::from_le_bytes)?));
    }
    if let Some(body) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return Ok((Encoding::Utf16Be, utf16(body, u16::from_be_bytes)?));
    }
    let s = std::str::from_utf8(bytes)
        .map_err(|_| unsupported("text is neither UTF-8 nor UTF-16; legacy code pages are read-only"))?;
    Ok((Encoding::Utf8, s.to_string()))
}

pub fn encode(encoding: Encoding, text: &str) -> Vec<u8> {
    match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF], text.as_bytes()].concat(),
        Encoding::Utf16Le => [0xFF, 0xFE]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect(),
        Encoding::Utf16Be => [0xFE, 0xFF]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
            .collect(),
    }
}
