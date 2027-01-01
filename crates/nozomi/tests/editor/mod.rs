//! A client for `nozomi lsp`, as an editor has one.

#![allow(dead_code)]

use nozomi_compiler::json::{self, Json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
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

fn frame(msg: &Json) -> Vec<u8> {
    let body = msg.to_json_string();
    format!("Content-Length: {}\r\n\r\n{}", body.len(), body).into_bytes()
}

fn read_msg_raw(reader: &mut BufReader<ChildStdout>) -> Result<Json, String> {
    let mut len: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).map_err(|e| format!("read header: {e}"))?;
        if n == 0 {
            return Err("unexpected EOF from nozomi lsp (possible panic)".into());
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if len.is_some() {
                break;
            }
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = Some(v.trim().parse().map_err(|e| format!("bad Content-Length: {e}"))?);
            }
        }
    }
    let mut body = vec![0u8; len.ok_or("missing Content-Length")?];
    reader.read_exact(&mut body).map_err(|e| format!("read body: {e}"))?;
    let text = String::from_utf8(body).map_err(|e| format!("non-utf8 body: {e}"))?;
    json::parse(&text).ok_or_else(|| format!("invalid JSON from server: {text}"))
}

pub struct LspClient {
    pub child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<Result<Json, String>>,
    next_id: i64,
    pub pending_diags: Vec<Json>,
    /// To what was asked without waiting, by the number of the question.
    pub answers: HashMap<i64, Json>,
    /// What the server wrote for its log.
    pub log: Arc<Mutex<String>>,
}

impl LspClient {
    pub fn start(std_cache: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_nozomi"))
            .arg("lsp")
            .env("NOZOMI_STD_CACHE", std_cache)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn nozomi lsp");
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (mut stderr, log) = (child.stderr.take().unwrap(), Arc::new(Mutex::new(String::new())));
        let written = Arc::clone(&log);
        std::thread::spawn(move || {
            let mut part = [0; 4096];

            while let Ok(n @ 1..) = stderr.read(&mut part) {
                written.lock().unwrap().push_str(&String::from_utf8_lossy(&part[..n]));
            }
        });
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || loop {
            let res = read_msg_raw(&mut stdout);
            let is_err = res.is_err();
            if tx.send(res).is_err() || is_err {
                break;
            }
        });
        LspClient { child, stdin, rx, next_id: 1, pending_diags: Vec::new(), answers: HashMap::new(), log }
    }

    pub fn next_id(&self) -> i64 {
        self.next_id
    }

    pub fn send(&mut self, msg: &Json) -> Result<(), String> {
        self.stdin.write_all(&frame(msg)).map_err(|e| format!("write: {e}"))?;
        self.stdin.flush().map_err(|e| format!("flush: {e}"))
    }

    pub fn notify(&mut self, method: &str, params: Json) -> Result<(), String> {
        self.send(&Json::Object(vec![
            ("jsonrpc".into(), Json::Str("2.0".into())),
            ("method".into(), Json::Str(method.into())),
            ("params".into(), params),
        ]))
    }

    /// Asks without waiting. The answer is in `answers` once a later `call` has its own.
    pub fn ask(&mut self, method: &str, params: Json) -> Result<i64, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&Json::Object(vec![
            ("jsonrpc".into(), Json::Str("2.0".into())),
            ("id".into(), Json::Int(id)),
            ("method".into(), Json::Str(method.into())),
            ("params".into(), params),
        ]))?;
        Ok(id)
    }

    pub fn call(&mut self, method: &str, params: Json, limit: Duration) -> Result<Json, String> {
        let id = self.ask(method, params)?;
        let deadline = Instant::now() + limit;
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err(format!("{method} took longer than {}ms", limit.as_millis()));
            }
            let msg =
                self.rx.recv_timeout(rem).map_err(|_| format!("{method} timed out (>{}ms)", limit.as_millis()))??;
            if let Some(answered) = msg.get("id").and_then(Json::i64) {
                if answered == id {
                    return Ok(msg);
                }
                self.answers.insert(answered, msg);
                continue;
            }
            if msg.get("method").and_then(Json::str) == Some("textDocument/publishDiagnostics") {
                self.pending_diags.push(msg);
            }
        }
    }

    pub fn next_diags(&mut self, uri: &str, limit: Duration) -> Result<Vec<Json>, String> {
        if let Some(pos) = self
            .pending_diags
            .iter()
            .position(|m| m.get("params").and_then(|p| p.get("uri")).and_then(Json::str) == Some(uri))
        {
            let m = self.pending_diags.remove(pos);
            return Ok(m.get("params").unwrap().get("diagnostics").unwrap().items().to_vec());
        }
        let deadline = Instant::now() + limit;
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err(format!("publishDiagnostics timed out (>{}ms)", limit.as_millis()));
            }
            let msg = self
                .rx
                .recv_timeout(rem)
                .map_err(|_| format!("publishDiagnostics timed out (>{}ms)", limit.as_millis()))??;
            if msg.get("method").and_then(Json::str) == Some("textDocument/publishDiagnostics") {
                let msg_uri = msg.get("params").and_then(|p| p.get("uri")).and_then(Json::str).unwrap_or("");
                if msg_uri == uri {
                    return Ok(msg.get("params").unwrap().get("diagnostics").unwrap().items().to_vec());
                }
                self.pending_diags.push(msg);
            }
        }
    }

    pub fn initialize(&mut self) -> Result<(), String> {
        let _ = self.call(
            "initialize",
            Json::Object(vec![("capabilities".into(), Json::Object(vec![]))]),
            Duration::from_secs(10),
        )?;
        self.notify("initialized", Json::Object(vec![]))
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Lines of `text` (matching LSP line semantics: split on `\n`, stripping trailing `\r`).
pub fn lsp_lines(text: &str) -> Vec<&str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect()
}

