//! LSP positions (UTF-16 and UTF-8), ranges, and `file://` URIs.

use nozomi_compiler::json::Json;
use std::ops::Range as ByteRange;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionEncoding {
    Utf16,
    Utf8,
}

impl PositionEncoding {
    pub fn as_str(self) -> &'static str {
        match self {
            PositionEncoding::Utf16 => "utf-16",
            PositionEncoding::Utf8 => "utf-8",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: usize,
    pub character: usize,
}

impl Position {
    pub fn to_json(self) -> Json {
        Json::Object(vec![
            ("line".into(), Json::Int(self.line as i64)),
            ("character".into(), Json::Int(self.character as i64)),
        ])
    }

    pub fn from_json(v: &Json) -> Option<Self> {
        Some(Position { line: v.get("line")?.usize()?, character: v.get("character")?.usize()? })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LspRange {
    pub start: Position,
    pub end: Position,
}

impl LspRange {
    pub fn to_json(self) -> Json {
        Json::Object(vec![("start".into(), self.start.to_json()), ("end".into(), self.end.to_json())])
    }

    pub fn from_json(v: &Json) -> Option<Self> {
        Some(LspRange { start: Position::from_json(v.get("start")?)?, end: Position::from_json(v.get("end")?)? })
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.start <= other.end && other.start <= self.end
    }
}

/// Precomputed line boundaries (`\r\n`, `\n`, or `\r`) for fast offset <-> position conversion.
pub struct LineIndex<'a> {
    text: &'a str,
    /// `(line_start, line_content_end)` byte offsets for each 0-based line.
    lines: Vec<(usize, usize)>,
}

impl<'a> LineIndex<'a> {
    pub fn new(text: &'a str) -> Self {
        let bytes = text.as_bytes();
        let mut lines = Vec::new();
        let mut start = 0;
        let mut i = 0;

        while i < bytes.len() {
            if bytes[i] == b'\r' {
                lines.push((start, i));
                i += if bytes.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
                start = i;
            } else if bytes[i] == b'\n' {
                lines.push((start, i));
                i += 1;
                start = i;
            } else {
                i += 1;
            }
        }

        lines.push((start, bytes.len()));
        LineIndex { text, lines }
    }

    pub fn offset_to_position(&self, offset: usize, encoding: PositionEncoding) -> Position {
        let mut offset = offset.min(self.text.len());

        while offset > 0 && !self.text.is_char_boundary(offset) {
            offset -= 1;
        }

        let line = match self.lines.binary_search_by_key(&offset, |&(start, _)| start) {
            Ok(idx) => idx,
            Err(next) => next.saturating_sub(1),
        };

        let (start, content_end) = self.lines[line];
        let clamped = offset.min(content_end);
        let prefix = &self.text[start..clamped];

        let character = match encoding {
            PositionEncoding::Utf8 => prefix.len(),
            PositionEncoding::Utf16 => prefix.chars().map(char::len_utf16).sum(),
        };

        Position { line, character }
    }

    pub fn position_to_offset(&self, pos: Position, encoding: PositionEncoding) -> usize {
        let Some(&(start, content_end)) = self.lines.get(pos.line) else {
            return self.text.len();
        };
        let slice = &self.text[start..content_end];

        match encoding {
            PositionEncoding::Utf8 => {
                let mut col = pos.character.min(slice.len());

                while col > 0 && !slice.is_char_boundary(col) {
                    col -= 1;
                }

                start + col
            }
            PositionEncoding::Utf16 => {
                let mut units = 0;

                for (byte_idx, ch) in slice.char_indices() {
                    if units >= pos.character {
                        return start + byte_idx;
                    }

                    let next = units + ch.len_utf16();

                    if next > pos.character {
                        // Position points into the middle of a surrogate pair: snap to char start.
                        return start + byte_idx;
                    }

                    units = next;
                }

                content_end
            }
        }
    }

    pub fn span_to_range(&self, span: &ByteRange<usize>, encoding: PositionEncoding) -> LspRange {
        let start = self.offset_to_position(span.start, encoding);
        let end = self.offset_to_position(span.end.max(span.start), encoding);
        LspRange { start, end }
    }

