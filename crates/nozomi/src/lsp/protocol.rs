//! LSP JSON-RPC stdio framing (`Content-Length` headers).

use nozomi_compiler::json::Json;
use std::io::{self, BufRead, Write};

const MAX_CONTENT_LENGTH: usize = 64 * 1024 * 1024;

/// Read one framed JSON-RPC message body from `reader`.
/// Returns `Ok(None)` on clean EOF before any header bytes.
pub fn read_message<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    let mut content_length: Option<usize> = None;
    let mut saw_header = false;

    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;

        if n == 0 {
            return if saw_header {
                Err(io::Error::new(io::ErrorKind::UnexpectedEof, "EOF inside LSP headers"))
            } else {
                Ok(None)
            };
        }

        let trimmed = line.trim_end_matches(['\r', '\n']);

        if trimmed.is_empty() {
            if saw_header {
                break;
            }

            continue;
        }

        saw_header = true;

        if let Some((name, value)) = trimmed.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                let len: usize = value
                    .trim()
                    .parse()
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid Content-Length"))?;
                if len > MAX_CONTENT_LENGTH {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "Content-Length too large"));
                }

                content_length = Some(len);
            }
        }
    }

    let len =
        content_length.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing Content-Length header"))?;
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    String::from_utf8(body)
        .map(Some)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("invalid UTF-8 body: {e}")))
}

/// Write one framed JSON-RPC message to `writer` and flush it.
pub fn write_message<W: Write>(writer: &mut W, payload: &Json) -> io::Result<()> {
    let body = payload.to_json_string();
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    writer.flush()
}

pub fn response_ok(id: Json, result: Json) -> Json {
    Json::Object(vec![("jsonrpc".into(), Json::Str("2.0".into())), ("id".into(), id), ("result".into(), result)])
}

pub fn response_err(id: Json, code: i64, message: &str) -> Json {
    let error = Json::Object(vec![("code".into(), Json::Int(code)), ("message".into(), Json::Str(message.into()))]);
    Json::Object(vec![("jsonrpc".into(), Json::Str("2.0".into())), ("id".into(), id), ("error".into(), error)])
}

pub fn notification(method: &str, params: Json) -> Json {
    Json::Object(vec![
        ("jsonrpc".into(), Json::Str("2.0".into())),
        ("method".into(), Json::Str(method.into())),
        ("params".into(), params),
    ])
}

pub fn request(id: &str, method: &str, params: Json) -> Json {
    Json::Object(vec![
        ("jsonrpc".into(), Json::Str("2.0".into())),
        ("id".into(), Json::Str(id.into())),
        ("method".into(), Json::Str(method.into())),
        ("params".into(), params),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Read};

    /// Reader that yields at most `chunk` bytes per `read` call.
    struct Chunked<'a> {
        data: &'a [u8],
        pos: usize,
        chunk: usize,
    }

    impl Read for Chunked<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let left = self.data.len() - self.pos;
            let n = left.min(buf.len()).min(self.chunk);
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    #[test]
    fn reads_multiple_messages_in_one_buffer_and_split_reads() {
        let mut wire = Vec::new();
        let m1 = notification("first", Json::Str("café 😀".into()));
        let m2 = response_ok(Json::Int(7), Json::Null);
        write_message(&mut wire, &m1).unwrap();
        write_message(&mut wire, &m2).unwrap();

        // Both messages in one slice:
        let mut cursor = io::Cursor::new(wire.as_slice());
        assert_eq!(read_message(&mut cursor).unwrap(), Some(m1.to_json_string()));
        assert_eq!(read_message(&mut cursor).unwrap(), Some(m2.to_json_string()));
        assert_eq!(read_message(&mut cursor).unwrap(), None);

        // One byte at a time (split across many reads):
        let mut slow = BufReader::new(Chunked { data: &wire, pos: 0, chunk: 1 });
        assert_eq!(read_message(&mut slow).unwrap(), Some(m1.to_json_string()));
        assert_eq!(read_message(&mut slow).unwrap(), Some(m2.to_json_string()));
        assert_eq!(read_message(&mut slow).unwrap(), None);
    }
}