/// Validate that a UTF-16 `(line, character)` position lies inside `text`.
pub fn check_pos_in_bounds(text: &str, line: i64, ch: i64, what: &str) -> Result<(), String> {
    let lines = lsp_lines(text);
    if line < 0 || (line as usize) >= lines.len() {
        return Err(format!("{what}: line {line} out of bounds (lines={})", lines.len()));
    }
    let line_utf16 = lines[line as usize].encode_utf16().count() as i64;
    if ch < 0 || ch > line_utf16 {
        return Err(format!("{what}: char {ch} out of bounds on line {line} (utf16 len={line_utf16})"));
    }
    Ok(())
}

pub fn check_range_in_bounds(text: &str, range: &Json, what: &str) -> Result<(), String> {
    let s = range.get("start").ok_or_else(|| format!("{what}: missing start"))?;
    let e = range.get("end").ok_or_else(|| format!("{what}: missing end"))?;
    let (sl, sc) =
        (s.get("line").and_then(Json::i64).unwrap_or(-1), s.get("character").and_then(Json::i64).unwrap_or(-1));
    let (el, ec) =
        (e.get("line").and_then(Json::i64).unwrap_or(-1), e.get("character").and_then(Json::i64).unwrap_or(-1));
    check_pos_in_bounds(text, sl, sc, what)?;
    check_pos_in_bounds(text, el, ec, what)?;
    if (el, ec) < (sl, sc) {
        return Err(format!("{what}: end ({el},{ec}) < start ({sl},{sc})"));
    }
    Ok(())
}

/// Convert UTF-16 `(line, character)` to byte offset in `text`.
pub fn utf16_to_byte(text: &str, line: usize, ch: usize) -> Option<usize> {
    let mut cur_line = 0usize;
    let mut line_start = 0usize;
    for (idx, b) in text.bytes().enumerate() {
        if cur_line == line {
            break;
        }
        if b == b'\n' {
            cur_line += 1;
            line_start = idx + 1;
        }
    }
    if cur_line != line {
        return None;
    }
    let rest = &text[line_start..];
    let line_str = rest.split('\n').next().unwrap_or("").trim_end_matches('\r');
    let mut u16_off = 0usize;
    for (byte_i, c) in line_str.char_indices() {
        if u16_off == ch {
            return Some(line_start + byte_i);
        }
        u16_off += c.len_utf16();
    }
    if u16_off == ch {
        Some(line_start + line_str.len())
    } else {
        None
    }
}

/// Apply a list of LSP `TextEdit`s (sorted reverse by start offset) to `text`.
pub fn apply_text_edits(text: &str, edits: &[Json]) -> Result<String, String> {
    let mut spans: Vec<(usize, usize, String)> = Vec::new();
    for ed in edits {
        let range = ed.get("range").ok_or("edit missing range")?;
        check_range_in_bounds(text, range, "textEdit")?;
        let s = range.get("start").unwrap();
        let e = range.get("end").unwrap();
        let sb = utf16_to_byte(
            text,
            s.get("line").unwrap().i64().unwrap() as usize,
            s.get("character").unwrap().i64().unwrap() as usize,
        )
        .ok_or("start utf16_to_byte failed")?;
        let eb = utf16_to_byte(
            text,
            e.get("line").unwrap().i64().unwrap() as usize,
            e.get("character").unwrap().i64().unwrap() as usize,
        )
        .ok_or("end utf16_to_byte failed")?;
        let new_text = ed.get("newText").and_then(Json::str).unwrap_or("").to_string();
        spans.push((sb, eb, new_text));
    }
    spans.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let mut out = text.to_string();
    for (s, e, new_t) in spans {
        out.replace_range(s..e, &new_t);
    }
    Ok(out)
}