    pub fn range_to_span(&self, range: &LspRange, encoding: PositionEncoding) -> ByteRange<usize> {
        let start = self.position_to_offset(range.start, encoding);
        let end = self.position_to_offset(range.end, encoding).max(start);
        start..end
    }
}

pub fn path_to_uri(path: &Path) -> String {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
    };
    let abs = without_parents(abs);

    let s = abs.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");

    if !s.starts_with('/') {
        out.push('/');
    }

    for byte in s.bytes() {
        let safe = byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~' | b':');

        if safe {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }

    out
}

/// A file has one address: `shop/../tea/lib.nz` is `tea/lib.nz`. Only if `shop` is a link, it can be
/// another one.
fn without_parents(path: PathBuf) -> PathBuf {
    if !path.components().any(|part| part == Component::ParentDir) {
        return path;
    }

    let mut short = PathBuf::new();

    for part in path.components() {
        if part != Component::ParentDir || !short.pop() {
            short.push(part);
        }
    }

    match path.canonicalize() {
        Ok(real) if short.canonicalize().ok().as_ref() != Some(&real) => real,
        _ => short,
    }
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let mut decoded = Vec::with_capacity(rest.len());
    let bytes = rest.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    decoded.push(val);
                    i += 3;
                    continue;
                }
            }
        }

        decoded.push(bytes[i]);
        i += 1;
    }

    let path_str = String::from_utf8(decoded).ok()?;
    // Handle Windows drive letter URIs like `/C:/foo`.
    let bytes = path_str.as_bytes();

    if cfg!(windows) && bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        Some(PathBuf::from(&path_str[1..]))
    } else {
        Some(PathBuf::from(path_str))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_and_utf8_positions_with_accents_emoji_tabs_and_crlf() {
        // Line 0: "\té😀x\r\n"
        // Bytes: \t (0..1), é (1..3), 😀 (3..7), x (7..8), \r\n (8..10)
        // UTF-16: \t (0..1), é (1..2), 😀 (2..4), x (4..5)
        // Line 1: "ab" -> bytes 10..12
        let text = "\té😀x\r\nab";
        let idx = LineIndex::new(text);

        let x_offset = text.find('x').unwrap();
        assert_eq!(x_offset, 7);
        assert_eq!(idx.offset_to_position(x_offset, PositionEncoding::Utf16), Position { line: 0, character: 4 });
        assert_eq!(idx.offset_to_position(x_offset, PositionEncoding::Utf8), Position { line: 0, character: 7 });

        assert_eq!(idx.position_to_offset(Position { line: 0, character: 4 }, PositionEncoding::Utf16), 7);
        assert_eq!(idx.position_to_offset(Position { line: 0, character: 7 }, PositionEncoding::Utf8), 7);

        // Emoji start & end
        let emoji_offset = text.find('😀').unwrap();
        assert_eq!(emoji_offset, 3);
        assert_eq!(idx.offset_to_position(emoji_offset, PositionEncoding::Utf16), Position { line: 0, character: 2 });
        assert_eq!(idx.offset_to_position(emoji_offset, PositionEncoding::Utf8), Position { line: 0, character: 3 });

        // Second line after \r\n
        let b_offset = text.find('b').unwrap();
        assert_eq!(b_offset, 11);
        assert_eq!(idx.offset_to_position(b_offset, PositionEncoding::Utf16), Position { line: 1, character: 1 });
        assert_eq!(idx.offset_to_position(b_offset, PositionEncoding::Utf8), Position { line: 1, character: 1 });
        assert_eq!(idx.position_to_offset(Position { line: 1, character: 1 }, PositionEncoding::Utf16), 11);
        assert_eq!(idx.position_to_offset(Position { line: 1, character: 1 }, PositionEncoding::Utf8), 11);
    }

    #[test]
    fn uri_round_trip_with_spaces_and_unicode() {
        let p = PathBuf::from("/tmp/my folder/café.nz");
        let uri = path_to_uri(&p);
        assert!(uri.starts_with("file:///tmp/my%20folder/caf"), "{uri}");
        assert_eq!(uri_to_path(&uri), Some(p));
    }
}
