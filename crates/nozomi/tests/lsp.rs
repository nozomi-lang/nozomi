//! End-to-end tests speaking LSP over stdin/stdout to the real `nozomi lsp` binary.

use nozomi_compiler::disk::for_test;
use nozomi_compiler::json::{self, Json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

fn workspace(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lsp-tests").join(format!("{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn path_to_uri(path: &Path) -> String {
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

fn uri_to_path(uri: &str) -> PathBuf {
    let rest = uri.strip_prefix("file://").unwrap();
    let mut bytes = Vec::new();
    let raw = rest.as_bytes();
    let mut i = 0;

    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Ok(hex) = std::str::from_utf8(&raw[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    bytes.push(b);
                    i += 3;
                    continue;
                }
            }
        }

        bytes.push(raw[i]);
        i += 1;
    }

    PathBuf::from(String::from_utf8(bytes).unwrap())
}

fn frame(msg: &Json) -> Vec<u8> {
    let body = msg.to_json_string();
    format!("Content-Length: {}\r\n\r\n{}", body.len(), body).into_bytes()
}

fn read_msg(reader: &mut BufReader<ChildStdout>) -> Json {
    let mut len: Option<usize> = None;

    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).expect("read header");
        assert!(n > 0, "unexpected EOF from nozomi lsp");
        let trimmed = line.trim_end_matches(['\r', '\n']);

        if trimmed.is_empty() {
            if len.is_some() {
                break;
            }

            continue;
        }

        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = Some(v.trim().parse().unwrap());
            }
        }
    }

    let mut body = vec![0u8; len.expect("Content-Length")];
    reader.read_exact(&mut body).expect("read body");
    let text = String::from_utf8(body).expect("utf-8 body");
    json::parse(&text).unwrap_or_else(|| panic!("invalid JSON from server: {text}"))
}

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
    pending_diags: Vec<Json>,
}

impl Client {
    fn start(std_cache: &Path) -> Self {
        Self::of(Command::new(env!("CARGO_BIN_EXE_nozomi")).arg("lsp").env("NOZOMI_STD_CACHE", std_cache))
    }

    fn of(server: &mut Command) -> Self {
        let mut child = server
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn nozomi lsp");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Client { child, stdin, stdout, next_id: 1, pending_diags: Vec::new() }
    }

    fn send_raw(&mut self, bytes: &[u8]) {
        self.stdin.write_all(bytes).unwrap();
        self.stdin.flush().unwrap();
    }

    fn send(&mut self, msg: &Json) {
        let bytes = frame(msg);
        self.send_raw(&bytes);
    }

    fn request(&mut self, method: &str, params: Json) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        let msg = Json::Object(vec![
            ("jsonrpc".into(), Json::Str("2.0".into())),
            ("id".into(), Json::Int(id)),
            ("method".into(), Json::Str(method.into())),
            ("params".into(), params),
        ]);
        self.send(&msg);
        id
    }

    fn notify(&mut self, method: &str, params: Json) {
        let msg = Json::Object(vec![
            ("jsonrpc".into(), Json::Str("2.0".into())),
            ("method".into(), Json::Str(method.into())),
            ("params".into(), params),
        ]);
        self.send(&msg);
    }

    fn wait_response(&mut self, id: i64) -> Json {
        loop {
            let msg = read_msg(&mut self.stdout);

            if msg.get("id").and_then(Json::i64) == Some(id) {
                return msg;
            }

            if msg.get("method").and_then(Json::str) == Some("textDocument/publishDiagnostics") {
                self.pending_diags.push(msg);
            }
        }
    }

    fn call(&mut self, method: &str, params: Json) -> Json {
        let id = self.request(method, params);
        self.wait_response(id)
    }

    fn next_diagnostics_for(&mut self, uri: &str) -> Vec<Json> {
        if let Some(pos) = self
            .pending_diags
            .iter()
            .position(|m| m.get("params").and_then(|p| p.get("uri")).and_then(Json::str) == Some(uri))
        {
            let m = self.pending_diags.remove(pos);
            return m.get("params").unwrap().get("diagnostics").unwrap().items().to_vec();
        }

        loop {
            let msg = read_msg(&mut self.stdout);

            if msg.get("method").and_then(Json::str) == Some("textDocument/publishDiagnostics") {
                let msg_uri = msg.get("params").and_then(|p| p.get("uri")).and_then(Json::str).unwrap_or("");

                if msg_uri == uri {
                    return msg.get("params").unwrap().get("diagnostics").unwrap().items().to_vec();
                }

                self.pending_diags.push(msg);
            }
        }
    }

    fn initialize(&mut self, utf8: bool, doc_changes: bool) -> Json {
        let mut caps = Vec::new();

        if utf8 {
            caps.push((
                "general".into(),
                Json::Object(vec![(
                    "positionEncodings".into(),
                    Json::Array(vec![Json::Str("utf-8".into()), Json::Str("utf-16".into())]),
                )]),
            ));
        }

        if doc_changes {
            caps.push((
                "workspace".into(),
                Json::Object(vec![(
                    "workspaceEdit".into(),
                    Json::Object(vec![("documentChanges".into(), Json::Bool(true))]),
                )]),
            ));
        }

        let resp = self.call("initialize", Json::Object(vec![("capabilities".into(), Json::Object(caps))]));
        self.notify("initialized", Json::Object(vec![]));
        resp
    }

    /// With a folder that is open in the editor.
    fn initialize_in(&mut self, folder: &Path) {
        let folder = Json::Object(vec![
            ("uri".into(), Json::Str(path_to_uri(folder))),
            ("name".into(), Json::Str("folder".into())),
        ]);
        let params =
            vec![("capabilities".into(), Json::Object(vec![])), ("workspaceFolders".into(), Json::Array(vec![folder]))];
        self.call("initialize", Json::Object(params));
        self.notify("initialized", Json::Object(vec![]));
    }

    fn did_open(&mut self, uri: &str, version: i64, text: &str) {
        self.notify(
            "textDocument/didOpen",
            Json::Object(vec![(
                "textDocument".into(),
                Json::Object(vec![
                    ("uri".into(), Json::Str(uri.into())),
                    ("languageId".into(), Json::Str("nozomi".into())),
                    ("version".into(), Json::Int(version)),
                    ("text".into(), Json::Str(text.into())),
                ]),
            )]),
        );
    }

    fn did_change_full(&mut self, uri: &str, version: i64, text: &str) {
        self.notify(
            "textDocument/didChange",
            Json::Object(vec![
                (
                    "textDocument".into(),
                    Json::Object(vec![("uri".into(), Json::Str(uri.into())), ("version".into(), Json::Int(version))]),
                ),
                (
                    "contentChanges".into(),
                    Json::Array(vec![Json::Object(vec![("text".into(), Json::Str(text.into()))])]),
                ),
            ]),
        );
    }

    fn did_change_range(&mut self, uri: &str, version: i64, sl: i64, sc: i64, el: i64, ec: i64, text: &str) {
        let range = lsp_range(sl, sc, el, ec);
        self.notify(
            "textDocument/didChange",
            Json::Object(vec![
                (
                    "textDocument".into(),
                    Json::Object(vec![("uri".into(), Json::Str(uri.into())), ("version".into(), Json::Int(version))]),
                ),
                (
                    "contentChanges".into(),
                    Json::Array(vec![Json::Object(vec![
                        ("range".into(), range),
                        ("text".into(), Json::Str(text.into())),
                    ])]),
                ),
            ]),
        );
    }

    /// The time that the server has worked, which other programs on the computer don't change.
    #[cfg(unix)]
    fn processor_seconds(&self) -> f64 {
        let id = self.child.id().to_string();
        let out = Command::new("ps").args(["-o", "time=", "-p", &id]).output().unwrap();
        // `0:01.25`, or `00:00:01` on Linux.
        let parts = String::from_utf8(out.stdout).unwrap();
        parts.trim().split(':').fold(0.0, |all, part| all * 60.0 + part.parse::<f64>().unwrap())
    }

    fn shutdown_and_exit(mut self) -> i32 {
        let resp = self.call("shutdown", Json::Null);
        assert_eq!(resp.get("result"), Some(&Json::Null), "{resp:?}");
        self.notify("exit", Json::Null);
        self.child.wait().unwrap().code().unwrap_or(-1)
    }
}

fn lsp_pos(line: i64, character: i64) -> Json {
    Json::Object(vec![("line".into(), Json::Int(line)), ("character".into(), Json::Int(character))])
}

fn lsp_range(sl: i64, sc: i64, el: i64, ec: i64) -> Json {
    Json::Object(vec![("start".into(), lsp_pos(sl, sc)), ("end".into(), lsp_pos(el, ec))])
}

fn td_pos(uri: &str, line: i64, character: i64) -> Json {
    Json::Object(vec![
        ("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.into()))])),
        ("position".into(), lsp_pos(line, character)),
    ])
}

#[test]
fn help_lists_lsp_command() {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).arg("--help").output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("nozomi lsp"), "{text}");
}

#[test]
fn protocol_lifecycle_unknown_cancelled_and_chunked_framing() {
    let dir = workspace("protocol");
    let cache = dir.join("std-cache");

    // 1. Exit without shutdown returns exit code 1.
    {
        let mut c = Client::start(&cache);
        c.notify("exit", Json::Null);
        let code = c.child.wait().unwrap().code().unwrap_or(-1);
        assert_eq!(code, 1);
    }

    // 2. Normal lifecycle + pre-init error + unknown request/notification + cancel + split/batched framing.
    let mut c = Client::start(&cache);

    // Pre-initialize request gets -32002
    let pre = c.call("textDocument/hover", Json::Object(vec![]));
    assert_eq!(pre.get("error").and_then(|e| e.get("code")).and_then(Json::i64), Some(-32002));

    let init = c.initialize(false, false);
    let caps = init.get("result").unwrap().get("capabilities").unwrap();
    assert_eq!(caps.get("positionEncoding").and_then(Json::str), Some("utf-16"));
    assert_eq!(caps.get("hoverProvider"), Some(&Json::Bool(true)));
    assert_eq!(caps.get("definitionProvider"), Some(&Json::Bool(true)));
    assert_eq!(caps.get("inlayHintProvider"), Some(&Json::Bool(true)));
    assert_eq!(caps.get("documentSymbolProvider"), Some(&Json::Bool(true)));
    let triggers = caps.get("signatureHelpProvider").unwrap().get("triggerCharacters").unwrap().items();
    assert_eq!(triggers.iter().filter_map(Json::str).collect::<Vec<_>>(), [" ", "(", "~"]);
    assert_eq!(caps.get("documentFormattingProvider"), Some(&Json::Bool(true)));

    // Unknown notification (ignored) + unknown request (method not found) in ONE write
    let unknown_notif = frame(&Json::Object(vec![
        ("jsonrpc".into(), Json::Str("2.0".into())),
        ("method".into(), Json::Str("custom/ignored".into())),
        ("params".into(), Json::Object(vec![])),
    ]));
    let unknown_req_id = 50;
    let unknown_req = frame(&Json::Object(vec![
        ("jsonrpc".into(), Json::Str("2.0".into())),
        ("id".into(), Json::Int(unknown_req_id)),
        ("method".into(), Json::Str("custom/unknown".into())),
        ("params".into(), Json::Object(vec![])),
    ]));
    let mut batch = Vec::new();
    batch.extend_from_slice(&unknown_notif);
    batch.extend_from_slice(&unknown_req);
    c.send_raw(&batch);

    let err_resp = c.wait_response(unknown_req_id);
    assert_eq!(err_resp.get("error").and_then(|e| e.get("code")).and_then(Json::i64), Some(-32601));

    // Cancelled request: send cancel right before/with the request in one write, split into tiny chunks.
    let cancel_id = 60;
    let cancel_notif = frame(&Json::Object(vec![
        ("jsonrpc".into(), Json::Str("2.0".into())),
        ("method".into(), Json::Str("$/cancelRequest".into())),
        ("params".into(), Json::Object(vec![("id".into(), Json::Int(cancel_id))])),
    ]));
    let req_msg = frame(&Json::Object(vec![
        ("jsonrpc".into(), Json::Str("2.0".into())),
        ("id".into(), Json::Int(cancel_id)),
        ("method".into(), Json::Str("textDocument/hover".into())),
        ("params".into(), Json::Object(vec![])),
    ]));
    let mut split = Vec::new();
    split.extend_from_slice(&cancel_notif);
    split.extend_from_slice(&req_msg);

    for chunk in split.chunks(3) {
        c.send_raw(chunk);
    }

    let cancelled = c.wait_response(cancel_id);
    assert_eq!(cancelled.get("error").and_then(|e| e.get("code")).and_then(Json::i64), Some(-32800));

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn definition_of_a_call_after_try_else() {
    let dir = workspace("error-from-a-call");
    let path = dir.join("main.nz");
    let line = "  Ok (try n.checked_sub 1 else wrong n)";
    let source = format!(
        "let wrong (n: u32) : String = \"#{{n}}\"\n\nlet less (n: u32) : Result<u32, String> =\n{line}\n\n\
         let main () = print (less 0).is_ok\n"
    );
    std::fs::write(&path, &source).unwrap();
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&path);
    c.did_open(&uri, 1, &source);
    let _ = c.next_diagnostics_for(&uri);

    let answer = c.call("textDocument/definition", td_pos(&uri, 3, line.find("wrong").unwrap() as i64 + 1));
    let place = answer.get("result").unwrap();
    let start = place.get("range").expect("no definition").get("start").unwrap();
    assert_eq!(start.get("line").unwrap().usize().unwrap(), 0);
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// In `use Crate.Helper.{double, half}`, and at a name that came with a `*`.
#[test]
fn definitions_of_several_used_names() {
    let dir = workspace("several-names");
    let main_path = dir.join("main.nz");
    let helper_path = dir.join("helper.nz");
    std::fs::write(&helper_path, "let double (n: u32) = n * 2\nlet half (n: u32) = n / 2\nlet one () : u32 = 1\n")
        .unwrap();
    let source = "mod Helper\n\nuse Crate.Helper.{double, half}\nuse Crate.Helper.*\n\nlet main () = print (double (half one))\n";
    std::fs::write(&main_path, source).unwrap();
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let main_uri = path_to_uri(&main_path);
    c.did_open(&main_uri, 1, source);
    let _ = c.next_diagnostics_for(&main_uri);

    // `Helper`, `half`, `Helper` before the `*`, and `one`.
    for (line, column, found) in [(2, 12, 0), (2, 27, 1), (3, 12, 0), (5, 35, 2)] {
        let answer = c.call("textDocument/definition", td_pos(&main_uri, line, column));
        let place = answer.get("result").unwrap();
        let at = place.get("uri").unwrap_or_else(|| panic!("nothing at {line}:{column}")).str().unwrap();
        assert_eq!(at, path_to_uri(&helper_path), "{line}:{column}");
        let start = place.get("range").unwrap().get("start").unwrap().get("line").unwrap();
        assert_eq!(start.usize().unwrap(), found, "{line}:{column}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn hover_definition_std_and_doc_comments() {
    let dir = workspace("hover-def");
    let cache = dir.join("std-cache");
    let main_path = dir.join("main.nz");
    let helper_path = dir.join("helper.nz");
    let helper_nzi = dir.join("helper.nzi");

    std::fs::write(&helper_nzi, "/// Doubles a number.\nval double : u32 -> u32\n").unwrap();
    std::fs::write(&helper_path, "let double n = n * 2\n").unwrap();
    let main_src = "\
mod Helper

enum Status
  | Pending
  | Done

struct Order
  /// Total cents.
  total: u32
  status: Status

/// Sums every order total.
let sum_orders orders =
  let mut acc: u32 = 0
  for o in orders
    acc += o.total
  acc

let main () =
  let mut xs: Vector<Order> = Vector.new
  xs.push (Order { total: Helper.double 5, status: .Pending })
  let mut s: Set<u32> = Set.new
  _ = s.insert 1
  print \"#{sum_orders xs} #{s.len}\"
";
    std::fs::write(&main_path, main_src).unwrap();

    let mut c = Client::start(&cache);
    c.initialize(false, false);

    let main_uri = path_to_uri(&main_path);
    c.did_open(&main_uri, 1, main_src);
    let diags = c.next_diagnostics_for(&main_uri);
    assert!(diags.is_empty(), "expected clean program, got: {diags:?}");

    // 1. Hover on `sum_orders` call (line 23, col 12) -> inferred `val` signature with `&` borrow + doc comment!
    let hover_sum = c.call("textDocument/hover", td_pos(&main_uri, 23, 12));
    let val = hover_sum.get("result").unwrap().get("contents").unwrap().get("value").unwrap().str().unwrap();
    assert!(val.contains("val sum_orders : &Vector<Order> -> u32"), "unexpected hover:\n{val}");
    assert!(val.contains("Sums every order total."), "missing doc comment:\n{val}");

    // 2. Hover on `Helper.double` (line 20, col 35) -> `val` signature + `.nzi` doc comment!
    let hover_double = c.call("textDocument/hover", td_pos(&main_uri, 20, 35));
    let val = hover_double.get("result").unwrap().get("contents").unwrap().get("value").unwrap().str().unwrap();
    assert!(val.contains("val double : u32 -> u32"), "unexpected hover:\n{val}");
    assert!(val.contains("Doubles a number."), "missing .nzi doc comment:\n{val}");

    // 3. Hover on `s.insert` (line 22, col 10) -> std/set.nzi doc comment + signature!
    let hover_insert = c.call("textDocument/hover", td_pos(&main_uri, 22, 10));
    let val = hover_insert.get("result").unwrap().get("contents").unwrap().get("value").unwrap().str().unwrap();
    assert!(val.contains("val insert : &mut self"), "unexpected hover:\n{val}");
    assert!(val.contains("Adds a value."), "missing std .nzi doc comment:\n{val}");

    // 4. Go-to-definition on `xs.push` (line 20, col 6) -> lands on `std/core/vector.nz` (read-only)!
    let def_push = c.call("textDocument/definition", td_pos(&main_uri, 20, 6));
    let push_loc = def_push.get("result").unwrap();
    let push_uri = push_loc.get("uri").unwrap().str().unwrap();
    assert!(push_uri.ends_with("/std/core/vector.nz"), "expected std/core/vector.nz, got {push_uri}");
    let push_file = uri_to_path(push_uri);
    assert!(push_file.exists(), "cached std file must exist");
    assert!(std::fs::metadata(&push_file).unwrap().permissions().readonly(), "cached std file must be read-only");
    let push_line = push_loc.get("range").unwrap().get("start").unwrap().get("line").unwrap().usize().unwrap();
    let push_text = std::fs::read_to_string(&push_file).unwrap();
    assert!(
        push_text.lines().nth(push_line).unwrap().contains("let push"),
        "expected `let push` at line {push_line}, got {:?}",
        push_text.lines().nth(push_line)
    );

    // 5. Go-to-definition on `Helper.double` -> lands on `helper.nz`!
    let def_double = c.call("textDocument/definition", td_pos(&main_uri, 20, 35));
    let double_uri = def_double.get("result").unwrap().get("uri").unwrap().str().unwrap();
    assert_eq!(double_uri, path_to_uri(&helper_path));

    // 6. Go-to-definition on `o.total` (line 15, col 14) -> lands on `total: u32` in `struct Order` (line 8)!
    let def_field = c.call("textDocument/definition", td_pos(&main_uri, 15, 14));
    let field_line = def_field
        .get("result")
        .unwrap()
        .get("range")
        .unwrap()
        .get("start")
        .unwrap()
        .get("line")
        .unwrap()
        .usize()
        .unwrap();
    assert_eq!(field_line, 8);

    // 7. Go-to-definition on `.Pending` (line 20, col 53) -> lands on `| Pending` (line 3)!
    let def_var = c.call("textDocument/definition", td_pos(&main_uri, 20, 53));
    let var_line = def_var
        .get("result")
        .unwrap()
        .get("range")
        .unwrap()
        .get("start")
        .unwrap()
        .get("line")
        .unwrap()
        .usize()
        .unwrap();
    assert_eq!(var_line, 3);

    // 8. Go-to-definition on `mod Helper` (line 0, col 5) -> lands on `helper.nz`!
    let def_mod = c.call("textDocument/definition", td_pos(&main_uri, 0, 5));
    assert_eq!(def_mod.get("result").unwrap().get("uri").unwrap().str().unwrap(), path_to_uri(&helper_path));

    // 9. Go-to-definition on `s.insert` -> lands on `std/set.nz`!
    let def_set = c.call("textDocument/definition", td_pos(&main_uri, 22, 10));
    let set_uri = def_set.get("result").unwrap().get("uri").unwrap().str().unwrap();
    assert!(set_uri.ends_with("/std/set.nz"), "expected std/set.nz, got {set_uri}");

    // 10. Go-to-definition on type annotation `Order` in `Vector<Order>` (line 19, col 21) -> `struct Order` (line 6)!
    let def_ty = c.call("textDocument/definition", td_pos(&main_uri, 19, 21));
    let ty_line =
        def_ty.get("result").unwrap().get("range").unwrap().get("start").unwrap().get("line").unwrap().usize().unwrap();
    assert_eq!(ty_line, 6);

    // 11. Go-to-definition on static `Vector.push` -> lands on `std/core/vector.nz`!
    let static_src = "let main () =\n  let _ = Vector.push\n  print \"ok\"\n";
    let static_path = dir.join("static_vec.nz");
    std::fs::write(&static_path, static_src).unwrap();
    let static_uri = path_to_uri(&static_path);
    c.did_open(&static_uri, 1, static_src);
    let _ = c.next_diagnostics_for(&static_uri);
    let def_vpush = c.call("textDocument/definition", td_pos(&static_uri, 1, 18));
    let vpush_uri = def_vpush.get("result").unwrap().get("uri").unwrap().str().unwrap();
    assert!(vpush_uri.ends_with("/std/core/vector.nz"), "expected std/core/vector.nz, got {vpush_uri}");

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn unsaved_modules_diagnostics_lint_warnings_and_clearing() {
    let dir = workspace("modules-unsaved");
    let cache = dir.join("std-cache");
    let main_path = dir.join("main.nz");
    let math_path = dir.join("calc.nz");

    // Disk versions are valid!
    let main_disk = "mod Calc\n\nlet main () =\n  let n: u32 = Calc.value\n  print n\n";
    let calc_disk = "let value () : u32 = 42\n";
    std::fs::write(&main_path, main_disk).unwrap();
    std::fs::write(&math_path, calc_disk).unwrap();

    let mut c = Client::start(&cache);
    c.initialize(false, false);

    let main_uri = path_to_uri(&main_path);
    let calc_uri = path_to_uri(&math_path);

    c.did_open(&main_uri, 1, main_disk);
    assert!(c.next_diagnostics_for(&main_uri).is_empty());

    // Edit `calc.nz` IN MEMORY (do NOT write to disk!) to return String instead of u32.
    c.did_open(&calc_uri, 1, "let value () : String = \"oops\"\n");
    let main_diags = c.next_diagnostics_for(&main_uri);
    assert_eq!(main_diags.len(), 1, "error in main.nz from unsaved calc.nz: {main_diags:?}");
    assert_eq!(main_diags[0].get("code").and_then(Json::str), Some("type-mismatch"));
    assert_eq!(main_diags[0].get("severity").and_then(Json::i64), Some(1));

    // Now fix `calc.nz` in memory AND introduce an unused variable warning in `main.nz`.
    c.did_change_full(&calc_uri, 2, "let value () : u32 = 99\n");
    let cleared = c.next_diagnostics_for(&main_uri);
    assert!(cleared.is_empty(), "old diagnostics in main.nz must be cleared: {cleared:?}");

    // Lint warning (unused-variable) with severity 2 and help in relatedInformation.
    let with_warn = "mod Calc\n\nlet main () =\n  let unused: u32 = 1\n  let n: u32 = Calc.value\n  print n\n";
    c.did_change_full(&main_uri, 2, with_warn);
    let warn_diags = c.next_diagnostics_for(&main_uri);
    assert_eq!(warn_diags.len(), 1, "{warn_diags:?}");
    assert_eq!(warn_diags[0].get("code").and_then(Json::str), Some("unused-variable"));
    assert_eq!(warn_diags[0].get("severity").and_then(Json::i64), Some(2));
    let rel = warn_diags[0].get("relatedInformation").unwrap().items();
    assert!(
        rel.iter().any(|r| r.get("message").and_then(Json::str).is_some_and(|m| m.starts_with("help:"))),
        "{rel:?}"
    );

    // Unsaved `.nzi` edit in memory: make `value` private (empty interface) -> `main.nz` gets `private` error!
    let calc_nzi_uri = path_to_uri(&dir.join("calc.nzi"));
    c.did_open(&calc_nzi_uri, 1, "");
    let priv_diags = c.next_diagnostics_for(&main_uri);
    assert!(priv_diags.iter().any(|d| d.get("code").and_then(Json::str) == Some("private")), "{priv_diags:?}");

    // Restore `.nzi` in memory -> error clears!
    c.did_change_full(&calc_nzi_uri, 2, "val value : () -> u32\n");
    let restored_diags = c.next_diagnostics_for(&main_uri);
    assert!(restored_diags.iter().all(|d| d.get("severity").and_then(Json::i64) != Some(1)), "{restored_diags:?}");

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn formatting_and_code_actions_preferred_vs_maybe_and_stale_guard() {
    let dir = workspace("fmt-actions");
    let cache = dir.join("std-cache");
    let main_path = dir.join("main.nz");

    // 1. `Applies::Maybe`: `use-after-move` offering `.clone` with `isPreferred: false`
    let maybe_src = "let main () =\n  let a = \"hi\"\n  let b = a\n  print \"#{a} #{b}\"\n";
    std::fs::write(&main_path, maybe_src).unwrap();

    let mut c = Client::start(&cache);
    c.initialize(false, true);
    let uri = path_to_uri(&main_path);

    c.did_open(&uri, 1, maybe_src);
    let diags = c.next_diagnostics_for(&uri);
    let uam = diags
        .iter()
        .find(|d| d.get("code").and_then(Json::str) == Some("use-after-move"))
        .unwrap_or_else(|| panic!("expected use-after-move, got {diags:?}"));
    let rel = uam.get("relatedInformation").unwrap().items();
    assert!(
        rel.iter().any(|r| r.get("message").and_then(Json::str).is_some_and(|m| m.contains("moved here"))),
        "{rel:?}"
    );
    assert!(
        rel.iter().any(|r| r.get("message").and_then(Json::str).is_some_and(|m| m.starts_with("help:"))),
        "{rel:?}"
    );

    let ca_maybe = c.call(
        "textDocument/codeAction",
        Json::Object(vec![
            ("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.clone()))])),
            ("range".into(), lsp_range(3, 0, 3, 25)),
            ("context".into(), Json::Object(vec![("diagnostics".into(), Json::Array(vec![]))])),
        ]),
    );
    let maybe_actions = ca_maybe.get("result").unwrap().items();
    assert!(!maybe_actions.is_empty(), "expected maybe quickfix");
    assert_eq!(maybe_actions[0].get("isPreferred"), Some(&Json::Bool(false)), "{maybe_actions:?}");
    // Uses versioned documentChanges since client advertised it
    let doc_changes = maybe_actions[0].get("edit").unwrap().get("documentChanges").unwrap().items();
    assert_eq!(doc_changes[0].get("textDocument").unwrap().get("version").and_then(Json::i64), Some(1));

    // 2. `Applies::Machine`: `last-return` offered as preferred quickfix (`isPreferred: true`)
    let machine_src = "let last (names: &Vector<String>) =\n  return names.len\n\nlet main () =\n  let xs = [\"x\"]\n  print (last xs)\n";
    c.did_change_full(&uri, 2, machine_src);
    let machine_diags = c.next_diagnostics_for(&uri);
    assert!(
        machine_diags.iter().any(|d| d.get("code").and_then(Json::str) == Some("last-return")),
        "{machine_diags:?}"
    );

    let ca_machine = c.call(
        "textDocument/codeAction",
        Json::Object(vec![
            ("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.clone()))])),
            ("range".into(), lsp_range(1, 0, 1, 20)),
            ("context".into(), Json::Object(vec![("diagnostics".into(), Json::Array(vec![]))])),
        ]),
    );
    let machine_actions = ca_machine.get("result").unwrap().items();
    assert!(!machine_actions.is_empty(), "expected preferred quickfix");
    assert_eq!(machine_actions[0].get("isPreferred"), Some(&Json::Bool(true)), "{machine_actions:?}");

    // 3. Stale check: once document is edited to a clean version, no code actions are offered.
    let fixed_src =
        "let last (names: &Vector<String>) = names.len\n\nlet main () =\n  let xs = [\"x\"]\n  print (last xs)\n";
    c.did_change_full(&uri, 3, fixed_src);
    assert!(c.next_diagnostics_for(&uri).is_empty());
    let ca_clean = c.call(
        "textDocument/codeAction",
        Json::Object(vec![
            ("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.clone()))])),
            ("range".into(), lsp_range(0, 0, 4, 20)),
            ("context".into(), Json::Object(vec![("diagnostics".into(), Json::Array(vec![]))])),
        ]),
    );
    assert!(ca_clean.get("result").unwrap().items().is_empty());

    // 4. Formatting via `nozomi_syntax::format` (including tabs, accents, emoji, and `\r\n`)
    let unformatted = "let main () =\r\n  let label = \"\té😀\"\r\n  let n = 1_u32\r\n  for x in [n].iter()\r\n    print \"#{label} #{x}\"\r\n";
    c.did_change_full(&uri, 4, unformatted);
    let _ = c.next_diagnostics_for(&uri);
    let fmt_resp = c.call(
        "textDocument/formatting",
        Json::Object(vec![
            ("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.clone()))])),
            (
                "options".into(),
                Json::Object(vec![("tabSize".into(), Json::Int(2)), ("insertSpaces".into(), Json::Bool(true))]),
            ),
        ]),
    );
    let edits = fmt_resp.get("result").unwrap().items();
    assert!(!edits.is_empty(), "expected formatting edit");
    let expected_fmt = nozomi_syntax::format::format(unformatted);
    assert!(expected_fmt.contains("let n = 1u32"), "{expected_fmt}");
    assert!(!expected_fmt.contains(".iter()"), "{expected_fmt}");
    let applied = apply_utf16_edits(unformatted, edits);
    assert_eq!(applied, expected_fmt, "applying LSP formatting edits must match `nozomi fmt`");

    // Formatting already-canonical text returns empty edits
    c.did_change_full(&uri, 5, &expected_fmt);
    let _ = c.next_diagnostics_for(&uri);
    let fmt_clean = c.call(
        "textDocument/formatting",
        Json::Object(vec![
            ("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.clone()))])),
            (
                "options".into(),
                Json::Object(vec![("tabSize".into(), Json::Int(2)), ("insertSpaces".into(), Json::Bool(true))]),
            ),
        ]),
    );
    assert!(fmt_clean.get("result").unwrap().items().is_empty());

    // Closing a file with diagnostics clears them.
    c.did_change_full(&uri, 6, maybe_src);
    assert!(!c.next_diagnostics_for(&uri).is_empty());
    c.notify(
        "textDocument/didClose",
        Json::Object(vec![("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.clone()))]))]),
    );
    assert!(c.next_diagnostics_for(&uri).is_empty());

    assert_eq!(c.shutdown_and_exit(), 0);
}

fn apply_utf16_edits(source: &str, edits: &[Json]) -> String {
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let bytes = source.as_bytes();
    let (mut start, mut i) = (0, 0);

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
    let to_offset = |pos: &Json| -> usize {
        let line = pos.get("line").unwrap().usize().unwrap();
        let ch = pos.get("character").unwrap().usize().unwrap();
        let (ls, le) = lines[line];
        let mut units = 0;

        for (bi, c) in source[ls..le].char_indices() {
            if units >= ch {
                return ls + bi;
            }

            units += c.len_utf16();
        }

        le
    };
    let mut spans: Vec<(usize, usize, String)> = edits
        .iter()
        .map(|e| {
            let r = e.get("range").unwrap();
            (
                to_offset(r.get("start").unwrap()),
                to_offset(r.get("end").unwrap()),
                e.get("newText").unwrap().str().unwrap().to_string(),
            )
        })
        .collect();
    spans.sort_by_key(|(s, e, _)| (*s, *e));
    let mut out = source.to_string();

    for (s, e, new) in spans.into_iter().rev() {
        out.replace_range(s..e, &new);
    }

    out
}

#[test]
fn utf16_and_utf8_encodings_with_accents_emoji_tabs_and_crlf() {
    let dir = workspace("encodings");
    let cache = dir.join("std-cache");
    let path = dir.join("unicode.nz");
    // Line 0: `let greet () = "café 😀"` + \r\n
    // Line 1: `\tlet x = "é😀" + 1` (error on `1` or `+`) + \r\n
    // Line 2: `let main () = print greet` + \r\n
    let src = "let greet () = \"café 😀\"\r\nlet main () =\r\n  let s = \"é😀\"\r\n  let n: u32 = s\r\n  print \"#{greet} #{n}\"\r\n";
    std::fs::write(&path, src).unwrap();
    let uri = path_to_uri(&path);

    // 1. UTF-16 mode
    {
        let mut c = Client::start(&cache);
        let init = c.initialize(false, false);
        assert_eq!(
            init.get("result").unwrap().get("capabilities").unwrap().get("positionEncoding").and_then(Json::str),
            Some("utf-16")
        );
        c.did_open(&uri, 1, src);
        let diags = c.next_diagnostics_for(&uri);
        assert_eq!(diags.len(), 1, "{diags:?}");
        // Error on `s` on line 3 (0-based), col 15
        assert_eq!(diags[0].get("range").unwrap().get("start").unwrap().get("line").and_then(Json::i64), Some(3));
        assert_eq!(diags[0].get("range").unwrap().get("start").unwrap().get("character").and_then(Json::i64), Some(15));

        // Incremental edit on line 0 with UTF-16 positions after `é😀` (replace `😀` with `🎉`):
        // Line 0: `let greet () = "café 😀"` -> bytes: `let greet () = "caf` (19), `é` (2), ` ` (1), `😀` (4), `"` (1)
        // UTF-16 cols: `let greet () = "caf` = 19, `é` = 20, ` ` = 21, `😀` = 21..23
        c.did_change_range(&uri, 2, 0, 21, 0, 23, "🎉");
        let _ = c.next_diagnostics_for(&uri);
        // Hover on `greet` at line 4, col 12
        let h = c.call("textDocument/hover", td_pos(&uri, 4, 12));
        let v = h.get("result").unwrap().get("contents").unwrap().get("value").unwrap().str().unwrap();
        assert!(v.contains("val greet : () -> String"), "{v}");
        assert_eq!(c.shutdown_and_exit(), 0);
    }

    // 2. UTF-8 mode with tabs, `é`, emoji and `\r\n`
    {
        let tab_src = "let main () =\r\n  let s = \"\té😀\"\r\n  let _ = \"é😀\" + s\r\n";
        let mut c = Client::start(&cache);
        let init = c.initialize(true, false);
        assert_eq!(
            init.get("result").unwrap().get("capabilities").unwrap().get("positionEncoding").and_then(Json::str),
            Some("utf-8")
        );
        c.did_open(&uri, 1, tab_src);
        let diags = c.next_diagnostics_for(&uri);
        assert!(!diags.is_empty(), "expected error on string addition");
        // On line 2: `  let _ = "é😀" + s`:
        // `  let _ = "` = 11 bytes, `é` = 2 bytes, `😀` = 4 bytes, `"` = 1 byte -> end of `"é😀"` is byte 18, ` + ` starts at 18
        // Check that UTF-8 character offset for `s` is byte offset (21), not UTF-16 (18)!
        let h = c.call("textDocument/hover", td_pos(&uri, 2, 21));
        let v = h.get("result").unwrap().get("contents").unwrap().get("value").unwrap().str().unwrap();
        assert!(v.contains("let s: String"), "{v}");
        assert_eq!(c.shutdown_and_exit(), 0);
    }
}

#[test]
fn broken_file_still_gives_diagnostics_hover_and_definition() {
    let dir = workspace("broken");
    let cache = dir.join("std-cache");
    let path = dir.join("broken.nz");
    let broken = "\
/// Greets someone.
let greet (name: &String) = \"hi #{name}\"

let main () =
  let msg = greet \"world\"
  let broken = (1 +
  print msg
";
    std::fs::write(&path, broken).unwrap();
    let uri = path_to_uri(&path);

    let mut c = Client::start(&cache);
    c.initialize(false, false);
    c.did_open(&uri, 1, broken);
    let diags = c.next_diagnostics_for(&uri);
    assert!(diags.iter().any(|d| d.get("code").and_then(Json::str) == Some("syntax")), "{diags:?}");

    // Hover on `greet` on line 1 still works despite syntax error on line 5!
    let h = c.call("textDocument/hover", td_pos(&uri, 1, 6));
    let v = h.get("result").unwrap().get("contents").unwrap().get("value").unwrap().str().unwrap();
    assert!(v.contains("val greet"), "{v}");
    assert!(v.contains("Greets someone."), "{v}");

    // Definition on `greet` call on line 4 still jumps to line 1!
    let d = c.call("textDocument/definition", td_pos(&uri, 4, 14));
    let line =
        d.get("result").unwrap().get("range").unwrap().get("start").unwrap().get("line").unwrap().usize().unwrap();
    assert_eq!(line, 1);

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn coalesces_burst_of_changes_without_publishing_stale_diagnostics() {
    let dir = workspace("burst");
    let cache = dir.join("std-cache");
    let path = dir.join("burst.nz");
    let good = "let main () = print \"ok\"\n";
    let bad = "let main () = print (1 + \"bad\")\n";
    std::fs::write(&path, good).unwrap();
    let uri = path_to_uri(&path);

    let mut c = Client::start(&cache);
    c.initialize(false, false);

    // Send didOpen(bad) + didChange(bad2) + didChange(good) in ONE single write!
    let mut burst = Vec::new();
    burst.extend_from_slice(&frame(&Json::Object(vec![
        ("jsonrpc".into(), Json::Str("2.0".into())),
        ("method".into(), Json::Str("textDocument/didOpen".into())),
        (
            "params".into(),
            Json::Object(vec![(
                "textDocument".into(),
                Json::Object(vec![
                    ("uri".into(), Json::Str(uri.clone())),
                    ("languageId".into(), Json::Str("nozomi".into())),
                    ("version".into(), Json::Int(1)),
                    ("text".into(), Json::Str(bad.into())),
                ]),
            )]),
        ),
    ])));
    burst.extend_from_slice(&frame(&Json::Object(vec![
        ("jsonrpc".into(), Json::Str("2.0".into())),
        ("method".into(), Json::Str("textDocument/didChange".into())),
        (
            "params".into(),
            Json::Object(vec![
                (
                    "textDocument".into(),
                    Json::Object(vec![("uri".into(), Json::Str(uri.clone())), ("version".into(), Json::Int(2))]),
                ),
                (
                    "contentChanges".into(),
                    Json::Array(vec![Json::Object(vec![("text".into(), Json::Str(good.into()))])]),
                ),
            ]),
        ),
    ])));
    c.send_raw(&burst);

    // The very first diagnostics published should be for v2 (clean), NOT stale v1 (bad)!
    let diags = c.next_diagnostics_for(&uri);
    assert!(diags.is_empty(), "stale diagnostics from v1 must not be published: {diags:?}");

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_completion_comes_before_the_check_of_the_letter() {
    let dir = workspace("before-check");
    let uri = path_to_uri(&dir.join("main.nz"));
    let text = "let main () =\n  let name = \"Lea\"\n  print name\n";
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    c.did_open(&uri, 1, text);
    assert!(c.next_diagnostics_for(&uri).is_empty());

    c.did_change_range(&uri, 2, 2, 12, 2, 12, ".");
    let completed = c.call("textDocument/completion", td_pos(&uri, 2, 13));
    let labels: Vec<&str> =
        completed.get("result").unwrap().items().iter().filter_map(|i| i.get("label")?.str()).collect();
    assert!(labels.contains(&"trim"), "{labels:?}");
    assert!(c.pending_diags.is_empty(), "the letter was checked first");

    // It is checked after that, also without a next message.
    assert_eq!(c.next_diagnostics_for(&uri), [], "somebody may still type");
    assert_eq!(c.next_diagnostics_for(&uri).len(), 1);
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_script_with_a_line_for_the_system() {
    let dir = workspace("script");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "#!/usr/bin/env -S nozomi run\nlet main () =\n  print (try Fs.read_dir \".\").len\n";
    c.did_open(&uri, 1, source);
    let diags = c.next_diagnostics_for(&uri);
    assert!(diags.is_empty(), "expected a clean script, got: {diags:?}");

    // `read_dir` on the third line.
    let hover = c.call("textDocument/hover", td_pos(&uri, 2, 17));
    let val = hover.get("result").unwrap().get("contents").unwrap().get("value").unwrap().str().unwrap();
    assert!(val.contains("val read_dir : &String") && val.contains("sorted by name"), "unexpected hover:\n{val}");
    let definition = c.call("textDocument/definition", td_pos(&uri, 2, 17));
    let place = format!("{:?}", definition.get("result").unwrap());
    assert!(place.contains("std/fs.nz"), "unexpected definition: {place}");

    let options = Json::Object(vec![("tabSize".into(), Json::Int(2)), ("insertSpaces".into(), Json::Bool(true))]);
    let document = Json::Object(vec![("uri".into(), Json::Str(uri.clone()))]);
    let params = Json::Object(vec![("textDocument".into(), document), ("options".into(), options)]);
    let formatted = c.call("textDocument/formatting", params);
    assert!(formatted.get("result").unwrap().items().is_empty(), "it is formatted already");

    c.did_change_full(&uri, 2, &source.replace("read_dir", "red_dir"));
    assert_eq!(c.next_diagnostics_for(&uri), []);
    let diags = format!("{:?}", c.next_diagnostics_for(&uri));
    assert!(diags.contains("has no `red_dir`") && diags.contains("(\"line\", Int(2))"), "{diags}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The parser makes up names for the parameters of `_ + 1`, `.name` and `(+)`.
#[test]
fn made_up_names_are_not_shown() {
    let dir = workspace("made-up-names");
    let path = dir.join("main.nz");
    let source = "\
struct User
  name: String

let main () =
  let xs: Vector<u8> = [1, 2]
  print \"#{(xs.map (_ + 1)):?}\"
  print (xs.fold 0 (+))
  print \"#{([User { name: \"a\" }].map .name):?}\"
";
    std::fs::write(&path, source).unwrap();
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&path);
    c.did_open(&uri, 1, source);
    let diags = c.next_diagnostics_for(&uri);
    assert!(diags.is_empty(), "{diags:?}");

    for (line, columns) in [(5, 18..26), (6, 19..22), (7, 38..44)] {
        for column in columns {
            for method in ["textDocument/hover", "textDocument/completion", "textDocument/definition"] {
                let answer = format!("{:?}", c.call(method, td_pos(&uri, line, column)));

                for name in ["\" 0", "\" it", " left", " right", "let  "] {
                    assert!(!answer.contains(name), "{method} at {line}:{column} shows `{name}`: {answer}");
                }
            }
        }
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The place of `‸` in a program, and the program without it.
fn marked(source: &str) -> (String, i64, i64) {
    let (before, _) = source.split_once('‸').expect("a mark");
    let line = before.matches('\n').count() as i64;
    let column = before.rsplit('\n').next().unwrap().chars().count() as i64;
    (source.replacen('‸', "", 1), line, column)
}

/// What can be written at the mark, with its type or `val` line, in the order
/// that an editor shows.
fn completions(c: &mut Client, dir: &Path, source: &str) -> Vec<(String, String)> {
    let (text, line, column) = marked(source);
    let uri = path_to_uri(&dir.join(format!("complete{}.nz", c.next_id)));
    c.did_open(&uri, 1, &text);
    let reply = c.call("textDocument/completion", td_pos(&uri, line, column));
    let text = |item: &Json, key: &str| item.get(key).and_then(Json::str).unwrap_or("").to_string();
    let mut items = reply.get("result").unwrap().items().to_vec();
    items.sort_by_key(|i| text(i, "sortText"));
    items.iter().map(|i| (text(i, "label"), text(i, "detail"))).collect()
}

const TRAINS: &str = "\
/// How a train is.
enum Status
  | Waiting
  | Left u32

struct Train
  to: String
  status: Status

trait Named
  val name : &self -> String

impl Named for Train
  let name &self = self.to.clone

let is_early (train: &Train) = train.to.is_empty

let main () =
  let trains: Vector<Train> = []
  let first = Train { to: \"Rijeka\", status: .Waiting }
  print \"#{is_early (&first)} #{trains.len}\"
";

#[test]
fn completes_what_fits_at_the_cursor() {
    let dir = workspace("completion");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let mut at = |line: &str| completions(&mut c, &dir, &format!("{TRAINS}{line}"));
    let names = |items: Vec<(String, String)>| items.into_iter().map(|i| i.0).collect::<Vec<_>>();
    let train = ["to", "status", "name", "clone"];

    // After a value: its fields and methods, also when the line isn't finished.
    for line in ["  first.‸\n", "  if first.t‸\n", "  print \"#{first.‸}\"\n", "  let n = trains[0].‸\n"] {
        assert_eq!(names(at(line)), train, "{line}");
    }

    let of_vector = at("  for t in trains.‸\n    print t.to\n");
    let has = |label: &str, detail: &str| of_vector.contains(&(label.to_string(), detail.to_string()));
    assert!(has("pop", "val pop : &mut self -> Train?"), "{of_vector:?}");
    assert!(has("clear", "let clear &mut self"), "{of_vector:?}");
    assert!(!of_vector.iter().any(|i| i.0 == "iter" || i.0 == "grow"), "{of_vector:?}");

    // Variants, where one is expected.
    for line in [
        "  let o = Train { to: \"a\", status: .‸ }\n",
        "  let o = first.status == .‸\n",
        "  match first.status with\n    | .‸\n",
        "  let s = Status.‸\n",
    ] {
        assert_eq!(names(at(line)), ["Waiting", "Left"], "{line}");
    }

    assert_eq!(names(at("  match first.status with\n    | ‸\n")), [".Waiting", ".Left"]);
    let of_all = names(at("  let s: Status = .‸ { to: 1 }\n"));
    assert!(of_all.iter().any(|n| n == "Left"), "{of_all:?}");

    // A function that is a field comes before one that is a variant.
    for line in ["  let all = trains.map .‸\n", "  let all = trains.pop |> .map .‸\n"] {
        assert_eq!(names(at(line)), ["to", "status", "name", "clone", "Waiting", "Left"], "{line}");
    }

    // The parts of a tuple have members too.
    let of_text = names(at("  let pair = (\"a\", first)\n  let n = pair.0.‸\n"));
    assert!(of_text.contains(&"upper".into()), "{of_text:?}");
    assert_eq!(names(at("  let pair = (\"a\", first)\n  let n = pair.‸\n")), ["0", "1", "clone"]);
    let of_part = names(at("  let pair = (\"a\", (\"b\", first))\n  let n = pair.1.0.‸\n"));
    assert!(of_part.contains(&"upper".into()), "{of_part:?}");
    // What has an order can be compared.
    let of_pair = at("  let pair = (\"a\", 1)\n  let n = pair.‸\n");
    let cmp = ("cmp".to_string(), "val cmp : &self -> (String, whole number) -> i32".to_string());
    assert!(of_pair.contains(&cmp), "{of_pair:?}");
    assert!(names(at("  let n = 1.5\n  let m = n.‸\n")).iter().all(|n| n != "cmp"));
    let of_numbers = names(at("  let n = [1].‸\n"));
    assert!(of_numbers.contains(&"cmp".into()), "{of_numbers:?}");

    // The variants of the language, and only types after a `&` in a type.
    let orders = names(at("  let count = Atomic.new 1\n  let n = count.load .‸\n"));
    assert_eq!(orders, ["Relaxed", "Acquire", "Release", "AcqRel", "SeqCst"]);
    let types = names(at("  let f = fun (x: &‸) -> 1\n"));
    assert!(types.contains(&"Train".into()) && !types.contains(&"Ok".into()), "{types:?}");

    // A map gives no value like this, but it can be changed.
    let of_map = names(at("  let mut all: Map<String, Vector<Train>> = Map.new\n  all[\"a\"].‸\n"));
    assert!(of_map.contains(&"push".into()), "{of_map:?}");
    let deep = "  let mut all: Map<u32, Map<char, Vector<Train>>> = Map.new\n  all[1]['a'].‸\n";
    assert!(names(at(deep)).contains(&"push".into()));
    assert_eq!(names(at("  let pair = (\"a\", first)\n  let n = pair.1.‸\n")), train);

    // A chain has the methods that go through the items, and its steps give a chain again.
    let of_chain = at("  let n = trains.lazy.‸\n");
    let has = |label: &str, detail: &str| of_chain.contains(&(label.to_string(), detail.to_string()));
    assert!(has("filter", "val filter : &self -> (Train -> bool) -> Lazy<Train>"), "{of_chain:?}");
    assert!(has("count", "val count : &self -> usize"), "{of_chain:?}");
    assert!(of_chain.iter().any(|i| i.0 == "sorted"), "{of_chain:?}");
    assert!(!of_chain.iter().any(|i| ["len", "push", "clear"].contains(&i.0.as_str())), "{of_chain:?}");
    assert!(of_vector.contains(&("lazy".into(), "val lazy : &self -> Lazy<Train>".into())), "{of_vector:?}");

    assert!(names(at("  let e: Io.‸\n")).contains(&"Error".into()));
    assert_eq!(names(at("  match trains.pop with\n    | ‸\n")), ["Some", "None"]);

    // The fields that a struct still needs come first.
    assert_eq!(names(at("  let o = Train { to: \"a\", ‸ }\n"))[0], "status");

    // A module that the program doesn't use yet.
    let of_math = at("  let n = Math.‸\n");
    assert!(of_math.contains(&("gcd".into(), "val gcd : u64 -> u64 -> u64".into())), "{of_math:?}");

    let anything = names(at("  ‸\n"));
    assert_eq!(anything[..2], ["first", "trains"]);

    for name in ["is_early", "Train", "print", "Some", "Json", "Vector", "match"] {
        assert!(anything.iter().any(|n| n == name), "no `{name}` in {anything:?}");
    }

    assert_eq!(names(at("  let mut own = first\n  is_early (&mut ‸)\n"))[0], "first");

    let types = names(at("  let x: ‸\n"));
    assert!(types.contains(&"Train".into()) && !types.contains(&"print".into()), "{types:?}");

    // Not in comments, texts, numbers and new names.
    for line in ["  // first.‸\n", "  print \"first.‸\"\n", "  let n: f64 = 1.‸\n", "  let fi‸\n"] {
        assert!(at(line).is_empty(), "{line}");
    }

    // All that has an `iter` or a `next` has them too.
    let of_type = "  let line = List.from [1u8]\n  let n = line.‸\n";
    let of_type = completions(&mut c, &dir, &format!("use Nozomi.List\n\nlet main () =\n{of_type}"));
    assert!(of_type.contains(&("map".into(), "val map : &self -> (T -> U) -> Vector<U>".into())), "{of_type:?}");
    assert!(of_type.iter().any(|i| i.0 == "push_back"), "{of_type:?}");
    let of_type =
        completions(&mut c, &dir, "let all<I: Iterator> (of: I) =\n  let n = of.‸\n\nlet main () = print 1\n");
    assert!(of_type.iter().any(|i| i.0 == "fold"), "{of_type:?}");
    let of_type = completions(&mut c, &dir, "let all<I: Ord> (of: &I) =\n  let n = of.‸\n\nlet main () = print 1\n");
    assert!(!of_type.iter().any(|i| i.0 == "fold"), "{of_type:?}");

    let of_any = names(completions(&mut c, &dir, "let main () =\n  let n = .‸\n"));
    assert_eq!(of_any, ["Some", "None", "Ok", "Err"]);
    let sorted = "use Nozomi.SortedMap\n\nlet main () =\n  let mut all: SortedMap<u32, SortedMap<char, String>> = SortedMap.new\n  all[1]['a'].‸\n";
    assert!(names(completions(&mut c, &dir, sorted)).contains(&"push_str".into()));
    assert_eq!(names(completions(&mut c, &dir, "use Nozomi.‸\n"))[..2], ["Block", "C"]);
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn completes_the_fields_that_are_left() {
    let dir = workspace("completion-fields");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let source = "\
enum Shape
  | Line u32
  | Box { side: u32, text: String }

struct Point
  x: u32
  y: u32
  z: u32

let main () =
  let x: u32 = 1
  let p = Point { x, y: 2, z: 3 }
  let shape = Shape.Box { side: 4, text: \"a\" }
";
    let mut at = |line: &str| {
        let found = completions(&mut c, &dir, &format!("{source}  {line}\n"));
        found.into_iter().map(|i| i.0).collect::<Vec<_>>()
    };

    for (line, left) in [
        ("let q = Point { ‸ }", &["x", "y", "z"][..]),
        ("let q = Point { x‸ }", &["x", "y", "z"]),
        ("let q = Point { x‸, z: 1 }", &["x", "y"]),
        ("let q = Point { x, y‸: 1 }", &["y", "z"]),
        ("let q = { p with z: 1, x‸ }", &["x", "y"]),
        ("let Point { x‸, .. } = p", &["x", "y", "z"]),
        ("let Point { x: a, y‸: b, .. } = p", &["y", "z"]),
        ("let s = Shape.Box { side: 1, t‸ }", &["text"]),
        ("let s: Shape = .Box { s‸: 1 }", &["side", "text"]),
        ("if let .Box { text, s‸ } = shape then print text", &["side"]),
    ] {
        assert_eq!(at(line), left, "{line}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn completes_what_a_use_can_take() {
    let dir = workspace("completion-use");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    std::fs::write(dir.join("shapes.nz"), "struct Square\n  side: u32\n\nlet area (s: &Square) = s.side\n").unwrap();

    for (line, expected) in [
        ("use Crate.‸", &["Shapes"][..]),
        ("use Crate.Shapes.‸", &["Square", "area"]),
        ("use Crate.Shapes.{area, S‸", &["Square", "area"]),
        ("use Nozomi.Json.‸", &["Problem", "Value", "parse"]),
    ] {
        let found = completions(&mut c, &dir, &format!("mod Shapes\n{line}\n\nlet main () = print 1\n"));
        let mut found: Vec<String> = found.into_iter().map(|i| i.0).collect();
        found.sort();
        assert_eq!(found, expected, "{line}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn completes_traits_where_only_a_trait_fits() {
    let dir = workspace("completion-traits");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let source = "\
trait Named
  val name : &self -> String

enum Shape
  | Line u32
  | Parts Vector<Shape>

struct Point
  x: u32

";
    let mut at = |line: &str| {
        let found = completions(&mut c, &dir, &format!("{source}{line}\n"));
        found.into_iter().map(|i| i.0).collect::<Vec<_>>()
    };

    // Traits of the program first, then those of the language. No modules, types or functions.
    for (line, traits, none) in [
        ("impl ‸", &["Named", "Point", "Shape", "Drop", "Iterator"][..], &["print", "Vector", "Json", "Hash"][..]),
        ("impl Dr‸ for Point", &["Named", "Drop"], &["Point", "print", "Json", "Copy"]),
        ("impl Named for ‸", &["Point", "Shape", "Vector"], &["Named", "print"]),
        ("let show<T: ‸", &["Named", "Ord", "Copy"], &["Point", "Vector", "Json", "print"]),
        ("let show<T: Named + ‸> (t: &T) = t.name", &["Ord"], &["Named", "Point", "Vector"]),
        ("struct Pair<T: ‸>", &["Named", "Ord"], &["Point", "Vector"]),
        ("trait Shown: ‸", &["Named", "Debug"], &["Shown", "Point", "Vector"]),
        ("let show (named: &dyn ‸) = named.name", &["Named", "Display"], &["Point", "Vector", "Ord"]),
        ("let show (named: ‸) = named.name", &["Point", "Vector"], &["Named", "Ord", "Gen", "print"]),
    ] {
        let found = at(line);
        assert!(traits.iter().all(|name| found.iter().any(|f| f == name)), "{line}: {found:?}");
        assert!(!none.iter().any(|name| found.iter().any(|f| f == name)), "{line}: {found:?}");
    }

    assert_eq!(at("impl Named ‸"), ["for"]);

    // The type parameters of the line and of the one that it belongs to.
    for (line, name) in [
        ("impl<A: Ord, B> Named for Pair<A, ‸", "B"),
        ("struct Pair<A>\n  left: ‸", "A"),
        ("impl<A: Ord> Named for Pair<A>\n  let left &self : ‸", "A"),
        ("impl Point\n  let new () = ‸", "Self"),
    ] {
        let found = at(line);
        assert!(found.iter().any(|f| f == name), "{line}: {found:?}");
    }

    // New names, types in a declaration, and the beginning of a pattern.
    for (line, some, none) in [
        ("enum Size\n  | ‸", &[][..], &["print", "Point", "Size"][..]),
        ("struct Size\n  ‸", &[], &["print", "Point"]),
        ("enum Size\n  | Small ‸", &["Point", "Vector"], &["print", "when"]),
        ("struct Size\n  all: Map<u8, ‸>", &["Point", "Vector"], &["print", "Named"]),
        ("trait Box\n  type Item\n  val item : &self -> Self.‸", &["Item"], &["print"]),
        ("let of (point: Point) =\n  let P‸oint { x } = point\n  x", &["Point"], &["print", "Vector"]),
        ("let of (n: u32) =\n  let (a, b): (u8, ‸u8) = (1, 2)\n  a", &["u8", "Point"], &["print", "Some"]),
        ("trait Box\n  type Item\n\nlet of<B: Box<I‸tem = u32>> (b: B) = 1", &["Item"], &["print"]),
        (
            "impl Named for Point\n  let name &self = \"\"\n\nlet of (p: Point) = Point.‸ p",
            &["name", "clone"],
            &["cmp"],
        ),
        ("trait Kind\n  default val name : &‸self -> String", &["self", "mut"], &["print"]),
        ("trait Kind\n  val name : () -> String\n\nlet of<K: Kind> (k: K) = K.‸", &["name"], &["print"]),
        ("trait Kind\n  val name : () -> String\n\nlet of<K: Kind> (k: K) =\n  K‸.name", &["K"], &[]),
        ("let of_let (all: &Vector<P‸oint>) (n: u32) = n", &["Point"], &["print"]),
        ("let of (at: *const P‸oint) = 1", &["Point"], &["print"]),
        ("let of<I: Iterator<I‸tem = u32>> (it: I) = 1", &["Item"], &["print"]),
        ("let of<I: Iterator> (it: I) =\n  let first: I.‸Item? = it.next", &["Item"], &["print"]),
        ("let of (point: Point) =\n  let S‸hape.Line n = Shape.Line 1\n  n", &["Shape", "Some"], &["print"]),
        ("let of<T> (x: T) = x.‸", &["clone"], &["cmp"]),
        ("let of (n: u32) = (0..n).‸", &["reversed", "len"], &["reverse", "push"]),
        ("type Way = Shape\n\nlet of (way: Way) = match way with\n  | W‸ay.Line _ -> 1", &["Way"], &["Point"]),
        ("let of (x: u32?) = match x with\n  | O‸ption.None -> 1", &["Option"], &["Point"]),
        (
            "let of (all: &mut Vector<Point>) = match all.len with\n  | 0 -> ()\n  | n -> all.push (P‸oint { x: n })",
            &["Point", "print"],
            &[],
        ),
        ("let of (x: u32?) = match x with\n  | S‸ome x -> x\n  | None -> 0", &["Some", "None"], &["print", "Point"]),
    ] {
        let found = at(line);
        assert!(some.iter().all(|name| found.iter().any(|f| f == name)), "{line}: {found:?}");
        assert!(!none.iter().any(|name| found.iter().any(|f| f == name)), "{line}: {found:?}");
    }

    // A variant in a list.
    for line in
        ["let all: Vector<Shape> = [.‸]", "let all = Shape.Parts [.L‸ine 1]", "let all = Shape.Parts [.Line 1, .‸]"]
    {
        assert_eq!(at(line), ["Line", "Parts"], "{line}");
    }

    // An interface has the types of its module.
    std::fs::write(dir.join("main.nz"), "mod Shapes\n\nlet main () = print 1\n").unwrap();
    std::fs::write(dir.join("shapes.nz"), "struct Square\n  side: u32\n\nlet area (s: &Square) = s.side\n").unwrap();
    let (text, line, column) = marked("struct Square\n\nval area : &Sq‸uare -> u32\n");
    let uri = path_to_uri(&dir.join("shapes.nzi"));
    c.did_open(&uri, 1, &text);
    let reply = c.call("textDocument/completion", td_pos(&uri, line, column)).to_json_string();
    assert!(reply.contains(r#""label":"Square""#), "{reply}");

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// `then` is a name there. Only a crate has such ones.
#[test]
fn completes_after_a_word_of_the_language() {
    let dir = workspace("completion-word");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);

    for line in ["Ordering.Less.then .Less |> .‸", "Ordering.Less |> .then .Less |> .th‸"] {
        let source = format!("use Rust.std.cmp.Ordering\n\nlet main () =\n  let o = {line}\n  print 1\n");
        let found = completions(&mut c, &dir, &source);
        assert!(found.iter().any(|item| item.0 == "then"), "{line}: {found:?}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn the_rest_of_a_vector_is_a_name_like_others() {
    let dir = workspace("rest");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let source = |use_: &str| {
        format!("let count (words: &Vector<String>) =\n  match words with\n    | [_, ..rest] -> {use_}\n    | _ -> 0\n\nlet main () = print (count [])\n")
    };

    let (text, ..) = marked(&source("rest.len‸"));
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, &text);

    for column in [12, 12 + "rest] -> ".len() as i64] {
        let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, 2, column)));
        assert!(hover.contains("rest: &Vector<String>"), "{column}: {hover}");
        let place = format!("{:?}", c.call("textDocument/definition", td_pos(&uri, 2, column)));
        let start = format!("{:?}", lsp_pos(2, 12));
        assert!(place.contains(&start), "{column}: {place}");
    }

    let path = dir.join("main.nz");
    let renamed = rename(&mut c, &[(&path, &source("re‸st.len"))], "more").unwrap();
    assert!(renamed[0].contains("[_, ..more] -> more.len"), "{}", renamed[0]);

    let names = |items: Vec<(String, String)>| items.into_iter().map(|i| i.0).collect::<Vec<_>>();
    assert_eq!(names(completions(&mut c, &dir, &source("‸")))[0], "rest");
    let methods = names(completions(&mut c, &dir, &source("rest.‸")));
    assert!(methods.contains(&"len".into()), "{methods:?}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// `#[serde(default = "usual_port")]` uses the function of the program as any other place does.
#[test]
fn a_name_in_an_attribute_is_a_use() {
    let dir = workspace("a_name_in_an_attribute_is_a_use");
    std::fs::write(dir.join("package.toml"), "[rust]\nserde = { version = \"1\", features = [\"derive\"] }\n").unwrap();
    let source = r##"struct Settings deriving Rust.serde.Deserialize
  #[serde(default = "usual_port")]
  port: u16
  #[serde(default = "Names::usual_name")]
  name: String

struct Names

impl Names
  let usual_name () = "tea"

let usual_port () : u16 = 8080

let main () = ()
"##;
    let path = dir.join("main.nz");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize_in(&dir);
    let uri = path_to_uri(&path);
    c.did_open(&uri, 1, source);
    // Without that use, nothing would use them.
    assert_eq!(c.next_diagnostics_for(&uri), [], "{source}");

    for name in ["usual_port", "usual_name"] {
        let new = name.replace("usual", "common");

        for (at, _) in source.match_indices(name) {
            let marked = format!("{}‸{}", &source[..at + 2], &source[at + 2..]);
            let renamed = rename(&mut c, &[(&path, &marked)], &new).unwrap();
            assert_eq!(renamed, [source.replace(name, &new)], "{at}");
        }
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Rename what is at the mark. The answer has the files as they are then.
fn rename(c: &mut Client, files: &[(&Path, &str)], new: &str) -> Result<Vec<String>, String> {
    let (at, source) = files.iter().find(|f| f.1.contains('‸')).unwrap();
    let (_, line, column) = marked(source);

    for (path, text) in files {
        c.did_open(&path_to_uri(path), 1, &text.replacen('‸', "", 1));
    }

    let Json::Object(mut params) = td_pos(&path_to_uri(at), line, column) else { unreachable!() };
    params.push(("newName".into(), Json::Str(new.into())));
    let reply = c.call("textDocument/rename", Json::Object(params));

    if let Some(e) = reply.get("error") {
        return Err(e.get("message").and_then(Json::str).unwrap().to_string());
    }

    let changes = reply.get("result").unwrap().get("changes").unwrap();

    let after = files.iter().map(|(path, text)| {
        let edits = changes.get(&path_to_uri(path)).map(|e| e.items().to_vec()).unwrap_or_default();
        apply_utf16_edits(&text.replacen('‸', "", 1), &edits)
    });
    Ok(after.collect())
}

#[test]
fn finds_the_named_parts_of_a_variant() {
    let dir = workspace("fields-of-a-variant");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let path = dir.join("main.nz");
    let uri = path_to_uri(&path);
    let source = "\
enum Shape
  | Line u32
  | Box { text: String, side: u32 }

let area (shape: &Shape) = match shape with
  | .Line n -> n * 1
  | .Box { side, .. } -> side * side

let main () =
  let side: u32 = 4
  let boxed = Shape.Box { text: \"side\", side }
  let other: Shape = .Box { side: 5, text: \"\" }
  if let .Box { side: n, text } = &boxed then print \"#{n} #{text}\"
  print \"#{area (&boxed)} #{area (&other)} #{area (&Shape.Line side)}\"
";
    let expected = source
        .replace("String, side: u32", "String, width: u32")
        .replace("{ side, .. }", "{ width: side, .. }")
        .replace("\"side\", side }", "\"side\", width: side }")
        .replace("{ side: 5", "{ width: 5")
        .replace("{ side: n", "{ width: n");

    for (from, to) in [("String, side", "String, si‸de"), ("{ side: 5", "{ si‸de: 5"), ("{ side: n", "{ ‸side: n")]
    {
        let marked_source = source.replace(from, to);
        let after = rename(&mut c, &[(&path, &marked_source)], "width").unwrap().remove(0);
        assert_eq!(after, expected, "{to}");

        let (_, line, column) = marked(&marked_source);
        let hover = c.call("textDocument/hover", td_pos(&uri, line, column)).to_json_string();
        assert!(hover.contains("side: u32"), "{to}: {hover}");

        let found = c.call("textDocument/definition", td_pos(&uri, line, column));
        let start = found.get("result").unwrap().get("range").unwrap().get("start").unwrap().to_json_string();
        assert_eq!(start, r#"{"line":2,"character":24}"#, "{to}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn finds_the_types_that_a_trait_or_a_function_leaves_open() {
    let dir = workspace("open-types");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let path = dir.join("main.nz");
    let uri = path_to_uri(&path);
    let source = "\
trait Container
  type Item
  val first : &self -> Self.Item

struct Pair<T>
  left: T
  right: T

impl<T: Copy> Container for Pair<T>
  type Item = T
  let first &self : Self.Item = self.left

let larger<T: Ord + Copy> (a: T) (b: T) : T = if a > b then a else b
let start<C: Container<Item = u32>> (c: &C) : C.Item = larger c.first 3

struct Down
  left: u32

impl Iterator for Down
  type Item = u32
  let next &mut self : Self.Item? = None

let main () =
  let pair: Pair<u32> = Pair { left: 1, right: 2 }
  let mut down = Down { left: 1 }
  print \"#{start &pair} #{pair.right} #{down.next:?}\"
";
    let function = "let larger<T: Ord + Copy> (a: T) (b: T) : T =";
    let of_struct = "struct Pair<T>\n  left: T\n  right: T\n";
    let of_impl = "impl<T: Copy> Container for Pair<T>\n  type Item = T\n";

    for (place, part, hover) in [
        ("let larger<‸T: Ord + Copy> (a: T) (b: T) : T =", function, "T: Ord + Copy"),
        ("let larger<T: Ord + Copy> (a: T) (b: T) : ‸T =", function, "T: Ord + Copy"),
        ("struct Pair<T>\n  left: ‸T\n  right: T\n", of_struct, "```nozomi\\nT\\n```"),
        ("impl<T: Copy> Container for Pair<‸T>\n  type Item = T\n", of_impl, "T: Copy"),
    ] {
        let (_, line, column) = marked(&source.replace(part, place));
        let after = rename(&mut c, &[(&path, &source.replace(part, place))], "Value").unwrap().remove(0);
        let renamed = part.replace("T>", "Value>").replace("<T:", "<Value:").replace(" T", " Value");
        assert_eq!(after, source.replace(part, &renamed), "{place}");

        let shown = c.call("textDocument/hover", td_pos(&uri, line, column)).to_json_string();
        assert!(shown.contains(hover), "{place}: {shown}");
    }

    // From the trait, from an `impl` and through a type parameter.
    let of_down = source.find("struct Down").unwrap();
    let renamed = source[..of_down].replace("Item", "Value") + &source[of_down..];

    for (part, marked) in [
        ("  type Item\n", "  type ‸Item\n"),
        ("type Item = T", "type ‸Item = T"),
        ("Self.Item = self", "Self.‸Item = self"),
        ("C.Item", "C.‸Item"),
        ("<Item = u32>", "<‸Item = u32>"),
    ] {
        let after = rename(&mut c, &[(&path, &source.replacen(part, marked, 1))], "Value").unwrap().remove(0);
        assert_eq!(after, renamed, "{marked}");
    }

    let e = rename(&mut c, &[(&path, &source.replace("Self.Item?", "Self.‸Item?"))], "Value").unwrap_err();
    assert_eq!(e, "`Item` is a type of the trait `Iterator`, so it keeps that name");

    // In an interface too.
    let paths = [dir.join("shop.nz"), dir.join("store.nz"), dir.join("store.nzi")];
    let main =
        "mod Store\n\nlet key<S: Store.Store> (s: &S) : S.K‸ey = s.key\n\nlet main () = print (key &(Store.one))\n";
    let store = "struct One\n  n: u32\n\nimpl Store for One\n  type Key = u32\n  let key &self = self.n\n\nlet one () = One { n: 1 }\n";
    let interface = "trait Store\n  type Key\n  val key : &self -> Self.Key\n\nstruct One\n\nimpl Store for One\n  type Key = u32\n  val key : &self -> u32\n\nval one : () -> One\n";
    let files = [main, store, interface];
    let files: Vec<(&Path, &str)> = paths.iter().map(PathBuf::as_path).zip(files).collect();
    let renamed = rename(&mut c, &files, "Name").unwrap();
    assert_eq!(
        renamed,
        files.iter().map(|(_, text)| text.replace("K‸ey", "Name").replace("Key", "Name")).collect::<Vec<_>>()
    );
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn renames_a_name_everywhere_or_says_why_not() {
    let dir = workspace("rename");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let path = dir.join("main.nz");
    let mut one = |source: &str, new: &str| rename(&mut c, &[(&path, source)], new).map(|mut r| r.remove(0));

    let source = "\
struct Order
  total: u32
  // total stays here
  name: String

let sum (orders: &Vector<Order>) =
  let mut total: u32 = 0
  for o in orders
    total += o.total
  total

let main () =
  let total: u32 = 5
  let order = Order { total, name: \"total\" }
  let Order { total: t, name } = order
  print \"#{t} #{name} #{total} #{sum []}\"
";

    // The field, with `total` written out where it was short for both.
    let marked = source.replacen("  total: u32", "  to‸tal: u32", 1);
    let expected = source
        .replacen("  total: u32", "  cents: u32", 1)
        .replace("o.total", "o.cents")
        .replace("{ total, name", "{ cents: total, name")
        .replace("{ total: t", "{ cents: t");
    assert_eq!(one(&marked, "cents").unwrap(), expected);

    // The variable of the same name.
    let marked = source.replace("let total: u32", "let ‸total: u32");
    let expected = source
        .replace("let total: u32", "let cents: u32")
        .replace("{ total, name", "{ total: cents, name")
        .replace("#{total}", "#{cents}");
    assert_eq!(one(&marked, "cents").unwrap(), expected);

    let marked = source.replace("struct Order", "struct Order‸");
    let expected = source.replace("Order", "Sale");
    assert_eq!(one(&marked, "Sale").unwrap(), expected);

    // A variable that changes: from where it starts, and from a use.
    let expected = source
        .replace("let mut total", "let mut sum_of")
        .replace("    total += o", "    sum_of += o")
        .replace("\n  total\n", "\n  sum_of\n");

    for (from, to) in [("let mut total", "let mut to‸tal"), ("    total += o", "    tot‸al += o")] {
        assert_eq!(one(&source.replace(from, to), "sum_of").unwrap(), expected);
    }

    // An error about ownership hides none that the new name makes.
    let moved = source.replace("  print ", "  let all = [order]\n  let again = [order]\n  print ");
    let marked = moved.replacen("  total: u32", "  to‸tal: u32", 1);
    let e = one(&marked, "name").unwrap_err();
    assert!(e.contains("`name` is declared twice"), "{e}");
    assert!(one(&marked, "cents").is_ok());

    // It would mean something else then.
    let marked = source.replace("#{t} ", "#{‸t} ");
    let e = one(&marked, "name").unwrap_err();
    assert!(e.starts_with("`t` can't be called `name`: "), "{e}");

    // In the code of a text, with `}` in a text and in a character of its own.
    let texts = "\
let main () =
  let word = \"a\"
  print \"#{\"}\".len + word.len} #{\"{\".len} {word} #{'}' == '{' || word == \"#{word}\"} #{r\"#{word}\"}\"
";
    let expected = texts.replace("let word", "let part").replace("word.len", "part.len").replace("word ==", "part ==");
    let expected = expected.replace("== \"#{word}", "== \"#{part}");
    assert_eq!(one(&texts.replace("let word", "let wo‸rd"), "part").unwrap(), expected);

    // In a pattern, a `mut` is the variable's, and `x: (x)` has two names already.
    let parts = "\
struct Point
  x: u32
  y: u32

let main () =
  let Point { x: (x), y } = Point { x: 1, y: 2 }
  match Point { x, y } with
    | Point { mut x, y } ->
      x += y
      print x
";
    let marked = parts.replacen("  x: u32", "  ‸x: u32", 1);
    let expected = parts
        .replacen("  x: u32", "  left: u32", 1)
        .replace("{ x: ", "{ left: ")
        .replace("{ x, y }", "{ left: x, y }")
        .replace("{ mut x, y }", "{ left: mut x, y }");
    assert_eq!(one(&marked, "left").unwrap(), expected);

    let marked = parts.replace("mut x", "mut ‸x");
    let expected = parts.replace("{ mut x, y }", "{ x: mut left, y }").replace("x += y", "left += y");
    assert_eq!(one(&marked, "left").unwrap(), expected.replace("print x", "print left"));

    let marked = parts.replace("(x)", "(‸x)");
    let expected = parts.replace("(x)", "(left)").replace("Point { x, y }", "Point { x: left, y }");
    assert_eq!(one(&marked, "left").unwrap(), expected);

    // A label, and a variable that is passed with it.
    let labels = "\
use Rust.std.rc.Rc

extern \"c\" as LibC
  val abs : i32 -> i32

struct Guard
  name: String

impl Drop for Guard
  let drop &mut self = print self.name

let step (n: u32) ~(by: u32) = n + by

let main () =
  let by = 2
  let _guard = Rc.new (Guard { name: \"a\" })
  print \"#{step 1 ~by} #{step 2 ~by:3} #{unsafe (LibC.abs 4)}\"
";
    let marked = labels.replace("~by:3", "~b‸y:3");
    let expected = labels.replace("(by:", "(more:").replace("n + by", "n + more");
    let expected = expected.replace("~by:3", "~more:3").replace("~by}", "~more:by}");
    assert_eq!(one(&marked, "more").unwrap(), expected);

    let marked = labels.replace("let by", "let b‸y");
    let expected = labels.replace("let by", "let more").replace("~by}", "~by:more}");
    assert_eq!(one(&marked, "more").unwrap(), expected);

    // A variable in each part of a pattern, and a variant with the name of a struct.
    let parts = "\
struct Named
  name: String

enum Part
  | Line String
  | Named { name: String }

let name_of (.Line name | .Named { name }) : String = name

let main () = print (name_of (Part.Named { name: \"a\" }))
";
    let pattern = "(.Line name | .Named { name }) : String = name";
    let expected = parts.replace(pattern, "(.Line text | .Named { name: text }) : String = text");

    for marked in ["(.Line na‸me |", "{ na‸me }) :"] {
        let marked = parts.replace(&marked.replace('‸', ""), marked);
        assert_eq!(one(&marked, "text").unwrap(), expected);
    }

    let expected = parts.replace("| Named", "| Titled").replace("| .Named", "| .Titled").replace(".Named", ".Titled");
    assert_eq!(one(&parts.replace("| .Named", "| .Nam‸ed"), "Titled").unwrap(), expected);

    // `distinct` is a word of the language only after `type Id =`.
    let distinct = "type Id = distinct u32\n\nlet distinct (n: u32) = n * 2\n\nlet main () = print (distinct 1)\n";
    let expected = distinct.replace("let distinct", "let twice").replace("(distinct", "(twice");
    assert_eq!(one(&distinct.replace("(distinct", "(dis‸tinct"), "twice").unwrap(), expected);

    // A type's own method, beside the one of a trait.
    let doors = "\
struct Door
  n: u32

impl Drop for Door
  let drop &mut self = print \"gone\"

impl Door
  let drop &mut self = print \"closed\"

let main () =
  let mut door = Door { n: 2 }
  door.drop
  Door.drop &mut door
";
    let expected = doors.replace("drop &mut self = print \"closed\"", "close &mut self = print \"closed\"");
    let expected = expected.replace("oor.drop", "oor.close");
    for (from, to) in [("door.drop", "door.dr‸op"), ("Door.drop", "Door.dr‸op")] {
        assert_eq!(one(&doors.replace(from, to), "close").unwrap(), expected);
    }

    for (from, to, new, why) in [
        ("Rc.new", "R‸c.new", "Shared", "`Rc` belongs to a Rust crate"),
        ("Rc.new", "Rc.ne‸w", "of", "`new` belongs to a Rust crate"),
        ("let drop", "let dr‸op", "close", "`drop` is a method of the trait `Drop`"),
        ("LibC.abs", "LibC.ab‸s", "size", "`abs` is what the C library calls it"),
    ] {
        let e = one(&labels.replacen(from, to, 1), new).unwrap_err();
        assert!(e.contains(why), "{e}");
    }

    for (from, to, new, why) in [
        ("print", "pri‸nt", "show", "only a name that the program defines can be renamed"),
        ("main", "ma‸in", "start", "a program starts at `main`"),
        ("let sum", "let su‸m", "2x", "`2x` can't be a name"),
        ("let sum", "let su‸m", "match", "`match` can't be a name"),
        ("let sum", "let su‸m", "Sum", "`sum` starts with a small letter"),
    ] {
        let e = one(&source.replacen(from, to, 1), new).unwrap_err();
        assert!(e.contains(why), "{e}");
    }

    let exit = "let main ~(way: u8 = 0) =\n  if way > 9 then Process.exit w‸ay\n  Process.exit (way + 1)\n";
    assert_eq!(one(exit, "code").unwrap(), exit.replace('‸', "").replace("way", "code"));

    let e = one("let main () = print now‸here\n", "here").unwrap_err();
    assert_eq!(e, "the editor doesn't know where `nowhere` is defined, so change it by hand");

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn renames_across_files_interfaces_and_traits() {
    let dir = workspace("rename-files");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let paths = [dir.join("main.nz"), dir.join("shapes.nz"), dir.join("shapes.nzi")];
    let main = "\
mod Shapes
use Crate.Shapes.Square

let main () =
  let square = Square.of 3
  print \"#{square.area} #{square.twice} #{Shapes.total [square.area]}\"
";
    let shapes = "\
struct Square
  side: u32

trait Shape
  val area : &self -> u32
  default val twice : &self -> u32
  let twice &self = self.area * 2

impl Square
  let of side = Self { side }

impl Shape for Square
  let area &self = self.side * self.side

let total (areas: &Vector<u32>) = areas.sum
";
    let interface = "\
struct Square

trait Shape
  val area : &self -> u32
  default val twice : &self -> u32

impl Square
  val of : u32 -> Self

impl Shape for Square

val total : &Vector<u32> -> u32
";
    let shapes = shapes.replace("  val area : &self -> u32\n  default val twice : &self -> u32\n", "");

    for path in &paths {
        std::fs::write(path, "").unwrap();
    }

    for (from, to, new) in [
        ("Shapes.total", "Shapes.to‸tal", "whole"),
        ("square.area}", "square.ar‸ea}", "size"),
        ("twice", "twi‸ce", "double"),
    ] {
        let old = from.trim_end_matches('}').rsplit('.').next().unwrap();
        let files = [main.replacen(from, to, 1), shapes.clone(), interface.to_string()];
        let files: Vec<(&Path, &str)> =
            paths.iter().map(|p| p.as_path()).zip(files.iter().map(|f| f.as_str())).collect();
        let after = rename(&mut c, &files, new).unwrap();
        // `areas` is another word.
        let changed = |text: &str| text.replace("areas", "§").replace(old, new).replace('§', "areas");
        assert_eq!(after, [changed(main), changed(&shapes), changed(interface)], "{old}");
    }

    // Where `total` is used, with its definition and without.
    let count = |c: &mut Client, with: bool| {
        let Json::Object(mut params) = td_pos(&path_to_uri(&paths[0]), 5, 50) else { unreachable!() };
        params.push(("context".into(), Json::Object(vec![("includeDeclaration".into(), Json::Bool(with))])));
        c.call("textDocument/references", Json::Object(params)).get("result").unwrap().items().len()
    };
    assert_eq!((count(&mut c, true), count(&mut c, false)), (3, 2));

    let marks = c.call("textDocument/documentHighlight", td_pos(&path_to_uri(&paths[0]), 4, 8));
    assert_eq!(marks.get("result").unwrap().items().len(), 4);

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// `mod Money` or `use Crate.Money` brings the type `Money.Money`, and with another name it is `Money.Coin`.
#[test]
fn renames_a_type_with_the_name_of_its_module() {
    let dir = workspace("rename-module");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let (money, main) = (dir.join("money.nz"), dir.join("main.nz"));
    let of_money = "\
struct Money deriving Debug
  cents: i64

impl Money
  let zero () = Money { cents: 0 }

let sum (all: &Vector<Money>) : i64 = all.map .cents |> .sum
";
    let of_main = "\
mod Money
use Crate.Money

let one (m: &Money) : i64 = m.cents

let main () =
  let all: Vector<Money> = [Money.zero, Money.Money { cents: 4 }]
  let Money { cents } = Money { cents: 9 }
  print \"#{one &all[0]} #{Money.sum &all} #{cents}\"
";
    let expected = "\
mod Money
use Crate.Money

let one (m: &Money.Coin) : i64 = m.cents

let main () =
  let all: Vector<Money.Coin> = [Money.Coin.zero, Money.Coin { cents: 4 }]
  let Money.Coin { cents } = Money.Coin { cents: 9 }
  print \"#{one &all[0]} #{Money.sum &all} #{cents}\"
";
    let marked = of_money.replacen("struct Money", "struct ‸Money", 1);
    std::fs::write(&money, of_money).unwrap();

    for without in ["", "use Crate.Money\n"] {
        let of_main = of_main.replace(without, "");
        std::fs::write(&main, &of_main).unwrap();
        let after = rename(&mut c, &[(&main, &of_main), (&money, &marked)], "Coin").unwrap();
        assert_eq!(after[0], expected.replace(without, ""));
        assert_eq!(after[1], of_money.replace("Money", "Coin"));
    }

    // This one has the `mod` too, but it takes the type itself out of the module.
    let of_main = "\
mod Money

use Crate.Money.{Money, sum}

let main () =
  let all = [Money { cents: 4 }]
  print (sum &all)
";
    std::fs::write(&main, of_main).unwrap();
    let after = rename(&mut c, &[(&main, of_main), (&money, &marked)], "Coin").unwrap();
    assert_eq!(after[0], of_main.replace("{Money, sum}", "{Coin, sum}").replace("[Money", "[Coin"));
    assert_eq!(after[1], of_money.replace("Money", "Coin"));

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn renames_a_function_of_a_trait_that_a_type_parameter_has() {
    let dir = workspace("rename-type-functions");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let main = dir.join("main.nz");
    let source = "\
trait Animal
  val ‸name : () -> String
  default val twice : () -> String
  let twice () = \"#{Self.name} #{Self.name}\"

trait Pet: Animal
  val owner : &self -> String

struct Cat

impl Animal for Cat
  let name () = \"cat\"

struct Bag<T>
  items: Vector<T>

impl<T: Animal> Animal for Bag<T>
  let name () = \"bag of #{T.name}\"

let kind<T: Animal> (_: &T) = T.name
let pet<T: Pet> (it: &T) = \"#{T.name} of #{it.owner}\"
let both<T: Animal> (_: &T) = T.twice

let main () = print \"#{Cat.name} #{kind &(Bag { items: [Cat {}] })} #{both &(Cat {})}\"
";
    let plain = source.replace('‸', "");
    std::fs::write(&main, &plain).unwrap();
    let after = rename(&mut c, &[(&main, source)], "title").unwrap();
    assert_eq!(after[0], plain.replace("name", "title"));

    let source = plain.replace("T.twice", "T.‸twice");
    let after = rename(&mut c, &[(&main, &source)], "doubled").unwrap();
    assert_eq!(after[0], plain.replace("twice", "doubled"));
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// A package that others use, open in an editor: they are in the folder that is open, but not in
/// the program of the file.
#[test]
fn refuses_to_rename_what_another_package_uses() {
    let dir = workspace("rename-packages");
    let write = |file: &str, text: &str| {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    };
    write("prices/package.toml", "[package]\nname = \"prices\"\n");
    write("app/package.toml", "[package]\nname = \"app\"\n\n[dependencies]\nprices = { path = \"../prices\" }\n");
    write("other/package.toml", "[package]\nname = \"other\"\n");
    write("app/src/main.nz", "use Prices.total\n\nlet main () = print (total [1, 2])\n");
    // A name of its own.
    write("other/src/main.nz", "let half x = x / 2\n\nlet main () = print (half 4)\n");
    let lib = "let half (x: i32) = x / 2\n\nlet total (all: &Vector<i32>) = half all.sum\n";
    let path = write("prices/src/lib.nz", lib);

    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize_in(&dir);

    let refused = rename(&mut c, &[(&path, &lib.replace("total", "to‸tal"))], "sum_of").unwrap_err();
    let main = Path::new("app").join("src").join("main.nz");
    assert!(refused.starts_with("another package uses `total` too, in "), "{refused}");
    assert!(refused.contains(&*main.to_string_lossy()), "{refused}");
    assert!(refused.ends_with("A rename changes only this one, so change the name in both by hand"), "{refused}");

    // The same while the file of the other package is open too.
    let app = dir.join(&main);
    let uses = std::fs::read_to_string(&app).unwrap();
    let files = [(app.as_path(), uses.as_str()), (path.as_path(), &*lib.replace("total", "to‸tal"))];
    assert_eq!(rename(&mut c, &files, "sum_of").unwrap_err(), refused);

    // Nobody else uses this one.
    let after = rename(&mut c, &[(&path, &lib.replace("let half", "let ha‸lf"))], "part").unwrap();
    assert_eq!(after, [lib.replace("half", "part")]);
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The package `billing` uses `pricing`, which is in a folder beside it, and both are open.
#[test]
fn two_packages_in_one_window() {
    let dir = workspace("two-packages");
    let write = |file: &str, text: &str| {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    };
    write("pricing/package.toml", "[package]\nname = \"pricing\"\n");
    write(
        "billing/package.toml",
        "[package]\nname = \"billing\"\n\n[dependencies]\npricing = { path = \"../pricing\" }\n",
    );
    let lib = "struct Price\n  cents: u32\n\nimpl Price\n  let discount &self (by: u32) = self.cents - by\n\nlet half (p: &Price) = p.discount (p.cents / 2)\n\nlet wrong () : u32 = \"a\"\n";
    let main = "use Pricing.Price\n\nlet main () =\n  let p = Price { cents: 5 }\n  print (p.discount 1)\n";
    let uris = [("pricing/src/lib.nz", lib), ("billing/src/main.nz", main)].map(|(file, text)| {
        let path = write(file, text);
        (path_to_uri(&path), text)
    });

    for order in [[0, 1], [1, 0]] {
        let mut c = Client::start(&dir.join("std-cache"));
        c.initialize_in(&dir);
        order.iter().for_each(|&i| c.did_open(&uris[i].0, 1, uris[i].1));

        // The file with the method has one address, and with that its error only once.
        let definition = c.call("textDocument/definition", td_pos(&uris[1].0, 4, 12));
        let to = definition.get("result").and_then(|r| r.get("uri")).and_then(Json::str);
        assert_eq!(to, Some(uris[0].0.as_str()));

        let mut asked = |i: usize, line: i64, column: i64| {
            let mut params = td_pos(&uris[i].0, line, column);
            let Json::Object(fields) = &mut params else { unreachable!() };
            fields.push(("context".into(), Json::Object(vec![("includeDeclaration".into(), Json::Bool(true))])));
            let answer = c.call("textDocument/references", params);
            let place = |u: &Json| {
                let line = u.get("range").and_then(|r| r.get("start")).and_then(|s| s.get("line")).and_then(Json::i64);
                (u.get("uri").and_then(Json::str).unwrap().to_string(), line.unwrap())
            };
            let mut places: Vec<_> = answer.get("result").unwrap().items().iter().map(place).collect();
            places.sort();
            places
        };
        let (here, there) = (uris[0].0.clone(), uris[1].0.clone());
        let all = [(there, 4), (here.clone(), 4), (here, 6)];
        assert_eq!(asked(0, 4, 8), all);
        assert_eq!(asked(1, 4, 12), all);

        let said: Vec<String> = c.pending_diags.iter().map(|d| format!("{d:?}")).collect();
        assert!(!said.is_empty() && said.iter().all(|d| !d.contains("../")), "{said:?}");
        assert_eq!(c.shutdown_and_exit(), 0);
    }
}

/// The editor was started in the folder of one package, and the other one is beside it.
#[test]
fn uses_of_a_package_are_the_same_from_either_package() {
    let dir = workspace("one-of-two-packages");
    let write = |file: &str, text: &str| {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    };
    write("shop/package.toml", "[package]\nname = \"shop\"\n");
    write("shop/src/lib.nz", "mod Order\n");
    write("shop/src/lib.nzi", "use Crate.Order.Order\n");
    write("shop/src/order.nzi", "struct Order\n  cents: u32\n\nimpl Order\n  val discount : &self -> u32\n");
    let order_nz = write("shop/src/order.nz", "impl Order\n  let discount &self = self.cents / 10\n");
    write("app/package.toml", "[package]\nname = \"app\"\n\n[dependencies]\nshop = { path = \"../shop\" }\n");
    let main_nz = write(
        "app/src/main.nz",
        "use Shop.Order\n\nlet main () =\n  let order = Order { cents: 100 }\n  print order.discount\n",
    );
    let order_nzi = dir.join("shop/src/order.nzi");

    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize_in(&dir.join("app"));
    let (main_uri, order_uri) = (path_to_uri(&main_nz), path_to_uri(&order_nz));
    c.did_open(&main_uri, 1, &std::fs::read_to_string(&main_nz).unwrap());
    c.did_open(&order_uri, 1, &std::fs::read_to_string(&order_nz).unwrap());

    let found = |c: &mut Client, uri: &str, line: i64, column: i64| {
        let Json::Object(mut params) = td_pos(uri, line, column) else { unreachable!() };
        params.push(("context".into(), Json::Object(vec![("includeDeclaration".into(), Json::Bool(true))])));
        let answer = c.call("textDocument/references", Json::Object(params));
        let mut places: Vec<(String, i64, i64)> = answer
            .get("result")
            .unwrap()
            .items()
            .iter()
            .map(|found| {
                let uri = found.get("uri").unwrap().str().unwrap().to_string();
                let start = found.get("range").unwrap().get("start").unwrap();
                let line = start.get("line").unwrap().i64().unwrap();
                let column = start.get("character").unwrap().i64().unwrap();
                (uri, line, column)
            })
            .collect();
        places.sort();
        places
    };

    // `order.discount` in `app/src/main.nz`.
    let from_app = found(&mut c, &main_uri, 4, 15);
    // The `discount` of the `impl` in `shop/src/order.nz`.
    let from_shop = found(&mut c, &order_uri, 1, 9);
    assert_eq!(from_app, from_shop);
    assert_eq!(
        from_app.iter().map(|(uri, line, column)| (uri.as_str(), *line, *column)).collect::<Vec<_>>(),
        [(main_uri.as_str(), 4, 14), (order_uri.as_str(), 1, 6), (path_to_uri(&order_nzi).as_str(), 4, 6),]
    );
    assert!(from_app.iter().all(|(uri, ..)| !uri.contains("..")), "{from_app:?}");

    let defined = c.call("textDocument/definition", td_pos(&main_uri, 4, 15));
    let uri = defined.get("result").unwrap().get("uri").unwrap().str().unwrap();
    assert_eq!(uri, order_uri);
    assert!(!uri.contains(".."), "{uri}");

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Where the word `name` is in a text, as `line:column`.
fn places(text: &str, name: &str) -> Vec<String> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let mut found = Vec::new();

    for (l, line) in text.lines().enumerate() {
        for (i, _) in line.match_indices(name) {
            let is_whole = !line[..i].ends_with(is_part) && !line[i + name.len()..].starts_with(is_part);

            if is_whole {
                found.push(format!("{l}:{}", line[..i].chars().count()));
            }
        }
    }

    found
}

/// These names mean one thing each: from every place of one, the references are all of its places.
fn check_references(name: &str, source: &str, names: &[&str]) {
    let dir = workspace(name);
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, source);
    let errors = c.next_diagnostics_for(&uri);
    assert!(errors.iter().all(|e| e.get("severity") != Some(&Json::Int(1))), "{errors:?}");

    for name in names {
        let all = places(source, name);
        assert!(all.len() > 1, "`{name}` is only once in the program");

        for place in &all {
            let (line, column) = place.split_once(':').unwrap();
            let place_of = td_pos(&uri, line.parse().unwrap(), column.parse().unwrap());
            let Json::Object(mut params) = place_of else { unreachable!() };
            params.push(("context".into(), Json::Object(vec![("includeDeclaration".into(), Json::Bool(true))])));
            let answer = c.call("textDocument/references", Json::Object(params));

            let found = answer.get("result").unwrap().items().iter().map(|found| {
                let start = found.get("range").unwrap().get("start").unwrap();
                let Some(Json::Int(line)) = start.get("line") else { panic!("{found:?}") };
                let Some(Json::Int(column)) = start.get("character") else { panic!("{found:?}") };
                format!("{line}:{column}")
            });
            assert_eq!(found.collect::<Vec<_>>(), all, "`{name}` at {place}");
        }
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// An editor asks for the places of a name each time the cursor moves. Before the lines and the
/// words of the file were looked for once, this took 5 to 7 seconds for each question.
#[cfg(unix)]
#[test]
fn references_in_a_long_file_are_quick() {
    let step = |i: usize| format!("let step{i} (a: &Order) (b: &Order) : u32 =\n  let c = a.total\n  c + b.total\n\n");
    let steps: String = (0..2500).map(step).collect();
    let source = format!("struct Order\n  total: u32\n\n{steps}let main () = print 1u8\n");

    let dir = workspace("references-long");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, &source);
    c.next_diagnostics_for(&uri);

    let before = c.processor_seconds();

    for (line, column) in [(0, 8), (1, 3)] {
        for method in ["textDocument/references", "textDocument/documentHighlight"] {
            let Json::Object(mut params) = td_pos(&uri, line, column) else { unreachable!() };
            params.push(("context".into(), Json::Object(vec![("includeDeclaration".into(), Json::Bool(true))])));
            let answer = c.call(method, Json::Object(params));
            assert_eq!(answer.get("result").unwrap().items().len(), 5001);
        }
    }

    // All four together. It was 15 seconds when each place read the file again.
    let took = c.processor_seconds() - before;
    assert!(took < 4.0, "{took} s");
    assert_eq!(c.shutdown_and_exit(), 0);
}

const SHARED: &str = "\
use Rust.std.rc.Rc
use Rust.std.sync.{Arc, Mutex}

struct Order
  total: u32

impl Order
  let twice &self = self.total * 2

let main () =
  let near = Rc.new (Order { total: 1 })
  let far = Arc.new (Mutex.new (Order { total: 2 }))
  let mut open = far.lock.unwrap
  open.total += 1
  print \"#{near.total} #{near.twice} #{open.total} #{open.twice}\"
";

#[test]
fn references_go_through_pointers_and_locks() {
    check_references("references-shared", SHARED, &["Order", "total", "twice", "near", "far", "open"]);
}

#[test]
fn references_are_found_in_the_arms_of_a_select() {
    let source = "\
struct Job
  size: u32

let async work (jobs: &Channel<Job>) (stop: &Channel<()>) =
  let mut done = 0
  while true
    select
      | Ok big <- jobs.recv when big.size > 3 ->
        done += big.size
      | Ok job <- jobs.recv ->
        let twice = job.size * 2
        done += twice
      | Err _ <- jobs.recv -> return
      | _ <- stop.recv -> return if done > 3

let main () = ()
";
    check_references("references-select", source, &["Job", "size", "jobs", "stop", "done", "big", "job", "twice"]);
}

#[test]
fn references_know_labels_and_self_and_c() {
    let source = "\
extern \"c\" as LibC
  struct tm
  val abs : i32 -> i32
  val gmtime : *const i64 -> *const tm
  val mktime : *mut tm -> i64

struct Range
  size: u32

impl Range
  let checked (from: u32) : Result<Self, String> = Ok Self { size: from }

  let open (from: u32) : Result<Self, String> = Self.checked (from + 1)

let step (range: &Range) ~(by: u32 = 1) ~(other: Range) : u32 = range.size + by + other.size

let main () : Result<(), String> =
  let first = try Range.open 1
  print \"#{step first ~by:3 ~other:(try Range.checked 2)} #{unsafe (LibC.abs 4)}\"
  Ok ()
";
    check_references("references-forms", source, &["tm", "abs", "Range", "checked", "size", "by", "other", "step"]);
}

/// From a trait, from one of its methods, and from a call through a generic bound, the editor
/// goes to the `impl` blocks of the trait, or to the methods in them.
#[test]
fn implementations_of_a_trait_and_its_methods() {
    let dir = workspace("implementations");
    let main_path = dir.join("main.nz");
    let pens_path = dir.join("pens.nz");
    let pens = "\
use Crate.Price

struct Pen
  ink: u64

impl Price for Pen
  let cents &self = self.ink
";
    std::fs::write(&pens_path, pens).unwrap();
    let source = "\
mod Pens
use Crate.Pens.Pen

trait Price
  val cents : &self -> u64

struct Book
  pages: u64

impl Price for Book
  let cents &self = self.pages * 2

let total<T: Price> (x: &T) : u64 = x.cents

let main () = print \"done\"
";
    std::fs::write(&main_path, source).unwrap();
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&main_path);
    let pens_uri = path_to_uri(&pens_path);
    c.did_open(&uri, 1, source);
    let errors = c.next_diagnostics_for(&uri);
    assert!(errors.iter().all(|e| e.get("severity") != Some(&Json::Int(1))), "{errors:?}");

    // The `impl`s are the `Book` one in main.nz and the `Pen` one in pens.nz.
    let call = source.lines().nth(12).unwrap().rfind("cents").unwrap() as i64;
    let cases: [(&str, i64, i64, Vec<(String, i64, i64)>); 3] = [
        ("the trait", 3, 6, vec![(uri.clone(), 9, 0), (pens_uri.clone(), 5, 0)]),
        ("a trait method", 4, 6, vec![(uri.clone(), 10, 6), (pens_uri.clone(), 6, 6)]),
        ("a call through the bound", 12, call + 1, vec![(uri.clone(), 10, 6), (pens_uri.clone(), 6, 6)]),
    ];

    for (what, line, column, mut expected) in cases {
        let answer = c.call("textDocument/implementation", td_pos(&uri, line, column));
        let mut found: Vec<(String, i64, i64)> = answer
            .get("result")
            .unwrap()
            .items()
            .iter()
            .map(|place| {
                let at = place.get("uri").unwrap().str().unwrap().to_string();
                let start = place.get("range").unwrap().get("start").unwrap();
                let Some(Json::Int(l)) = start.get("line") else { panic!("{place:?}") };
                let Some(Json::Int(ch)) = start.get("character") else { panic!("{place:?}") };
                (at, *l, *ch)
            })
            .collect();
        found.sort();
        expected.sort();
        assert_eq!(found, expected, "{what} at {line}:{column}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// All that hover shows for a word, at the first place of `line` in the program.
fn hover_text(c: &mut Client, uri: &str, source: &str, line: &str, word: &str) -> String {
    let at = source.find(line).unwrap() + line.find(word).unwrap();
    let (line, column) = (source[..at].matches('\n').count(), source[..at].rsplit('\n').next().unwrap().len());
    let answer = c.call("textDocument/hover", td_pos(uri, line as i64, column as i64));
    let contents = answer.get("result").and_then(|r| r.get("contents")).and_then(|c| c.get("value"));
    contents.and_then(Json::str).unwrap_or("").to_string()
}

/// The code that hover shows for a word, at the first place of `line` in the program.
fn hovered(c: &mut Client, uri: &str, source: &str, line: &str, word: &str) -> String {
    hover_text(c, uri, source, line, word).lines().nth(1).unwrap_or("").to_string()
}

/// The editor leaves the bodies of `std/core` out until somebody looks into one.
#[test]
fn names_of_the_library_are_known_from_outside_and_inside() {
    let dir = workspace("names-of-the-library");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(true, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "\
let main () =
  let mut ages: Map<String, u32> = Map.new
  ages[\"ann\"] = 41
  let next = [1u32, 2].map fun n -> n + 1
  let first = next.first
  print \"#{ages.get \"ann\":?} #{next:?} #{first:?}\"
";
    c.did_open(&uri, 1, source);
    assert_eq!(c.next_diagnostics_for(&uri), vec![]);

    for (line, word, code) in [
        ("[1u32, 2].map", "map", "val map : &self -> (T -> U) -> Vector<U>"),
        ("next.first", "first", "val first : &self -> T?"),
        ("ages.get", "get", "val get : &self -> K -> V?"),
    ] {
        assert_eq!(hovered(&mut c, &uri, source, line, word), code, "`{word}` in `{line}`");
    }

    let found =
        c.call("textDocument/definition", td_pos(&uri, 5, source.lines().nth(5).unwrap().find("get").unwrap() as i64));
    let map = found.get("result").and_then(|r| r.get("uri")).and_then(Json::str).unwrap();
    assert!(map.ends_with("/std/core/map.nz"), "{map}");
    let text = std::fs::read_to_string(uri_to_path(map)).unwrap();
    assert_eq!(hovered(&mut c, map, &text, "let entry = unsafe", "entry"), "let entry: &Entry<K, V>");

    c.did_change_full(&uri, 2, &source.replace("n + 1", "n + \"a\""));
    assert_eq!(c.next_diagnostics_for(&uri), []);
    let [error] = &c.next_diagnostics_for(&uri)[..] else { panic!("one error") };
    assert_eq!(error.get("range"), Some(&lsp_range(3, 40, 3, 43)));
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The compiler has these itself, and the library writes down what they do.
#[test]
fn definition_of_a_method_without_code() {
    let dir = workspace("method-without-code");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(true, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "\
let main () =
  let next = [1u32, 2].map fun n -> n + 1
  let whole = (0i64..3).contains 2
  let ends = (0i64..3).map fun n -> n.pow 2
  print \"#{next:?} #{whole} #{ends:?} #{\"a\".upper}\"
";
    c.did_open(&uri, 1, source);
    assert_eq!(c.next_diagnostics_for(&uri), vec![]);

    for (row, word, file) in [(1, "map", "vector"), (3, "map", "vector"), (3, "pow", "integer"), (4, "upper", "string")]
    {
        let column = source.lines().nth(row).unwrap().find(word).unwrap() as i64;
        let found = c.call("textDocument/definition", td_pos(&uri, row as i64, column));
        let found = found.get("result").unwrap();
        let path = found.get("uri").and_then(Json::str).unwrap();
        assert!(path.ends_with(&format!("/std/types/{file}.nzi")), "{word}: {path}");
        let at = found.get("range").unwrap().get("start").unwrap();
        let text = std::fs::read_to_string(uri_to_path(path)).unwrap();
        let line = text.lines().nth(at.get("line").and_then(Json::usize).unwrap()).unwrap();
        let from = at.get("character").and_then(Json::usize).unwrap();
        assert!(line.starts_with("  val ") && line[from..].starts_with(word), "{word}: {line}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn hover_knows_the_types_in_patterns_and_of_a_crate() {
    let dir = workspace("hover-patterns");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "\
use Rust.std.rc.Rc

struct Point
  x: u32
  y: f64

enum Shape
  | Dot Point
  | Line { from: Point, to: Point }

let describe (shape: &Shape) ~(name: String) =
  match shape with
    | .Dot point -> print \"#{point.x} #{point.y}\"
    | .Line { from, to: end } -> print \"#{from.x} #{end.x} #{name}\"

let main () =
  let shared = Rc.new (Point { x: 1, y: 2.0 })
  let Point { x: near, y: far } = Point { x: 3, y: 4.0 }

  for (i, (n, text)) in [(1u32, Some \"a\")].iter.enumerate
    if let Some word = text then print \"#{i} #{n} #{word} #{near} #{far} #{shared.y}\"

  describe (&(.Dot (Point { x: 1, y: 2.0 }))) ~name:\"dot\"
  print (Rust.std.process.id > 0)
";
    c.did_open(&uri, 1, source);

    for (line, word, code) in [
        ("| .Dot point", "point", "let point: Point"),
        ("| .Line { from, to: end }", "end", "let end: Point"),
        ("let Point { x: near, y: far }", "near", "let near: u32"),
        ("let Point { x: near, y: far }", "far", "let far: f64"),
        ("for (i, (n, text))", "i", "let i: usize"),
        ("for (i, (n, text))", "n", "let n: u32"),
        ("if let Some word", "word", "let word: String"),
        ("shared.y", "y", "y: f64"),
        ("~(name: String)", "String", "struct String deriving Eq, Ord"),
        ("Rust.std.process.id", "std", "Rust.std"),
        ("Rust.std.process.id", "id", "val id : () -> u32"),
        ("use Rust.std.rc.Rc", "Rc", "struct Rust.std.rc.Rc<T>"),
        ("Rc.new", "Rc", "struct Rust.std.rc.Rc<T>"),
    ] {
        assert_eq!(hovered(&mut c, &uri, source, line, word), code, "`{word}` in `{line}`");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn hover_knows_the_names_of_the_language() {
    let dir = workspace("hover-language");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "\
use Rust.std.rc.Rc

let main () =
  let n: usize = 3
  let _shared = Rc.new n
  let answer: Result<usize, String> = Ok n
  match answer with
    | Ok value -> print value
    | Err problem -> print problem
  print \"hello\"
";
    c.did_open(&uri, 1, source);

    for (line, word, code, sentence) in [
        ("print \"hello\"", "print", "val print : T -> ()", "Writes a value"),
        ("let answer: Result<usize, String> = Ok n", "Ok", "Result.Ok T", "A Result that worked"),
        ("| Ok value", "Ok", "Result.Ok T", "A Result that worked"),
        ("let n: usize", "usize", "usize", "A whole number without a sign"),
        ("use Rust.std.rc.Rc", "Rust", "Rust", "names of Rust crates"),
        ("use Rust.std.rc.Rc", "std", "Rust.std", "The Rust crate `std`"),
        ("use Rust.std.rc.Rc", "rc", "Rust.std.rc", "A module of the Rust crate `std`"),
    ] {
        let hover = hover_text(&mut c, &uri, source, line, word);
        assert!(hover.contains(code), "`{word}` in `{line}`: {hover}");
        assert!(hover.contains(sentence), "`{word}` in `{line}`: {hover}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_number_without_a_type_is_called_a_number() {
    let dir = workspace("open-numbers");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    // Only the missing name is an error here, so nothing says what the numbers are.
    let source = r#"let main () =
  let print = 3
  let _x = print
  let list = [1, 2]
  let _y = list
  let share = 2.5
  let _z = share
  let empty = []
  let _e = empty
  let read = "3".parse.unwrap
  let _r = read
  let next = fun n -> n + 1
  missing ()
"#;
    c.did_open(&uri, 1, source);

    for (line, word, shown) in [
        ("let _x = print", "print", "let print: a whole number"),
        ("let _y = list", "list", "let list: Vector<whole number>"),
        ("let _z = share", "share", "let share: f64"),
        ("let _e = empty", "empty", "let empty: Vector<A>"),
        ("let _r = read", "read", "let read: a number"),
    ] {
        assert_eq!(hovered(&mut c, &uri, source, line, word), shown);
    }

    let hints = hinted(&mut c, &uri, source, 0..1000);
    let expected = r#"let main () =
  let print = 3
  let _x: a whole number = print
  let list = [1, 2]
  let _y = list
  let share = 2.5
  let _z: f64 = share
  let empty = []
  let _e = empty
  let read: a number = "3".parse.unwrap
  let _r: a number = read
  let next: whole number -> whole number = fun n -> n + 1
  missing ()
"#;
    assert_eq!(hints, expected);
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn names_are_known_in_a_line_that_is_not_finished() {
    let dir = workspace("unfinished-line");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let mut version = 1;
    c.did_open(&uri, version, "");

    // The line, and what hover shows for its last word.
    for (line, shown) in [
        ("if order", "let order: Order"),
        ("if order.total > 3 && limit", "let limit: u32"),
        ("match order", "let order: Order"),
        ("for line in order.lines", "lines: Vector<u32>"),
        ("while order.total < limit", "let limit: u32"),
        ("let x: u32 = limit +\n  let y = limit", "let limit: u32"),
        ("print (order.total + )\n  let y = limit", "let limit: u32"),
        ("order.lines.map fun line", "let line: u32"),
        ("match order.lines.first with\n    | Some line", "let line: u32"),
        ("let next = limit", "let limit: u32"),
    ] {
        let start = "struct Order\n  total: u32\n  lines: Vector<u32>\n\nlet show (order: Order) (limit: u32) =\n  ";
        let source = format!("{start}{line}\n  print limit\n\nlet main () = ()\n");
        version += 1;
        c.did_change_full(&uri, version, &source);

        let last_line = line.lines().last().unwrap();
        let word = last_line.rsplit([' ', '.']).next().unwrap();
        let at = start.len() + line.len() - word.len();
        let row = source[..at].matches('\n').count() as i64;
        let column = (at - source[..at].rfind('\n').unwrap() - 1) as i64;
        let answer = c.call("textDocument/hover", td_pos(&uri, row, column));
        let contents = answer.get("result").and_then(|r| r.get("contents")).and_then(|c| c.get("value"));
        let found = contents.and_then(Json::str).unwrap_or("").lines().nth(1).unwrap_or("");
        assert_eq!(found, shown, "{line}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn errors_in_other_lines_wait_until_nobody_types() {
    let dir = workspace("errors-wait");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let program =
        |value: &str| format!("let main () =\n  let total: u32 = {value}\n  let next: u32 = total\n  print next\n");
    let lines = |diags: Vec<Json>| {
        let line = |d: &Json| d.get("range").unwrap().get("start").unwrap().get("line").and_then(Json::i64).unwrap();
        diags.iter().map(line).collect::<Vec<_>>()
    };

    c.did_open(&uri, 1, &program("3"));
    assert_eq!(lines(c.next_diagnostics_for(&uri)), []);

    // The type is gone, and the line below is only wrong because of that.
    let half = program("3").replace("total: u32", "total: S");
    c.did_change_full(&uri, 2, &half.replace("= 3", "= \"\""));
    assert_eq!(lines(c.next_diagnostics_for(&uri)), []);
    let half = program("3").replace("total: u32", "total: String").replace("= 3", "= \"\"");
    c.did_change_full(&uri, 3, &half);
    assert_eq!(lines(c.next_diagnostics_for(&uri)), []);
    assert_eq!(lines(c.next_diagnostics_for(&uri)), [2], "after a pause");

    // It is shown by now, so it stays there.
    c.did_change_full(&uri, 4, &half.replace("\"\"", "\"a\""));
    assert_eq!(lines(c.next_diagnostics_for(&uri)), [2]);
    c.did_change_full(&uri, 5, &program("3"));
    assert_eq!(lines(c.next_diagnostics_for(&uri)), []);

    // Nothing waits when the file is saved, or when more than a line changes.
    c.did_change_full(&uri, 6, &half);
    assert_eq!(lines(c.next_diagnostics_for(&uri)), []);
    let document = Json::Object(vec![("uri".into(), Json::Str(uri.clone()))]);
    c.notify("textDocument/didSave", Json::Object(vec![("textDocument".into(), document)]));
    assert_eq!(lines(c.next_diagnostics_for(&uri)), [2]);
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The line and the message of each.
fn lines_and_messages(diags: &[Json]) -> Vec<String> {
    let show = |d: &Json| {
        let line = d.get("range").unwrap().get("start").unwrap().get("line").and_then(Json::i64).unwrap();
        format!("{line}: {}", d.get("message").and_then(Json::str).unwrap())
    };
    diags.iter().map(show).collect()
}

/// Each letter of a name would have an error of its own.
#[test]
fn errors_do_not_jump_while_somebody_types() {
    let dir = workspace("errors-jump");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let start = "let main () =\n  let counter: u32 = 3\n  print counter\n  ";
    let mut text = start.to_string();
    c.did_open(&uri, 1, &text);
    assert!(c.next_diagnostics_for(&uri).is_empty());

    for (i, letter) in "print counte".chars().enumerate() {
        text.push(letter);
        c.did_change_full(&uri, i as i64 + 2, &text);
        let shown = shown_by_now(&mut c, &uri).unwrap();
        assert!(shown.is_empty(), "{text:?}: {shown:?}");
    }

    let unknown = ["3: `counte` is not defined"];
    assert_eq!(lines_and_messages(&c.next_diagnostics_for(&uri)), unknown, "after a pause");
    // It is gone at once.
    c.did_change_full(&uri, 20, &(text + "r"));
    assert_eq!(c.next_diagnostics_for(&uri), []);
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Nothing stays hidden: once nobody types for longer, or after a save, it is what `check` shows.
#[test]
fn errors_that_the_next_lines_can_take_away_wait_longer() {
    let dir = workspace("errors-settle");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let way = "enum Way\n  | Left\n  | Right\n\n";
    let trait_ = "trait Shown\n  val shown : &self -> String\n  val short : &self -> String\n\nstruct P\n  x: u32\n\n";
    let main = "\nlet main () = print 1u8\n";

    for (i, (before, typed, after, soon, later)) in [
        (
            "let main () =\n  let mut n = 0\n  ".to_string(),
            "print 2u8",
            "",
            vec![],
            vec!["1: the type of this number isn't known: integers have no default type"],
        ),
        (
            format!("{way}let turn (way: &Way) =\n  match way with\n    | .Left -> "),
            "1u8",
            main,
            vec![],
            vec!["5: this `match` doesn't cover every `Way`: not matched: `.Right`"],
        ),
        (
            format!("{trait_}impl Shown for P\n  let shown &self = "),
            "\"a\"",
            main,
            vec![],
            vec!["7: `impl Shown for P` is missing `short`"],
        ),
        (
            "let twice (n: u32) : u32 =\n  let m = ".to_string(),
            "n * 2",
            main,
            vec![],
            vec!["1: expected `u32`, found `()`: the block ends here, without a value"],
        ),
        // Only one of the errors of a line that isn't finished.
        (
            "struct Item\n  text: String\n  done: bool\n\nlet main () =\n  print Item { te".to_string(),
            "x",
            " }\n",
            vec!["5: `Item` has no field `tex`"],
            vec!["5: `Item` has no field `tex`", "5: `tex` is not defined"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let saves = i % 2 == 1;
        let path = dir.join(format!("main{i}.nz"));
        let uri = path_to_uri(&path);
        let whole = format!("{before}{typed}{after}");
        c.did_open(&uri, 1, &format!("{before}{}{after}", &typed[1..]));
        c.next_diagnostics_for(&uri);
        let mut version = 1;

        // A busy computer can take longer than the server waits. It has to be right in one of five times.
        let all = loop {
            assert!(version < 16, "it waited after the save");
            // What is shown now would stay.
            c.did_change_full(&uri, version + 1, "print 1u8\n");
            while c.next_diagnostics_for(&uri) != [] {}
            c.did_change_full(&uri, version + 2, &format!("{before}{after}"));
            c.did_change_full(&uri, version + 3, &whole);
            version += 3;
            let start = std::time::Instant::now();
            let is_soon = || start.elapsed() < std::time::Duration::from_secs(5);
            let mut shown = shown_by_now(&mut c, &uri).unwrap_or_default();

            // A check can take longer than that here, and then it has shown this already.
            while start.elapsed() < std::time::Duration::from_millis(1500) {
                std::thread::sleep(std::time::Duration::from_millis(100));
                shown = shown_by_now(&mut c, &uri).unwrap_or(shown);
            }

            if !is_soon() {
                continue;
            }

            assert_eq!(lines_and_messages(&shown), soon, "{whole}");

            if saves {
                c.notify("textDocument/didSave", about(&uri));
            }

            let all = lines_and_messages(&c.next_diagnostics_for(&uri));

            if !saves || is_soon() {
                break all;
            }
        };

        assert!(later.iter().all(|l| all.iter().any(|a| a == l)), "{whole}\n{all:?}");
        std::fs::write(&path, &whole).unwrap();
        let errors = match nozomi_compiler::build::check(&path.to_string_lossy(), &whole) {
            Err(nozomi_compiler::build::BuildError::Program(errors, _)) => errors.len(),
            _ => 0,
        };
        assert_eq!(all.len(), errors, "{whole}\n{all:?}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// While the line that somebody types isn't right, nobody knows who owns what. What was wrong with
/// that before is so still, in all lines that have nothing to do with it.
#[test]
fn errors_about_moves_stand_still_while_somebody_types() {
    let dir = workspace("moves-stand-still");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let moved = "let moved (names: Vector<String>) =\n  let all = names\n  print \"#{all.len} #{names.len}\"\n\n";
    let above = "let twice (n: u32) =\n  ";
    let below = "\n\nlet main () =\n  moved [\"a\"]\n  print (twice 2u32)\n";
    let mut version = 1;
    c.did_open(&uri, 1, &format!("{above}n{below}\n{moved}"));
    let at = |text: &str| text[..text.find("  print \"#{all").unwrap()].matches('\n').count() as i64;
    let shown = lines_and_messages(&c.next_diagnostics_for(&uri));
    assert!(shown.len() == 1 && shown[0].contains("`names`"), "{shown:?}");
    let error = |line: i64| shown[0].replacen(shown[0].split(':').next().unwrap(), &line.to_string(), 1);

    let whole = format!("{above}n{below}\n{moved}");

    // In a function above it, which has a second line then, and in a new one below.
    for (before, typed, after) in [
        (above, "let m = n * 2\n  let text: String = \"#{m}\"\n  text", format!("\n{below}\n{moved}")),
        (&whole, "struct P\n  x: u32\n\nimpl P\n  let y &self = self.x\n", String::new()),
    ] {
        let mut text = before.to_string();
        let mut was_slow = false;
        version += 1;
        c.did_change_full(&uri, version, &format!("{before}{}{after}", if after.is_empty() { "" } else { "n" }));
        shown_by_now(&mut c, &uri);

        for letter in typed.chars() {
            text.push(letter);
            version += 1;
            let now = format!("{text}{after}");
            let start = std::time::Instant::now();
            c.did_change_full(&uri, version, &now);
            let shown = lines_and_messages(&shown_by_now(&mut c, &uri).unwrap());
            // On a busy computer that is a pause, and then the line itself has an error too.
            was_slow |= start.elapsed() > std::time::Duration::from_millis(300);
            assert!(shown.contains(&error(at(&now))), "{now}{shown:?}");
            assert!(was_slow || shown.len() == 1, "{now}{shown:?}");
        }
    }

    // An empty line right above it, while another one can't be read
    let broken = whole.replace("  n\n", "  n +\n");
    c.did_change_full(&uri, version + 1, &whole);
    c.did_change_full(&uri, version + 2, &broken);
    let broken = broken.replace("= names\n", "= names\n  \n");
    c.did_change_full(&uri, version + 3, &broken);
    let now = lines_and_messages(&shown_by_now(&mut c, &uri).unwrap());
    assert!(now.contains(&error(at(&broken))), "{now:?}");
    version += 3;

    // Somebody writes the line that repairs it.
    c.did_change_full(&uri, version + 1, &whole);
    shown_by_now(&mut c, &uri);
    c.did_change_full(&uri, version + 2, &whole.replace("= names", "= names."));
    let now = lines_and_messages(&shown_by_now(&mut c, &uri).unwrap());
    assert!(!now.contains(&error(at(&whole))), "{now:?}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// A wrong type in one function says nothing against what another one borrows.
#[test]
fn hover_knows_borrows_beside_a_wrong_type() {
    let dir = workspace("borrows-beside");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let program = "let typed (n: u32) =\n  let text: String = n\n  print text\n\n\
        let count (names: &Vector<String>) =\n  let mut more = []\n  for name in names\n    more.push name\n  more.len\n\n\
        let main () =\n  typed 1\n  print (count [\"a\"])\n";
    c.did_open(&uri, 1, program);
    assert_eq!(c.next_diagnostics_for(&uri).len(), 1);
    assert_eq!(hovered(&mut c, &uri, program, "let mut more", "more"), "let mut more: Vector<&String>");
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// `nozomi check` shows both too.
#[test]
fn a_wrong_type_and_a_wrong_borrow_are_shown_together() {
    let dir = workspace("type-and-borrow");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let path = dir.join("main.nz");
    let uri = path_to_uri(&path);
    let program = "let typed (n: u32) =\n  let text: String = n\n  print text\n\n\
        let moved (names: Vector<String>) =\n  let all = names\n  print \"#{all.len} #{names.len}\"\n\n\
        let main () =\n  typed 1\n  moved [\"a\"]\n";
    std::fs::write(&path, program).unwrap();
    let checked = nozomi_compiler::build::check(&path.to_string_lossy(), program);
    let Err(nozomi_compiler::build::BuildError::Program(errors, _)) = checked else { panic!("it is wrong") };
    let codes: Vec<&str> = errors.iter().map(|e| e.code).collect();
    assert_eq!(codes, ["type-mismatch", "use-after-move"]);

    let codes_of = |diags: Vec<Json>| -> Vec<String> {
        diags.iter().map(|d| d.get("code").and_then(Json::str).unwrap().to_string()).collect()
    };
    c.did_open(&uri, 1, program);
    assert_eq!(codes_of(c.next_diagnostics_for(&uri)), codes);
    // Once the type is right, the other one is still there.
    c.did_change_full(&uri, 2, &program.replace("= n\n", "= \"#{n}\"\n"));
    assert_eq!(codes_of(c.next_diagnostics_for(&uri)), ["use-after-move"]);
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// It shows what `check` shows then. While somebody types in another line it stays where it is.
#[test]
fn the_one_missing_sign_is_found_when_nobody_types() {
    let dir = workspace("one-sign");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let program = "let twice (n: i64) = n * 2\n\nlet main () =\n  let all = [1i64].map (fun x twice x)\n  print all.len\n  print 3i64\n";
    let shown = |diags: Vec<Json>| {
        let show = |d: &Json| {
            let line = d.get("range").unwrap().get("start").unwrap().get("line").and_then(Json::i64).unwrap();
            format!("{line}: {}", d.get("message").and_then(Json::str).unwrap())
        };
        diags.iter().map(show).collect::<Vec<_>>()
    };
    let sign = |line: usize| format!("{line}: a `->` is missing in this line");

    c.did_open(&uri, 1, program);
    assert_ne!(shown(c.next_diagnostics_for(&uri)), [sign(3)]);
    assert_eq!(shown(c.next_diagnostics_for(&uri)), [sign(3)], "after a pause");

    // Its edit is the one of `nozomi fix`.
    let document = Json::Object(vec![("uri".into(), Json::Str(uri.clone()))]);
    let context = Json::Object(vec![("diagnostics".into(), Json::Array(vec![]))]);
    let params =
        vec![("textDocument".into(), document), ("range".into(), lsp_range(3, 16, 3, 16)), ("context".into(), context)];
    let answer = c.call("textDocument/codeAction", Json::Object(params));
    let action = &answer.get("result").unwrap().items()[0];
    assert_eq!(action.get("isPreferred"), Some(&Json::Bool(true)));
    let edit = format!("{:?}", action.get("edit").unwrap());
    assert!(edit.contains("-> "), "{edit}");

    // Somebody types below it, and then above it.
    let below = program.replace("3i64", "34i64");
    c.did_change_full(&uri, 2, &below);
    assert_eq!(shown(c.next_diagnostics_for(&uri)), [sign(3)]);
    let above = below.replace("* 2\n", "* 2\n\n");
    c.did_change_full(&uri, 3, &above);
    assert_eq!(shown(c.next_diagnostics_for(&uri)), [sign(4)]);

    // In its own line, only what is wrong there now counts.
    c.did_change_full(&uri, 4, &above.replace("twice x)", "twice x + )"));
    assert!(!shown(c.next_diagnostics_for(&uri)).contains(&sign(4)));
    c.did_change_full(&uri, 5, &above.replace("fun x", "fun x ->"));
    assert_eq!(shown(c.next_diagnostics_for(&uri)), Vec::<String>::new());
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// `mut` can come after `let`, and so can a new name. Only what fits the letters so far is offered.
#[test]
fn completes_words_of_the_language_where_a_new_name_can_be() {
    let dir = workspace("completion-language");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let mut at = |source: &str| {
        let found = completions(&mut c, &dir, source);
        found.into_iter().map(|i| i.0).collect::<Vec<_>>()
    };

    for (line, expected) in [
        ("  let m‸\n", vec!["mut"]),
        ("  let S‸\n", vec!["Some"]),
        ("  let my‸\n", vec![]),
        ("  if let ‸\n", vec!["Err", "Ok", "Some"]),
        ("  for m‸\n", vec!["mut"]),
        ("  for i‸\n", vec![]),
        ("  match trains.pop with\n    | Some t w‸\n", vec!["when"]),
        ("  match trains.pop with\n    | Some t‸\n", vec![]),
    ] {
        assert_eq!(at(&format!("{TRAINS}{line}")), expected, "{line}");
    }

    for (source, expected) in [
        ("let as‸", vec!["async"]),
        ("struct Train de‸\n  to: String\n", vec!["deriving"]),
        ("enum Status d‸\n  | Left\n", vec!["deriving"]),
        ("struct Train‸\n  to: String\n", vec![]),
        ("struct Train deriving D‸\n  to: String\n", vec!["Debug", "Default"]),
        ("struct Train deriving Debug, D‸\n  to: String\n", vec!["Default"]),
        ("impl Train\n  let show &‸", vec!["mut", "self"]),
        ("impl Train\n  let show &mut s‸", vec!["self"]),
        ("impl Train\n  let show se‸", vec!["self"]),
        ("let show se‸", vec![]),
        ("let show (se‸", vec![]),
        ("let show (a: u32) se‸", vec![]),
    ] {
        assert_eq!(at(source), expected, "{source}");
    }

    let has = |found: Vec<String>, name: &str| found.iter().any(|n| n == name);
    assert!(has(at("trait Named\n  v‸\n"), "val"));
    assert!(has(at("trait Named\n  val name : &s‸\n"), "self"));
    let types = at(&TRAINS.replace("Named for Train", "Named for ‸"));
    assert!(has(types.clone(), "Train") && !has(types, "print"));
    let in_guard = format!("{TRAINS}  match trains.pop with\n    | Some t when t.‸\n");
    assert_eq!(at(&in_guard), ["to", "status", "name", "clone"]);
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn completes_methods_of_rust_that_the_program_does_not_call_yet() {
    let dir = workspace("completion-uncalled");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uses = "use Rust.std.sync.{Arc, RwLock}\nuse Rust.std.collections.VecDeque\n\nlet main () =\n";
    let mut at = |lines: &str| completions(&mut c, &dir, &format!("{uses}{lines}"));

    // An `Arc` of a file has a `read` too, which isn't for this one.
    let of_lock = at("  let names = Arc.new (RwLock.new \"\")\n  names.‸\n");
    let read = of_lock.iter().find(|i| i.0 == "read").unwrap();
    assert!(read.1.contains("RwLockReadGuard"), "{read:?}");

    let of_queue = at("  let mut names: VecDeque<String> = VecDeque.new\n  names.‸\n");
    let has = |name: &str| of_queue.iter().any(|i| i.0 == name);
    assert!(has("push_back") && has("rotate_left") && has("extend"), "{of_queue:?}");
    // For a loop, and for a `VecDeque<u8>`.
    assert!(!has("(item)") && !has("write_all"), "{of_queue:?}");

    let made = at("  let mut names: VecDeque<String> = VecDeque.‸\n");
    assert!(made.iter().any(|i| i.0 == "with_capacity"), "{made:?}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn completes_variants_and_types_in_unfinished_lines() {
    let dir = workspace("completion-parts");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let mut at = |source: &str| {
        let found = completions(&mut c, &dir, source);
        found.into_iter().map(|i| i.0).collect::<Vec<_>>()
    };

    for line in [
        "  let (to, .‸\n",
        "  if let Some (.‸\n",
        "  let Some (.‸) = [first.status].pop else return\n",
        "  match [first.status].pop with\n    | Some (.‸\n",
        "  let to = try find first else .‸\n",
        "  _ = [first.status].contains .‸\n",
    ] {
        assert_eq!(at(&format!("{TRAINS}{line}")), ["Waiting", "Left"], "{line}");
    }

    for (source, name) in [
        ("let largest<Item: Ord> (a: &‸", "Item"),
        ("let read_all () : Result<String, Er‸", "Error"),
        ("struct Train\n\nimpl Train\n  let make () : Result<S‸", "Self"),
        ("trait Named\n  val same : &self -> ‸\n", "Self"),
        ("struct Train\n\nlet of (trains: Map<String, ‸", "Train"),
        ("struct Train\n\nlet of (id: u32) : (‸", "Train"),
    ] {
        let found = at(source);
        assert!(found.iter().any(|n| n == name), "{source}: {found:?}");
        assert!(!found.iter().any(|n| n == "print" || n == "match"), "{source}: {found:?}");
    }

    assert!(!at("let main () =\n  ‸").contains(&"Self".to_string()));

    // The names of a call's arguments.
    let ship = "let ship (id: u32) ~(to: String) ~(late = false) = print \"#{id} #{to} #{late}\"\n\n";
    assert_eq!(at(&format!("{ship}let main () =\n  ship 1 ~‸\n")), ["to", "late"]);
    assert_eq!(at(&format!("{ship}let main () =\n  ship 1 ~to:\"Zadar\" ~l‸\n")), ["late"]);

    // Other files, and modules of the library.
    std::fs::write(dir.join("night_train.nz"), "let speed = 80\n").unwrap();
    assert_eq!(at("mod ‸\n"), ["NightTrain"]);
    let used = at("use ‸\n");
    // `use Json` is an error, and only these fit.
    assert_eq!(used, ["Crate", "Nozomi", "Rust"]);
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn hover_leaves_words_that_are_not_names_alone() {
    let dir = workspace("hover-not-names");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "\
let main () =
  // print, Ok and usize in a comment
  let _text = \"print, Ok and usize in a text\"
  let n = 3
  print \"#{Ok n}\"
  let _missing = missing.print
  let print = 3usize
  let _shadow = print
";
    c.did_open(&uri, 1, source);

    // The same spellings in a comment and in a text are not names.
    for (line, word) in [
        ("// print, Ok and usize", "print"),
        ("// print, Ok and usize", "Ok"),
        ("// print, Ok and usize", "usize"),
        ("let _text = \"print, Ok and usize", "print"),
        ("let _text = \"print, Ok and usize", "Ok"),
        ("let _text = \"print, Ok and usize", "usize"),
        // Nor is a field of something that does not resolve.
        ("let _missing = missing.print", "print"),
    ] {
        assert_eq!(hover_text(&mut c, &uri, source, line, word), "", "`{word}` in `{line}`");
    }

    // In a hole it is code again, and a `print` of your own is yours:
    // the hover is the local `let`, with its type, not the language's.
    let hole = hover_text(&mut c, &uri, source, "print \"#{Ok n}\"", "Ok");
    assert!(hole.contains("Result.Ok"), "{hole}");
    let shadow = hover_text(&mut c, &uri, source, "let _shadow = print", "print");
    assert!(shadow.contains("let print: usize"), "{shadow}");
    assert!(!shadow.contains("Writes a value"), "{shadow}");

    // A name being declared is the program's, not the language's, even
    // when the declaration is too broken to hold: none of these may
    // show the language hover for the spelling.
    let broken_uri = path_to_uri(&dir.join("broken.nz"));
    let broken = "struct print\nval Ok\ntype usize\n";
    c.did_open(&broken_uri, 1, broken);
    for (line, word, language) in [
        ("struct print", "print", "Writes a value"),
        ("val Ok", "Ok", "A Result that worked"),
        ("type usize", "usize", "A whole number without a sign"),
    ] {
        let hover = hover_text(&mut c, &broken_uri, broken, line, word);
        assert!(!hover.contains(language), "`{word}` in `{line}`: {hover}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn completes_behind_pointers_and_locks() {
    let dir = workspace("completion-shared");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);

    for (from, to) in [
        ("open.total += 1", "open.‸"),
        ("  let far", "  near.‸\n  let far"),
        ("  print", "  far.lock.unwrap.‸\n  print"),
    ] {
        let found = completions(&mut c, &dir, &SHARED.replacen(from, to, 1));
        let has = |name: &str| found.iter().any(|f| f.0 == name);
        assert!(has("total") && has("twice"), "{to}: {found:?}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn completes_in_an_impl_and_a_select() {
    let dir = workspace("completion-places");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let source = "\
struct Job
  size: u32

impl Job
  let new (size: u32) = Self { size }

  let small () = Self.‸

let async work (jobs: &Channel<Job>) =
  select
    | Ok job <- jobs.recv -> print job.‸
    | Err _ <- jobs.recv -> ()

let main () = ()
";
    let in_impl = completions(&mut c, &dir, &source.replacen("job.‸", "job.size", 1));
    assert!(in_impl.iter().any(|f| f.0 == "new"), "{in_impl:?}");
    let in_arm = completions(&mut c, &dir, &source.replacen("Self.‸", "Self.new 1", 1));
    assert_eq!(in_arm[0].0, "size", "{in_arm:?}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The program as an editor shows it: `source` with the hints for these lines in it.
fn hinted(c: &mut Client, uri: &str, source: &str, lines: std::ops::Range<i64>) -> String {
    let document = Json::Object(vec![("uri".into(), Json::Str(uri.into()))]);
    let range = lsp_range(lines.start, 0, lines.end, 0);
    let params = Json::Object(vec![("textDocument".into(), document), ("range".into(), range)]);
    let answer = c.call("textDocument/inlayHint", params);
    let hints = answer.get("result").unwrap_or_else(|| panic!("{answer:?}")).items();

    let as_edit = |hint: &Json| {
        assert_eq!(hint.get("kind"), Some(&Json::Int(1)), "the kind of a type");
        let space = if hint.get("paddingLeft").is_some_and(Json::is_true) { " " } else { "" };
        let text = format!("{space}{}", hint.get("label").and_then(Json::str).unwrap());
        let at = hint.get("position").unwrap().clone();
        let range = Json::Object(vec![("start".into(), at.clone()), ("end".into(), at)]);
        Json::Object(vec![("range".into(), range), ("newText".into(), Json::Str(text))])
    };

    apply_utf16_edits(source, &hints.iter().map(as_edit).collect::<Vec<_>>())
}

/// Opens a program, and gives it with all its hints.
fn open_hinted(name: &str, source: &str) -> String {
    let dir = workspace(name);
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, source);
    let shown = hinted(&mut c, &uri, source, 0..1000);
    assert_eq!(c.shutdown_and_exit(), 0);
    shown
}

#[test]
fn hints_show_the_types_that_are_left_out() {
    let source = r##"const LIMIT = 10

struct Item
  name: String
  price: u32

trait Named
  val title : &self -> &String
  default val shout : &self -> String
  let shout &self = self.title.upper

impl Named for Item
  let title &self = &self.name

impl Item
  let make price = Item { name: "x", price }
  let cost &self times = self.price * times
  let rename &mut self name =
    self.name = name

let subtotal items =
  let total = items.map .price |> .sum
  total

let add (n: u32) : u32 = n + LIMIT

let bump xs = xs.push 3

let pair a b = (b, a)

let same x =
  let y = x
  y

let twice f (a, b) = f (a + b)

let scale ~by ~(times = 2) x : u32 = x * by * times

let main () =
  let items = [Item { name: "a", price: 3 }]
  let mut bytes: Vector<u8> = []
  bump &mut bytes
  let Some first = items.first else return
  let r = &items
  let (q, p) = pair (add 1) "x"
  let Item { name, price } = Item.make 3
  let mut made = Item.make 4
  made.rename "z"
  let inner a = a + p
  for i in items
    print (i.cost 2 + made.price)
  print "#{subtotal r} #{first.title} #{first.shout} #{q} #{name} #{price} #{same 1.5} #{inner 2}"
  print "#{twice (fun x -> x + p) (1, 2)} #{scale ~by:2 3}"
"##;
    let expected = r##"const LIMIT: u32 = 10

struct Item
  name: String
  price: u32

trait Named
  val title : &self -> &String
  default val shout : &self -> String
  let shout &self = self.title.upper

impl Named for Item
  let title &self : &String = &self.name

impl Item
  let make (price: u32) : Item = Item { name: "x", price }
  let cost &self (times: u32) : u32 = self.price * times
  let rename &mut self (name: String) : () =
    self.name = name

let subtotal (items: &Vector<Item>) : u32 =
  let total: u32 = items.map .price |> .sum
  total

let add (n: u32) : u32 = n + LIMIT

let bump (xs: &mut Vector<u8>) : () = xs.push 3

let pair<A, B> (a: A) (b: B) : (B, A) = (b, a)

let same<A> (x: A) : A =
  let y: A = x
  y

let twice<A> (f: u32 -> A) ((a, b): (u32, u32)) : A = f (a + b)

let scale ~(by: u32) ~(times: u32 = 2) (x: u32) : u32 = x * by * times

let main () =
  let items: Vector<Item> = [Item { name: "a", price: 3 }]
  let mut bytes: Vector<u8> = []
  bump &mut bytes
  let Some first: &Item? = items.first else return
  let r: &Vector<Item> = &items
  let (q, p): (String, u32) = pair (add 1) "x"
  let Item { name, price } = Item.make 3
  let mut made: Item = Item.make 4
  made.rename "z"
  let inner (a: u32) : u32 = a + p
  for i in items
    print (i.cost 2 + made.price)
  print "#{subtotal r} #{first.title} #{first.shout} #{q} #{name} #{price} #{same 1.5} #{inner 2}"
  print "#{twice (fun x -> x + p) (1, 2)} #{scale ~by:2 3}"
"##;
    assert_eq!(open_hinted("hints", source), expected);
}

#[test]
fn hints_skip_what_the_value_says() {
    let source = r##"struct Point
  x: u32

struct Held<T>
  item: T

let show (f: &f32) = print f

let main () =
  let text = "hi"
  let yes = true
  let letter = 'a'
  let half = -0.5
  let point = Point { x: 1 }
  let single = 1.5
  let held = Held { item: "a" }
  let count = 3
  let longer = fun n -> n + count + text.len
  show single
  print "#{yes} #{letter} #{half} #{point.x} #{held.item} #{longer 1}"
"##;
    let expected = source
        .replace("(f: &f32) =", "(f: &f32) : () =")
        .replace("let single =", "let single: f32 =")
        .replace("let held =", "let held: Held<String> =")
        .replace("let count =", "let count: usize =")
        .replace("let longer =", "let longer: usize -> usize =");
    assert_eq!(open_hinted("hints-obvious", source), expected);

    // The type of the whole `select`, with two events.
    let source = r##"let async main () =
  let text =
    select
      | _ <- Time.sleep (secs 60) -> "long"
      | _ <- Time.sleep (millis 5) -> "short"
  print text
"##;
    assert_eq!(open_hinted("hints-select", source), source.replace("let text =", "let text: String ="));
}

/// Nothing in the code says that `try` makes one error out of another one.
#[test]
fn hints_show_what_try_makes_of_an_error() {
    let dir = workspace("hints-try");
    let krate = dir.join("drinks");
    std::fs::create_dir_all(krate.join("src")).unwrap();
    let manifest = "[package]\nname = \"drinks\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n";
    std::fs::write(krate.join("Cargo.toml"), manifest).unwrap();
    let library = "#[derive(Debug)]
pub struct Cold;
#[derive(Debug)]
pub struct Bad(pub Cold);
impl From<Cold> for Bad { fn from(e: Cold) -> Self { Bad(e) } }
pub fn pour(n: u32) -> Result<u32, Cold> { if n > 9 { Ok(n) } else { Err(Cold) } }
pub fn serve(n: u32) -> Result<u32, Bad> { Ok(pour(n)?) }
";
    std::fs::write(krate.join("src/lib.rs"), library).unwrap();
    std::fs::write(dir.join("package.toml"), "[rust]\ndrinks = { path = \"drinks\" }\n").unwrap();
    let source = "use Rust.drinks.{pour, serve, Bad}

let both (n: u32) : Result<u32, Bad> =
  let a = 5u32 + try pour n
  let b = a + 1 |> try pour
  Ok (a + b + try serve n)

let main () = print \"#{both 1:?}\"
";
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, source);
    let shown = hinted(&mut c, &uri, source, 0..100);
    assert_eq!(c.shutdown_and_exit(), 0);

    let made = "try into Bad pour";
    let expected =
        source.replace("try pour", made).replace("let a =", "let a: u32 =").replace("let b =", "let b: u32 =");
    assert_eq!(shown, expected);
}

/// An editor shows both for the same name.
#[test]
fn hover_and_hints_say_the_same_type() {
    let dir = workspace("hints-hover");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = r##"let step n = n + 1

let main () =
  let words = ["a", "b"]
  let whole = &words
  let last = words.last
  let steps = [Some step, None]
  let later = Some (fun n -> step n + words.len)
  print "#{whole.len} #{last:?} #{steps.len} #{later.is_some}"
"##;
    c.did_open(&uri, 1, source);
    let shown = hinted(&mut c, &uri, source, 0..100);

    for (line, ty) in
        [(4, "&Vector<String>"), (5, "&String?"), (6, "Vector<(usize -> usize)?>"), (7, "(usize -> usize)?")]
    {
        let hint = shown.lines().nth(line as usize).unwrap();
        assert!(hint.contains(&format!(": {ty} =")), "{hint}");
        let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, line, 7)));
        assert!(hover.contains(&format!(": {ty}\\n")), "{hover}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The check knows no borrows, so the type of a `fun` that lends comes from its value.
#[test]
fn hover_and_hints_say_what_a_fun_lends() {
    let source = r##"struct Person
  name: String
  age: u32

let main () =
  let mut people = [Person { name: "Ann", age: 20 }, Person { name: "Bob", age: 30 }]
  let find = fun name -> people.find fun p -> p.name == name
  let first = fun () -> &people[0]
  let pair = fun i -> (&people[i], people[i].age)
  let safe = fun i -> if i < people.len then Ok &people[i] else Err "nobody"
  print "#{(find "Ann").is_some} #{(first ()).name} #{(pair 1).1}"
  print "#{(safe 7).is_ok}"
  let age = fun (p: &mut Person) -> &mut p.age
  let place = age &mut people[0]
  place += 1
  let grow = fun p ->
    p.age += 1
  grow &mut people[1]
"##;
    let shown = right_hinted("hints-lending", source);
    let dir = workspace("hover-lending");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, source);

    for (name, ty) in [
        ("find", "String -> &Person?"),
        ("first", "() -> &Person"),
        ("pair", "usize -> (&Person, u32)"),
        ("safe", "usize -> Result<&Person, String>"),
        ("age", "&mut Person -> &mut u32"),
        ("grow", "&mut Person -> ()"),
    ] {
        assert!(shown.contains(&format!("  let {name}: {ty} =")), "{name}: {shown}");
        let line = source.lines().position(|l| l.starts_with(&format!("  let {name} ="))).unwrap();
        let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, line as i64, 7)));
        assert!(hover.contains(&format!(": {ty}\\n")), "{hover}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The same for a `fun` that is in another value. Where nothing says what it borrows, there is no
/// hint.
#[test]
fn hover_and_hints_say_what_a_stored_fun_lends() {
    let source = r##"struct Kept<T>
  it: T

struct Named
  it: () -> &Vector<String>

let all_of (xs: &Vector<String>) =
  let in_list = [move fun () -> xs]
  let in_tuple = (move fun () -> xs, 1u8)
  let in_option = Some (move fun () -> xs)
  let in_field = Kept { it: move fun () -> xs }
  let in_named = Named { it: move fun () -> xs }
  let mut in_map: Map<u8, () -> &Vector<String>> = Map.new
  in_map.insert 1 (move fun () -> xs)
  let same_map = in_map

  let an_option = [move fun () -> xs.get 0]
  let of_number = [move fun (i: usize) -> xs.get i]
  let a_tuple = [move fun () -> (xs, 1u8)]
  let a_result = [move fun () -> if xs.is_empty then Err "none" else Ok xs]
  let of_a_borrow = [move fun (x: &String) -> if xs.is_empty then x else x]
  let owned = [move fun () -> xs.len]
  let alone = move fun () -> (xs, xs.get 0)

  let first = &in_list[0]
  print "#{(first ()).len} #{(in_tuple.0 ()).len} #{in_option.is_some} #{(in_field.it ()).len}"
  print "#{(in_named.it ()).len} #{same_map.len} #{(an_option[0] ()).is_some} #{(of_number[0] 1).is_some}"
  print "#{(a_tuple[0] ()).1} #{(a_result[0] ()).is_ok} #{of_a_borrow[0] xs[0]} #{owned[0] ()} #{(alone ()).0.len}"

let main () = all_of ["a", "b"]
"##;
    let shown = right_hinted("hints-stored", source);
    let dir = workspace("hover-stored");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, source);

    for (name, ty, has_hint) in [
        ("in_list", "Vector<() -> &Vector<String>>", true),
        ("in_tuple", "(() -> &Vector<String>, u8)", true),
        ("in_option", "(() -> &Vector<String>)?", true),
        ("in_field", "Kept<() -> &Vector<String>>", false),
        ("in_named", "Named", false),
        ("same_map", "Map<u8, () -> &Vector<String>>", false),
        ("an_option", "Vector<() -> &String?>", true),
        ("of_number", "Vector<usize -> &String?>", true),
        ("a_tuple", "Vector<() -> (&Vector<String>, u8)>", true),
        ("a_result", "Vector<() -> Result<&Vector<String>, String>>", true),
        ("of_a_borrow", "Vector<&String -> &String>", false),
        ("owned", "Vector<() -> usize>", true),
        ("alone", "() -> (&Vector<String>, &String?)", true),
    ] {
        let hint = if has_hint { format!("  let {name}: {ty} =") } else { format!("  let {name} =") };
        assert!(shown.contains(&hint), "{hint}\n{shown}");
        let line = source.lines().position(|l| l.starts_with(&format!("  let {name} ="))).unwrap();
        let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, line as i64, 7)));
        assert!(hover.contains(&format!(": {ty}\\n")), "{name}: {hover}");
    }

    // The field itself, as it is written.
    let line = source.lines().position(|l| l.contains("in_named.it ()")).unwrap();
    let column = source.lines().nth(line).unwrap().find(".it").unwrap() + 1;
    let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, line as i64, column as i64)));
    assert!(hover.contains("it: () -> &Vector<String>"), "{hover}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_lazy_chain_has_a_hover_and_a_hint() {
    let source = r##"let longest (words: Lazy<&String>) : Lazy<&String> = words.filter fun w -> w.len > 1

let main () =
  let words = ["a", "bcd"]
  let long = longest words.lazy
  let sizes = words.lazy.map .len
  let total = sizes.sum
  print "#{long.count} #{total}"
"##;
    let shown = right_hinted("hints-lazy", source);
    assert!(shown.contains("let longest (words: Lazy<&String>) : Lazy<&String> = words"), "{shown}");
    assert!(shown.contains("  let long: Lazy<&String> = longest"), "{shown}");
    assert!(shown.contains("  let sizes: Lazy<usize> = words"), "{shown}");
    assert!(shown.contains("  let total: usize = sizes"), "{shown}");

    let dir = workspace("hover-lazy");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, source);

    for (line, ty) in [(4, "long: Lazy<&String>"), (5, "sizes: Lazy<usize>")] {
        let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, line, 7)));
        assert!(hover.contains(&format!("let {ty}\\n")), "{hover}");
        assert!(hover.contains("its steps run once"), "{hover}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn hints_are_for_the_asked_lines_and_follow_edits() {
    let dir = workspace("hints-edits");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "\
let tag ~(mark = \"é😀\") n = \"#{mark}#{n * 2}\"

let main () =
  let size = \"abc\".len
  let more = tag size
  print more
";
    let expected = "\
let tag ~(mark: String = \"é😀\") (n: usize) : String = \"#{mark}#{n * 2}\"

let main () =
  let size: usize = \"abc\".len
  let more: String = tag size
  print more
";
    c.did_open(&uri, 1, source);
    assert_eq!(hinted(&mut c, &uri, source, 0..100), expected.replace("mark: String", "mark: &String"));
    assert_eq!(hinted(&mut c, &uri, source, 4..5), source.replace("let more =", "let more: String ="));
    assert_eq!(hinted(&mut c, &uri, source, 5..6), source);

    c.did_change_range(&uri, 2, 3, 13, 3, 13, "u8.truncate_from ");
    let edit = |text: &str| text.replace("\"abc\"", "u8.truncate_from \"abc\"").replace("usize", "u8");
    let expected = edit(expected).replace("mark: String", "mark: &String");
    assert_eq!(hinted(&mut c, &uri, &edit(source), 0..100), expected);
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// What borrows is only known once the types are right, and a hint never guesses.
#[test]
fn hints_in_a_program_with_errors_are_only_what_is_known() {
    let source = r##"struct Item
  price: u32

let total items = items.map .price |> .sum

let cut x =
  let a = "one".len
  let b = a +

let main () =
  let items = [Item { price: 3 }]
  let sum = total items
  let first = items.first
  let nothing = None
  print sum
"##;
    let expected = source
        .replace("let total items =", "let total items : u32 =")
        .replace("let a =", "let a: usize =")
        .replace("let sum =", "let sum: u32 =");
    assert_eq!(open_hinted("hints-syntax-error", source), expected);

    // The same with an error in the types.
    let source = source.replace("let b = a +", "a + \"two\"");
    let shown = open_hinted("hints-type-error", &source);
    assert!(shown.contains("let total items : u32 =") && shown.contains("let sum: u32 ="), "{shown}");
    assert!(shown.contains("let first = ") && shown.contains("let nothing = "), "{shown}");

    // Every beginning of a program is one that someone is writing.
    let dir = workspace("hints-half-typed");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "let pick a b =\n  let (x, y) = (a, b.len)\n  if y > 2 then x else 7\n\nlet main () =\n  let n = pick 1 \"é\"\n  print n\n";
    c.did_open(&uri, 1, "");

    for (version, (end, _)) in source.char_indices().enumerate() {
        c.did_change_full(&uri, version as i64 + 2, &source[..end]);
        let shown = hinted(&mut c, &uri, &source[..end], 0..100);

        for unknown in ["_", "{integer}", "{number}", "{error}", ": ?"] {
            assert!(!shown.contains(unknown), "{shown}");
        }
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// What an interface lists has its types there.
#[test]
fn hints_in_a_module_are_for_what_its_interface_leaves_out() {
    let dir = workspace("hints-module");
    let files = [
        ("main.nz", "mod Shapes\n\nlet main () = print (Shapes.double 4)\n"),
        ("shapes.nzi", "val double : u32 -> u32\n"),
        ("shapes.nz", "let double n =\n  let more = twice n\n  more\n\nlet twice n = n * 2\n"),
    ];

    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }

    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("shapes.nz"));
    let source = files[2].1;
    c.did_open(&uri, 1, source);
    let expected = source.replace("let more =", "let more: u32 =").replace("twice n = n", "twice (n: u32) : u32 = n");
    assert_eq!(hinted(&mut c, &uri, source, 0..100), expected);
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Asks for the hints of a program, writes them into it, and gives the errors that has.
fn errors_with_hints(c: &mut Client, uri: &str, source: &str) -> (String, Vec<Json>) {
    c.did_open(uri, 1, source);
    let _ = c.next_diagnostics_for(uri);
    let shown = hinted(c, uri, source, 0..100_000);
    c.did_change_full(uri, 2, &shown);
    let is_error = |d: &Json| d.get("severity").and_then(Json::i64) == Some(1);
    let errors = c.next_diagnostics_for(uri).into_iter().filter(is_error).collect();
    c.notify(
        "textDocument/didClose",
        Json::Object(vec![("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.into()))]))]),
    );
    (shown, errors)
}

/// A hint reads as if it were written there, so a program with all of them is one too.
#[test]
fn programs_are_still_right_with_their_hints() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/programs").canonicalize().unwrap();
    let files = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path());
    let files: Vec<PathBuf> = files.filter(|f| f.extension().is_some_and(|e| e == "nz")).collect();
    let dir = workspace("hints-programs");
    let check = |files: &[PathBuf]| {
        let mut c = Client::start(&dir.join("std-cache"));
        c.initialize(false, false);

        for file in files {
            let source = std::fs::read_to_string(file).unwrap();
            let uri = path_to_uri(&dir.join(file.file_name().unwrap()));
            let (shown, errors) = errors_with_hints(&mut c, &uri, &source);
            assert!(errors.is_empty(), "{}: {errors:?}\n{shown}", file.display());
        }

        assert_eq!(c.shutdown_and_exit(), 0);
    };
    std::thread::scope(|s| {
        for part in files.chunks(files.len().div_ceil(4)) {
            s.spawn(move || check(part));
        }
    });
}

/// Opens a program, and gives it with all its hints, which must be right.
fn right_hinted(name: &str, source: &str) -> String {
    let dir = workspace(name);
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let (shown, errors) = errors_with_hints(&mut c, &path_to_uri(&dir.join("main.nz")), source);
    assert!(errors.is_empty(), "{errors:?}\n{shown}");
    assert_eq!(c.shutdown_and_exit(), 0);
    shown
}

/// A `Deref` of a crate runs code, so its place is shown.
#[test]
fn hints_show_where_a_call_looks_inside_a_pointer_of_rust() {
    let source = r##"use Rust.std.rc.Rc
use Rust.std.sync.{Arc, Mutex}

struct Board
  names: Vector<String>

let count (board: &Board) (more: usize) = board.names.len + more
let size (board: &Board) = board.names.len
let add (board: &mut Board) (name: String) = board.names.push name

let main () =
  let shared: Arc<Board> = Arc.new (Board { names: ["Ada"] })
  let around: Rc<Arc<Board>> = Rc.new shared.clone
  let locked: Mutex<Board> = Mutex.new (Board { names: [] })
  let mut board: Rust.std.sync.MutexGuard<Board> = locked.lock.unwrap
  add (&mut board) "Kit"
  print "#{count shared 1} #{size around} #{shared |> size} #{size (Arc.new (Board { names: [] }))}"
"##;
    let shown = open_hinted("hints-behind", source);
    assert!(shown.contains("  add (&mut *board) \"Kit\"\n"), "{shown}");
    let line =
        r##"#{count &*shared 1} #{size &*(*around)} #{&*shared |> size} #{size &*(Arc.new (Board { names: [] }))}"##;
    assert!(shown.contains(line), "{shown}");
}

/// The hint of a value that keeps a `&mut` asks for nothing more than the program has.
#[test]
fn a_hint_for_a_mut_in_a_value_is_right() {
    let source =
        "let main () =\n  let mut name = \"a\"\n  let kept = (&mut name, 1.5)\n  kept.0.push 'b'\n  print name\n";
    let shown = right_hinted("hints-mut", source);
    assert!(shown.contains("let kept: (&mut String, f64) = (&mut name, 1.5)"), "{shown}");
}

#[test]
fn hints_put_types_in_parentheses_where_they_need_them() {
    let source = r##"let async one () : u32 = 1

let async main () =
  let apply = fun (f: &String -> usize) -> f "hi"
  let measure = fun (s: &String) -> s.len
  let add = fun (n: u32) -> (move fun (m: u32) -> n + m)
  let later = Some one
  let lent = &later
  let first = &one
  _ = add 1
  print "#{apply measure} #{lent.is_some}"
"##;
    let expected = source
        .replace("let apply =", "let apply: (&String -> usize) -> usize =")
        .replace("let measure =", "let measure: &String -> usize =")
        .replace("let add =", "let add: u32 -> (u32 -> u32) =")
        .replace("let later =", "let later: (async u32)? =")
        .replace("let lent =", "let lent: &((async u32)?) =")
        .replace("let first =", "let first: &(async u32) =");
    assert_eq!(right_hinted("hints-parentheses", source), expected);
}

#[test]
fn hover_puts_types_in_parentheses_where_they_need_them() {
    let dir = workspace("hover-parentheses");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = r##"let pick (f: (&String -> usize) -> usize) = fun (n: u32) -> n

let main () =
  let apply: (&String -> usize) -> usize = fun f -> f "hi"
  let maybe: (&String -> usize)? = None
  let lent: &(&String -> usize) = &(fun s -> s.len)
  let g = fun (s: &String) -> s.len
  let h = g
  print "#{h "a"} #{maybe.is_some} #{lent "a"} #{pick apply 1}"
"##;
    c.did_open(&uri, 1, source);
    let types = [
        (0, "val pick : ((&String -> usize) -> usize) -> (u32 -> u32)"),
        (3, "let apply: (&String -> usize) -> usize"),
        (4, "let maybe: (&String -> usize)?"),
        (5, "let lent: &(&String -> usize)"),
        (6, "let g: &String -> usize"),
        (7, "let h: &String -> usize"),
    ];

    for (line, shown) in types {
        let answer = c.call("textDocument/hover", td_pos(&uri, line, if line == 0 { 4 } else { 6 }));
        let hover = answer.get("result").unwrap().get("contents").unwrap().get("value").unwrap().str().unwrap();
        assert_eq!(hover, format!("```nozomi\n{shown}\n```"));
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Nothing says what a function borrows once it isn't the `fun` itself.
#[test]
fn hints_leave_out_functions_that_may_borrow() {
    let source = r##"struct Tool
  run: &String -> usize

struct Person
  name: String

let pick () = fun (s: &String) -> s.len

let count tools =
  for tool in tools
    print (tool "a")

let measured f = f (fun (s: &String) -> s.len)

let peek (n: &u32) = n + 1
let next (n: usize) = n + 1

let main () =
  let g = fun (s: &String) -> s.len
  let h = g
  let change = fun (n: &mut u32) ->
    n += 1
  let change_it = change
  let use_it = fun f -> f g
  let peeks = [peek]
  let peeked = Some (fun (n: &u32) -> n + 1)
  let steps = [next, (fun x -> x + 1)]
  let last = next
  let k = if "a".is_empty then g else (fun (s: &String) -> s.len + 1)
  let tool = Tool { run: fun s -> s.len }
  let run = &tool.run
  let picked = pick
  let shout = fun (p: &Person) -> p.name.upper
  let double = fun x -> x * 2
  let twice = double
  let ada = Person { name: "Ada" }
  let mut n: u32 = 1
  change_it &mut n
  print "#{n} #{use_it (fun (f: &String -> usize) -> f "a")} #{measured (fun (f: &String -> usize) -> f "a")}"
  count [fun (s: &String) -> s.len]
  print "#{peeks.len} #{peeked.is_some} #{steps.len} #{last 1}"
  print "#{h "a"} #{k "a"} #{run "a"} #{picked "a"} #{shout ada} #{twice (ada.name.len)}"
"##;
    let expected = source
        .replace("let count tools =", "let count tools : () =")
        .replace("let measured f =", "let measured<A> f : A =")
        .replace("let peek (n: &u32) =", "let peek (n: &u32) : u32 =")
        .replace("let next (n: usize) =", "let next (n: usize) : usize =")
        .replace("let steps =", "let steps: Vector<usize -> usize> =")
        .replace("let last =", "let last: usize -> usize =")
        .replace("let pick () =", "let pick () : &String -> usize =")
        .replace("let g =", "let g: &String -> usize =")
        .replace("let change =", "let change: &mut u32 -> () =")
        .replace("let shout =", "let shout: &Person -> String =")
        .replace("let double =", "let double: usize -> usize =");
    assert_eq!(right_hinted("hints-functions", source), expected);
}

/// `let r = &n` is a `&u32`, which only a program without errors knows.
#[test]
fn hints_in_a_program_with_errors_have_no_lost_borrow() {
    let source = r##"struct Place
  at: &mut u32

let first_of (xs: &mut Vector<u32>) : &mut u32 = &mut xs[0]

let change (xs: &mut Vector<u32>) =
  let first = first_of xs
  let either = if xs.is_empty then first_of xs else first_of xs
  first += 1

let main () =
  let n: u32 = 5
  let one = &n
  let both = (&n, &n)
  let (a, b) = both
  let more = n + 1
  let size = "abc".len
  let bad = 1 + "oops"
  print one
"##;
    let expected = source
        .replace("(xs: &mut Vector<u32>) =", "(xs: &mut Vector<u32>) : () =")
        .replace("let more =", "let more: u32 =")
        .replace("let size =", "let size: usize =");
    assert_eq!(open_hinted("hints-lost-borrow", source), expected);
}

#[test]
fn hints_fit_every_way_to_write_a_parameter() {
    let source = r##"let push x = x.push '!'
let size x = x.len
let sum ( x ) (y  ) (  z) = x + y + z + "a".len
let pair ( (a, b) ) ( /* c */ c /* d */ ) = a + b + c + "a".len
let part ( x ) (y) = x.len + y.len
let label ~a ~( b ) ~( c = 2 ) ( ~d = 3 ) : u32 = a + b + c + d

let main () =
  let mut s = "a"
  push &mut s
  print (size s + sum 1 2 3 + pair (1, 2) 3 + part s s)
  print (label ~a:1 ~b:2)
"##;
    let expected = r##"let push (x: &mut String) : () = x.push '!'
let size (x: &String) : usize = x.len
let sum ( x: usize ) (y: usize  ) (  z: usize) : usize = x + y + z + "a".len
let pair ( (a, b): (usize, usize) ) ( /* c */ c: usize /* d */ ) : usize = a + b + c + "a".len
let part ( x: &String ) (y: &String) : usize = x.len + y.len
let label ~(a: u32) ~( b: u32 ) ~( c: u32 = 2 ) ( ~d: u32 = 3 ) : u32 = a + b + c + d

let main () =
  let mut s = "a"
  push &mut s
  print (size s + sum 1 2 3 + pair (1, 2) 3 + part s s)
  print (label ~a:1 ~b:2)
"##;
    assert_eq!(right_hinted("hints-parameters", source), expected);
}

#[test]
fn no_hints_for_a_range_that_ends_before_it_starts() {
    let dir = workspace("hints-backwards");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, "let main () =\n  let size = \"abc\".len\n  print size\n");

    for (range, count) in [(lsp_range(1, 10, 1, 10), 1), (lsp_range(1, 10, 0, 0), 0), (lsp_range(1, 10, 1, 9), 0)] {
        let document = Json::Object(vec![("uri".into(), Json::Str(uri.clone()))]);
        let params = Json::Object(vec![("textDocument".into(), document), ("range".into(), range)]);
        let answer = c.call("textDocument/inlayHint", params);
        assert_eq!(answer.get("result").unwrap().items().len(), count, "{answer:?}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The outline of a file, a line for each name. It checks what an editor insists on.
fn outline(c: &mut Client, uri: &str, text: &str) -> String {
    c.did_open(uri, 1, text);
    let document = Json::Object(vec![("uri".into(), Json::Str(uri.into()))]);
    let answer = c.call("textDocument/documentSymbol", Json::Object(vec![("textDocument".into(), document)]));
    let mut shown = String::new();
    let symbols = answer.get("result").unwrap_or_else(|| panic!("{answer:?}")).items();
    outline_part(symbols, text, 0..text.len(), 0, &mut shown);
    shown
}

fn outline_part(symbols: &[Json], text: &str, around: std::ops::Range<usize>, depth: usize, shown: &mut String) {
    let place = |at: &Json| utf16_offset(text, at.get("line").unwrap(), at.get("character").unwrap());
    let span = |range: &Json| place(range.get("start").unwrap())..place(range.get("end").unwrap());
    let mut last = around.start;

    for s in symbols {
        let name = s.get("name").and_then(Json::str).unwrap();
        let (range, selected) = (span(s.get("range").unwrap()), span(s.get("selectionRange").unwrap()));
        assert!(!name.trim().is_empty(), "VS Code refuses a symbol without a name");
        assert!(last <= range.start && range.end <= around.end, "`{name}` is outside of what it is in");
        assert!(range.start <= selected.start && selected.end <= range.end, "`{name}`: {range:?} {selected:?}");
        let written: Vec<&str> = text[selected].split_whitespace().collect();
        assert_eq!(written.join(" "), name, "the place of the name");
        last = range.end;

        let kind = match s.get("kind").and_then(Json::i64).unwrap() {
            6 => "method",
            8 => "field",
            10 => "enum",
            11 => "trait",
            12 => "function",
            14 => "const",
            19 => "impl",
            22 => "variant",
            23 => "type",
            other => panic!("the kind {other} of `{name}`"),
        };
        *shown += &format!("{}{kind} {name}\n", "  ".repeat(depth));
        outline_part(s.get("children").map(Json::items).unwrap_or_default(), text, range, depth + 1, shown);
    }
}

fn utf16_offset(text: &str, line: &Json, character: &Json) -> usize {
    let (line, character) = (line.usize().unwrap(), character.usize().unwrap());
    let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
    let mut units = 0;

    for (i, c) in text[start..].char_indices() {
        if units >= character {
            return start + i;
        }

        units += c.len_utf16();
    }

    text.len()
}

#[test]
fn outline_has_the_items_of_a_file_and_what_is_in_them() {
    let dir = workspace("outline");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let source = r##"#!/usr/bin/env -S nozomi run
use Nozomi.Heap

/* 😀 */ const LIMIT: u32 = 10

/// How it is.
#[expect(unused)]
enum Status deriving Clone
  | Waiting
  /// é😀
  | Left u32
  | Box { width: f64, height: f64 }

struct Pair<T>
  /// The first.
  first: T
  second: Vector<(String, T)>

type Row = Vector<u32>
type UserId = distinct u64

trait Named: Shape
  type Item: Eq
  val name : &self -> String
  default val shout : &self -> String
  let shout &self = self.name.upper

impl<T: Clone>  Named for Pair<T>
  type Item = u32
  let name &self = "😀"

impl Pair<T>
  /// Makes one.
  let make (first: T) = Self { first, second: [] }

  unsafe let peek &mut self =
    let inner a = a
    inner 1

let rec even n = n == 0 || odd (n - 1)
and odd n = n != 0 && even (n - 1)

let async main () =
  let total = 3
  let local x = x
  print (local total)
"##;
    let expected = "\
const LIMIT
enum Status
  variant Waiting
  variant Left
  variant Box
type Pair
  field first
  field second
type Row
type UserId
trait Named
  type Item
  method name
  method shout
  method shout
impl impl<T: Clone> Named for Pair<T>
  type Item
  method name
impl impl Pair<T>
  method make
  method peek
function even
function odd
function main
";
    let uri = path_to_uri(&dir.join("main.nz"));
    assert_eq!(outline(&mut c, &uri, source), expected);

    let interface = "/// Twice.\nval double : u32 -> u32\npackage val half : u32 -> u32\n\nstruct Square\n\nimpl Square\n  val side : &self -> u32\n";
    let expected = "function double\nfunction half\ntype Square\nimpl impl Square\n  method side\n";
    let uri = path_to_uri(&dir.join("shapes.nzi"));
    assert_eq!(outline(&mut c, &uri, interface), expected);
    assert_eq!(outline(&mut c, &path_to_uri(&dir.join("empty.nz")), ""), "");

    // A part of the library, which is only on the disk.
    let library = dir.join("std-cache");
    let version = std::fs::read_dir(library).unwrap().next().unwrap().unwrap().path();
    let deque = version.join("std/deque.nzi");
    let shown = outline(&mut c, &path_to_uri(&deque), &std::fs::read_to_string(&deque).unwrap());
    assert!(shown.contains("impl impl Deque<T>\n  method new\n"), "{shown}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The comment above a function is part of it, for breadcrumbs.
#[test]
fn outline_ranges_have_the_doc_comment_and_all_of_the_body() {
    let dir = workspace("outline-ranges");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "// A file.\n\n/// Doc.\n#[test]\nunsafe let f x =\n  g x\n\n// Not f.\nlet g x = \"😀\"\n";
    outline(&mut c, &uri, source);
    let document = Json::Object(vec![("uri".into(), Json::Str(uri))]);
    let answer = c.call("textDocument/documentSymbol", Json::Object(vec![("textDocument".into(), document)]));
    let ranges: Vec<_> = answer.get("result").unwrap().items().iter().map(|s| s.get("range").unwrap()).collect();
    assert_eq!(ranges, [&lsp_range(2, 0, 5, 5), &lsp_range(8, 0, 8, 14)]);
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn outline_stays_while_a_file_is_broken() {
    let dir = workspace("outline-broken");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "struct Order\n  id:\n  name: String\n\nstruct\n\nimpl Order\n  let cost &self = self.add (\n\n  let more\n\nlet main () = greet (1 +\n\nlet last x = x\n";
    let shown = outline(&mut c, &uri, source);

    for line in ["type Order\n  field id\n  field name\n", "impl impl Order\n  method cost\n", "function main\n"] {
        assert!(shown.contains(line), "{shown}");
    }

    // Every beginning of a program is one that someone is writing.
    let source = "/// é😀\nenum A\n  | B { x: u32 }\n\nimpl Show for A\n  let show &self = \"#{1}\"\n\nlet rec f x = 1\nand g y = f (2)\nconst C = 1\n";

    for (end, _) in source.char_indices() {
        outline(&mut c, &uri, &source[..end]);
        outline(&mut c, &uri, &source[end..]);
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// A server for an editor that can show a part of a label.
fn start_with_offsets(dir: &Path) -> Client {
    let mut c = Client::start(&dir.join("std-cache"));
    let caps = r#"{"capabilities":{"textDocument":{"signatureHelp":{"signatureInformation":{"parameterInformation":{"labelOffsetSupport":true}}}}}}"#;
    c.call("initialize", json::parse(caps).unwrap());
    c.notify("initialized", Json::Object(vec![]));
    c
}

/// The function that is called at the mark, with `[…]` around the parameter that is next.
fn signature(c: &mut Client, dir: &Path, source: &str) -> String {
    let (text, line, column) = marked(source);
    let uri = path_to_uri(&dir.join(format!("signature{}.nz", c.next_id)));
    c.did_open(&uri, 1, &text);
    shown_signature(&c.call("textDocument/signatureHelp", td_pos(&uri, line, column)))
}

fn shown_signature(answer: &Json) -> String {
    let result = answer.get("result").unwrap_or_else(|| panic!("{answer:?}"));

    if result == &Json::Null {
        return "nothing".into();
    }

    let [signature] = result.get("signatures").unwrap().items() else { panic!("{result:?}") };
    let label = signature.get("label").and_then(Json::str).unwrap();
    let active = result.get("activeParameter").and_then(Json::usize).unwrap();
    let Some(parameter) = signature.get("parameters").unwrap().items().get(active) else { return label.into() };
    let [start, end] = parameter.get("label").unwrap().items() else { panic!("{parameter:?}") };
    let units: Vec<u16> = label.encode_utf16().collect();
    let part = |r: std::ops::Range<usize>| String::from_utf16(&units[r]).unwrap();
    let (start, end) = (start.usize().unwrap(), end.usize().unwrap());
    format!("{}[{}]{}", part(0..start), part(start..end), part(end..units.len()))
}

const CALLS: &str = r##"/// Greets someone.
let greet (name: &String) ~(greeting = "Hello😀") ~(loud = false) =
  if loud then "#{greeting} #{name}!" else "#{greeting} #{name}"

let area (width: u32) (height: u32) = width * height

let apply (f: u32 -> u32) (n: u32) = f n

enum Shape
  | Circle f64
  | Rect f64 f64
  | Point

trait Named
  /// What it is called.
  val called : &self -> u32 -> String

struct Item
  price: u32
  tags: Vector<String>
  run: u32 -> bool -> u32

impl Item
  /// What some of them cost.
  let cost &self times ~(off = 0) = self.price * times - off
  let first &self (n: u32) = LINE

impl Named for Item
  let called &self times = "#{self.price * times}"

let show<T: Named> (it: &T) = it.called 1

let use_all (item: &Item) (items: &Vector<u32>) (step: u32 -> u32) =
  let area2 a b = area a b + step a
  BODY

let main () = print (Fs.exists "x")
"##;

/// The line at the mark, inside a function that has names of every kind.
fn signature_in(c: &mut Client, dir: &Path, line: &str) -> String {
    let source = match line.strip_prefix("self:") {
        Some(line) => CALLS.replace("LINE", line).replace("BODY", "0"),
        None => CALLS.replace("LINE", "n").replace("BODY", line),
    };
    signature(c, dir, &source)
}

const GREET: &str = "val greet : [&String] -> ~greeting:&String = \"Hello😀\" -> ~loud:bool = false -> String";
const AREA: &str = "val area : [u32] -> u32 -> u32";
const AREA_2: &str = "val area : u32 -> [u32] -> u32";
const COST: &str = "val cost : &self { price } -> [u32] -> ~off:u32 = 0 -> u32";

fn check_signatures(name: &str, cases: &[(&str, &str)]) {
    let dir = workspace(name);
    let mut c = start_with_offsets(&dir);
    let mut wrong = String::new();

    for (line, expected) in cases {
        // What is borrowed is only known in a program without errors.
        let same = |text: &str| text.replace('&', "").replace("self { price }", "self");
        let shown = signature_in(&mut c, &dir, line);

        if same(&shown) != same(expected) {
            wrong += &format!("{line:?}\n  expected {expected}\n  found    {shown}\n");
        }
    }

    assert!(wrong.is_empty(), "\n{wrong}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn signature_help_marks_the_parameter_that_is_next() {
    let greeting = GREET
        .replace("[&String]", "&String")
        .replace("~greeting:&String = \"Hello😀\"", "[~greeting:&String = \"Hello😀\"]");
    let loud = GREET.replace("[&String]", "&String").replace("~loud:bool = false", "[~loud:bool = false]");
    let unknown = GREET.replace("[&String]", "&String");
    let off = "val cost : &self { price } -> u32 -> [~off:u32 = 0] -> u32";

    check_signatures(
        "signature",
        &[
            ("greet ‸", GREET),
            ("let text = greet ‸", GREET),
            ("greet‸", "nothing"),
            ("gre‸et \"Ada\"", "nothing"),
            ("greet \"A‸da\"", GREET),
            ("greet \"Ada\"‸", GREET),
            ("greet ‸\"Ada\"", GREET),
            ("greet \"Ada\" ‸", &greeting),
            ("greet \"Ada\" ~‸", &greeting),
            ("greet \"Ada\" ~lo‸", &loud),
            ("greet \"Ada\" ~loud:‸", &loud),
            ("greet \"Ada\" ~loud:tr‸ue", &loud),
            ("greet \"Ada\" ~loud:true ‸", &greeting),
            ("greet \"Ada\" ~loud:true ~‸", &greeting),
            ("greet \"Ada\" ~‸ ~loud:true", &greeting),
            ("greet \"Ada\" ‸ ~greeting:\"Hi\"", &loud),
            ("greet ~loud:true ‸", GREET),
            ("greet ~loud:true \"A‸da\"", GREET),
            ("greet \"Ada\" ~wrong‸", &unknown),
            ("greet \"Ada\" ~greeting:\"Hi\" ~loud:true ‸", "nothing"),
            ("area 1 ‸", AREA_2),
            ("area 1 ‸2", AREA_2),
            ("area 1 2‸", AREA_2),
            ("area 1 2 ‸", "nothing"),
            ("area 1 2 3‸", "val area : u32 -> u32 -> u32"),
            // In and around other calls.
            ("print (area 1 ‸)", AREA_2),
            ("area (item.cost 2) ‸", AREA_2),
            ("area (item.cost ‸) 3", COST),
            ("area (item.cost 2‸) 3", COST),
            ("area (item.cost 2 ~off:1 ‸) 3", AREA),
            ("area (1 + ‸", AREA),
            ("area (area 1 2 ‸", AREA),
            ("area (item.cost 2)‸", AREA),
            ("area 1 (item.cost 2) + 1 ‸", "nothing"),
            ("area 1 2 + area ‸", AREA),
            ("apply step ‸", "val apply : (u32 -> u32) -> [u32] -> u32"),
            // Methods, and what comes from the left.
            ("item.cost ‸", COST),
            ("item.cost 2 ~‸", off),
            ("items.fold 0 ‸", "val fold : &self -> A -> [(A -> T -> A)] -> A"),
            ("Item.cost item ‸", COST),
            ("String.repeat ‸", "val repeat : [String] -> usize -> String"),
            ("area 1 (area ‸ 2)", AREA),
            ("let i = Item { price: area 1 ‸, tags: [] }", AREA_2),
            ("assert area 1 ‸ == 3", AREA_2),
            ("area 1 /* c */ ‸", AREA_2),
            ("area 1 /* c ‸ */", "nothing"),
            ("item.called ‸", "val called : &self -> [u32] -> String"),
            ("1 |> area ‸", AREA_2),
            ("1 |> area 2 ‸", "nothing"),
            ("1\n    |> area ‸", AREA_2),
            ("item.price |> area (item.cost 1 ‸)", off),
            ("items |> .fold ‸", "val fold : &self -> [A] -> (A -> T -> A) -> A"),
            ("items.map step |> .fold 0 ‸", "val fold : &self -> A -> [(A -> T -> A)] -> A"),
            ("items\n    .map step\n    .fold 0 ‸", "val fold : &self -> A -> [(A -> T -> A)] -> A"),
            // A closure.
            ("items.map fun n -> n ‸", "val map : &self -> [(T -> U)] -> Vector<U>"),
            ("items.map fun n -> area n ‸", AREA_2),
            ("items.map (fun n -> area n 1) ‸", "nothing"),
            ("items.map fun n ->\n    let a = 1\n    a ‸", "nothing"),
            // An argument that is borrowed.
            ("greet & ‸", GREET),
            ("apply &mut ‸", "val apply : [(u32 -> u32)] -> u32 -> u32"),
            ("apply step &mut ‸", "val apply : (u32 -> u32) -> [u32] -> u32"),
            // Several lines.
            ("area\n    1\n    ‸", AREA_2),
            ("area\n    1\n    2‸", AREA_2),
            ("area 1\n  ‸", "nothing"),
            ("area 1\n  let b = 1‸", "nothing"),
            ("area 1 // 2 ‸", "nothing"),
            // What isn't a function of the program by its name.
            ("step ‸", "let step: [u32] -> u32"),
            ("area2 1 ‸", "val area2 : u32 -> [u32] -> u32"),
            ("item.run 1 ‸", "run: u32 -> [bool] -> u32"),
            ("Shape.Rect 1.0 ‸", "Shape.Rect f64 [f64]"),
            ("let s: Shape = .Rect ‸", "Shape.Rect [f64] f64"),
            ("Fs.write \"a\" ‸", "val write<T: Display> : &String -> [&T] -> Result<(), Io.Error>"),
            ("print \"a #{area 1 ‸} b\"", AREA_2),
            ("greet \"#{item.price ‸}\"", GREET),
            ("greet \"a b ‸\"", GREET),
        ],
    );
}

#[test]
fn signature_help_works_where_the_line_is_no_program_yet() {
    let tags = "val contains : &self -> [T] -> bool";

    check_signatures(
        "signature-broken",
        &[
            ("greet (‸", GREET),
            ("greet(‸", GREET),
            ("area(1, ‸", AREA_2),
            ("area(1, ‸)", AREA_2),
            ("print (area 1 ‸", AREA_2),
            ("item.cost (‸", COST),
            ("item.cost 2 ~off:‸", "val cost : &self -> u32 -> [~off:u32 = 0] -> u32"),
            ("if item.cost ‸", COST),
            ("if item.tags.contains ‸", tags),
            ("match item.tags.contains ‸", tags),
            ("for t in item.tags.first.unwrap.contains ‸", "val contains : &self -> [String] -> bool"),
            ("while Item.cost ‸", "val cost : [&self] -> u32 -> ~off:u32 = 0 -> u32"),
            ("if step ‸", "let step: [u32] -> u32"),
            ("if area2 1 ‸", "val area2 : u32 -> [u32] -> u32"),
            ("if Fs.write ‸", "val write<T: Display> : [&String] -> &T -> Result<(), Io.Error>"),
            ("let area = 5\n  if area ‸", "nothing"),
            ("print \"#{area 1 ‸", AREA_2),
            ("greet \"Ada ‸", GREET),
            ("[area 1, area ‸", AREA),
            ("self:self.cost ‸", COST),
            ("self:self.cost (‸", COST),
            ("self:area n (‸", AREA_2),
            // Not in a call.
            ("‸", "nothing"),
            ("let area ‸", "nothing"),
            ("let x: area ‸", "nothing"),
            ("missing ‸", "nothing"),
            ("item.missing (‸", "nothing"),
            ("5 ‸", "nothing"),
            ("if item.price ‸", "nothing"),
            ("match item with\n    | .Rect ‸", "nothing"),
        ],
    );
}

#[test]
fn signature_help_has_the_doc_comment_and_a_label_for_every_editor() {
    let dir = workspace("signature-doc");
    std::fs::write(dir.join("shapes.nz"), "let scale (n: u32) ~by = n * by\n").unwrap();
    std::fs::write(dir.join("shapes.nzi"), "/// Makes it bigger.\nval scale : u32 -> ~by:u32 -> u32\n").unwrap();
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "mod Shapes\n\nlet main () = print (Shapes.scale 2 ~by:3)\n";
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    c.did_open(&uri, 1, source);

    // Without the capability, a parameter is a part of the label.
    let answer = c.call("textDocument/signatureHelp", td_pos(&uri, 2, 38));
    let result = answer.get("result").unwrap();
    let signature = &result.get("signatures").unwrap().items()[0];
    assert_eq!(signature.get("label").and_then(Json::str), Some("val scale : u32 -> ~by:u32 -> u32"));
    let doc = signature.get("documentation").unwrap().get("value").and_then(Json::str);
    assert_eq!(doc, Some("Makes it bigger."));
    let labels = signature.get("parameters").unwrap().items().iter().map(|p| p.get("label").unwrap().str().unwrap());
    assert_eq!(labels.collect::<Vec<_>>(), ["u32", "~by:u32"]);
    assert_eq!(result.get("activeParameter").and_then(Json::usize), Some(1));

    // What was typed since the last answer counts.
    c.did_change_range(&uri, 2, 2, 35, 2, 41, "");
    let answer = c.call("textDocument/signatureHelp", td_pos(&uri, 2, 35));
    assert_eq!(answer.get("result").unwrap().get("activeParameter").and_then(Json::usize), Some(0));
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Functions of Rust have no place of their own in the program, so a type is easy to mix up.
#[test]
fn hover_and_signature_help_know_functions_of_rust() {
    let dir = workspace("signature-rust");
    let mut c = start_with_offsets(&dir);
    let source = "use Rust.std.time.Duration\n\nlet main () =\n  let d = Duration.from_secs 5\n  let e = d.checked_add d\n  print \"#{d.as_secs} #{e.is_some}\"\n";
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, source);

    for (line, column, expected) in
        [(3, 29, "val from_secs : [u64] -> Duration"), (4, 24, "val checked_add : self -> [Duration] -> Duration?")]
    {
        assert_eq!(shown_signature(&c.call("textDocument/signatureHelp", td_pos(&uri, line, column))), expected);
        let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, line, column - 2)));
        assert!(hover.contains(&expected.replace(['[', ']'], "")), "{hover}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Types `line` letter by letter in place of `LINE`, and gives the function that is shown after
/// each letter once.
fn typed(c: &mut Client, uri: &str, source: &str, line: &str) -> Vec<String> {
    let (before, after) = source.split_once("LINE").unwrap();
    let at = before.matches('\n').count() as i64;
    let indent = before.rsplit('\n').next().unwrap().len() as i64;
    let mut shown: Vec<String> = Vec::new();
    c.did_open(uri, 1, &source.replace("LINE", ""));

    for end in (1..=line.len()).filter(|&end| line.is_char_boundary(end)) {
        c.did_change_full(uri, end as i64 + 1, &format!("{before}{}{after}", &line[..end]));
        let column = indent + line[..end].encode_utf16().count() as i64;
        let next = shown_signature(&c.call("textDocument/signatureHelp", td_pos(uri, at, column)));

        if shown.last() != Some(&next) {
            shown.push(next);
        }
    }

    shown
}

/// Half of these letters leave a line that is no program. The help stays all the same.
#[test]
fn signature_help_stays_while_a_line_is_typed() {
    let dir = workspace("signature-typed");
    let mut c = start_with_offsets(&dir);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "let add a ~(b: &String = \"é😀\") = \"#{a}#{b}\"\n\nlet main () =\n  let xs = [\"a\"]\n  LINE\n  print \"x\"\n\nlet last a = a\n";
    let map = "val map : &self -> [(T -> U)] -> Vector<U>";
    let add = "val add<A> : [A] -> ~b:&String = \"é😀\" -> String";
    let label = "val add<A> : A -> [~b:&String = \"é😀\"] -> String";

    let shown = typed(&mut c, &uri, source, "[1, 2].map fun n -> add n ~b:\"x\"");
    assert_eq!(shown, ["nothing", map, add, label]);
    let shown = typed(&mut c, &uri, source, "last (add 1 ~b:\"x\")");
    assert_eq!(shown, ["nothing", "val last<A> : [A] -> A", add, label, "val last<A> : [A] -> A"]);

    // The same place, and another function by now.
    c.did_open(&uri, 1, "let one (a: u32) = a\n\nlet main () = one 1\n");
    c.did_change_full(&uri, 2, "let two (a: u32) = a\n\nlet main () = two (\n");
    let answer = c.call("textDocument/signatureHelp", td_pos(&uri, 2, 19));
    assert_eq!(shown_signature(&answer), "val two : [u32] -> u32");
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Nothing may crash, whatever is on the way to a program.
#[test]
fn signature_help_answers_at_every_place_of_a_half_typed_program() {
    let dir = workspace("signature-everywhere");
    let mut c = start_with_offsets(&dir);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "let add a ~(b = \"é😀\") = \"#{a}#{b}\"\n\nlet main () =\n  let xs = [1, 2].map fun n -> add n ~b:\"x\"\n  print \"#{xs |> .join (add 1)}\" // é\n  { a with b: [add(1, 2), \"\\#{\"] }\n";

    for cut in [source.to_string(), source.replace("let ", ""), source.replace('(', ""), source.replace('"', "")] {
        for (version, (end, _)) in cut.char_indices().enumerate() {
            c.did_open(&uri, version as i64 + 1, &cut[..end]);
            let line = cut[..end].matches('\n').count() as i64;
            let column = cut[..end].rsplit('\n').next().unwrap().encode_utf16().count() as i64;

            for column in [column, column / 2] {
                shown_signature(&c.call("textDocument/signatureHelp", td_pos(&uri, line, column)));
            }
        }
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The editor says that a file changed that isn't open in it.
fn changed_outside(c: &mut Client, path: &Path) {
    let change = Json::Object(vec![("uri".into(), Json::Str(path_to_uri(path))), ("type".into(), Json::Int(2))]);
    let params = Json::Object(vec![("changes".into(), Json::Array(vec![change]))]);
    c.notify("workspace/didChangeWatchedFiles", params);
}

/// It goes away there once the line is right.
#[test]
fn a_wrong_line_of_a_manifest_is_shown_in_it() {
    // Not in our own `target`, where files don't count.
    let dir = for_test("lsp-manifest");
    let (manifest, file) = (dir.join("package.toml"), dir.join("main.nz"));
    std::fs::write(&manifest, "[dependencies]\nshop = \"1\"\n").unwrap();
    let source = "use Rust.std.cmp.max\n\nlet main () = print (max 1 2)\n";
    std::fs::write(&file, source).unwrap();

    let mut c = Client::start(&dir.join("std"));
    c.initialize(false, false);
    c.did_open(&path_to_uri(&file), 1, source);
    let wrong = c.next_diagnostics_for(&path_to_uri(&manifest));
    assert!(wrong.len() == 1 && format!("{wrong:?}").contains("`shop` needs a place"), "{wrong:?}");
    let line = wrong[0].get("range").and_then(|range| range.get("start")?.get("line")?.usize());
    assert_eq!(line, Some(1), "{wrong:?}");

    std::fs::write(&manifest, "[dependencies]\n").unwrap();
    changed_outside(&mut c, &manifest);
    assert!(c.next_diagnostics_for(&path_to_uri(&manifest)).is_empty());
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_change_in_an_own_rust_crate_is_seen() {
    // Not in our own `target`, where files don't count.
    let dir = for_test("lsp-own-crate");
    let krate = dir.join("prices");
    std::fs::create_dir_all(krate.join("src")).unwrap();
    let manifest = "[package]\nname = \"prices\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n";
    std::fs::write(krate.join("Cargo.toml"), manifest).unwrap();
    let library = krate.join("src/lib.rs");
    std::fs::write(&library, "pub fn tea() -> u32 { 5 }\n").unwrap();
    std::fs::write(dir.join("package.toml"), "[rust]\nprices = { path = \"prices\" }\n").unwrap();
    let source = "use Rust.prices.tea\n\nlet main () = print tea\n";
    let file = dir.join("main.nz");
    std::fs::write(&file, source).unwrap();
    let uri = path_to_uri(&file);

    let mut c = Client::start(&dir.join("std"));
    let watches = r#"{"capabilities":{"workspace":{"didChangeWatchedFiles":{"dynamicRegistration":true}}}}"#;
    c.call("initialize", json::parse(watches).unwrap());
    c.notify("initialized", Json::Object(vec![]));
    let asked = read_msg(&mut c.stdout);
    assert_eq!(asked.get("method").and_then(Json::str), Some("client/registerCapability"), "{asked:?}");
    let text = asked.to_json_string();
    assert!(text.contains("workspace/didChangeWatchedFiles") && text.contains("**/*.rs"), "{text}");
    let answer =
        [("jsonrpc", Json::Str("2.0".into())), ("id", asked.get("id").unwrap().clone()), ("result", Json::Null)];
    c.send(&Json::Object(answer.map(|(key, value)| (key.into(), value)).into()));

    c.did_open(&uri, 1, source);
    assert!(c.next_diagnostics_for(&uri).is_empty());
    std::fs::write(&library, "pub fn coffee() -> u32 { 5 }\n").unwrap();
    // What a build writes is no change.
    changed_outside(&mut c, &krate.join("target/debug/build/made.rs"));
    let td = Json::Object(vec![("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.clone()))]))]);
    c.call("textDocument/documentSymbol", td);
    assert!(c.pending_diags.is_empty(), "{:?}", c.pending_diags);
    changed_outside(&mut c, &library);
    let wrong = c.next_diagnostics_for(&uri);
    assert!(wrong.len() == 1 && wrong[0].to_json_string().contains("tea"), "{wrong:?}");
    std::fs::write(&library, "pub fn tea() -> u32 { 6 }\n").unwrap();
    changed_outside(&mut c, &library);
    assert!(c.next_diagnostics_for(&uri).is_empty());
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn completion_leaves_out_what_a_rust_crate_hides() {
    let dir = for_test("lsp-hidden");
    let krate = dir.join("prices");
    std::fs::create_dir_all(krate.join("src")).unwrap();
    let manifest = "[package]\nname = \"prices\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n";
    std::fs::write(krate.join("Cargo.toml"), manifest).unwrap();
    let library = "pub struct Price { pub net: u32, #[doc(hidden)] pub __raw: u32 }
pub fn price() -> Price { Price { net: 5, __raw: 1 } }
#[derive(Clone, Copy)]
pub enum Size { Small, Large, #[doc(hidden)] __Huge }
/// With a tax.
impl Price {
    pub fn of(net: u32) -> Price { Price { net, __raw: 1 } }
    /// What to pay.
    pub fn gross(&self) -> u32 { self.net * 5 / 4 }
    #[doc(hidden)] pub fn raw(&self) -> u32 { self.__raw }
}
";
    std::fs::write(krate.join("src/lib.rs"), library).unwrap();
    std::fs::write(dir.join("package.toml"), "[rust]\nprices = { path = \"prices\" }\n").unwrap();
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uses = "use Rust.prices.Size\nuse Rust.prices.price\n\nlet main () =\n  let tea = price\n";
    let mut at = |line: &str| completions(&mut c, &dir, &format!("{uses}{line}"));
    let fields = format!("{:?}", at("  print tea.‸\n"));
    assert!(fields.contains("net") && !fields.contains("__raw"), "{fields}");

    // The program calls none of them yet.
    assert!(fields.contains("val gross : &self -> u32") && !fields.contains("raw"), "{fields}");
    let made = format!("{:?}", at("  let other = Rust.prices.Price.‸\n"));
    assert!(made.contains("of") && !made.contains("gross"), "{made}");
    let variants = format!("{:?}", at("  let size = Size.‸\n"));
    assert!(variants.contains("Large") && !variants.contains("__Huge"), "{variants}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn methods_of_two_traits_keep_their_name_in_the_editor() {
    let dir = workspace("lsp-two-traits");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let path = dir.join("main.nz");
    let main = "\
struct Kettle
  heat: u32

trait Heat
  /// How hot it is.
  val level : &self -> u32

trait Water
  val level : &self -> String

impl Heat for Kettle
  let level &self = self.heat

impl Water for Kettle
  let level &self = \"full\"

let hot<T: Heat> (x: &T) = x.level

let main () =
  let kettle = Kettle { heat: 90 }
  print (Heat.level kettle)
  print (Water.level kettle)
  print (kettle |> Heat.level)
  print ([kettle].map Heat.level)
";
    std::fs::write(&path, main).unwrap();
    let uri = path_to_uri(&path);
    c.did_open(&uri, 1, main);

    let mut hover = |line: i64, column: i64| {
        let text = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, line, column)));
        assert!(!text.contains("level#"), "{text}");
        text
    };

    // `level` in each line, and then the `Heat` before it.
    for (line, column, shown) in [
        (16, 31, "val level : &self -> u32"),
        (20, 14, "val level : &self -> u32"),
        (21, 15, "-> String"),
        (22, 24, "val level : &self -> u32"),
        (23, 28, "val level : &self -> u32"),
        (20, 10, "trait Heat"),
        (20, 21, "kettle: Kettle"),
    ] {
        let text = hover(line, column);
        assert!(text.contains(shown), "{line}:{column} {text}");
    }

    // Only the method of `Heat` gets another name.
    let changed = |text: &str| {
        let text = text.replacen("val level", "val warmth", 1).replacen("let level", "let warmth", 1);
        text.replace("x.level", "x.warmth").replace("Heat.level", "Heat.warmth")
    };
    let at = main.replacen("(Heat.level kettle)", "(Heat.le‸vel kettle)", 1);
    assert_eq!(rename(&mut c, &[(path.as_path(), at.as_str())], "warmth").unwrap(), [changed(main)]);
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn hover_shows_the_method_of_the_trait_that_the_file_names() {
    let dir = for_test("lsp-same-names");
    let krate = dir.join("cups");
    std::fs::create_dir_all(krate.join("src")).unwrap();
    let manifest = "[package]\nname = \"cups\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n";
    std::fs::write(krate.join("Cargo.toml"), manifest).unwrap();
    let library = "pub struct Cup;
pub trait Heat { fn level(&self) -> u32; }
pub trait Water { fn level(&self) -> bool; }
impl Heat for Cup { fn level(&self) -> u32 { 90 } }
impl Water for Cup { fn level(&self) -> bool { true } }
";
    std::fs::write(krate.join("src/lib.rs"), library).unwrap();
    std::fs::write(dir.join("package.toml"), "[rust]\ncups = { path = \"cups\" }\n").unwrap();
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);

    for (tr, result) in [("Heat", "u32"), ("Water", "bool")] {
        let uri = path_to_uri(&dir.join(format!("{}.nz", tr.to_lowercase())));
        c.did_open(&uri, 1, &format!("use Rust.cups.{{Cup, {tr}}}\n\nlet main () = print Cup.level\n"));
        let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, 2, 25)));
        assert!(hover.contains(&format!("val level : &self -> {result}")), "{tr}: {hover}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn hover_and_hints_show_the_result_of_select() {
    let dir = workspace("select-result");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = r#"let async f () : () = ()

let async main () =
  let x =
    select
      | _ <- f -> "hi"

  print x
"#;
    c.did_open(&uri, 1, source);
    for (line, column) in [(3, 6), (7, 8)] {
        let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, line, column)));
        assert!(hover.contains("x: String"), "{hover}");
    }
    let shown = hinted(&mut c, &uri, source, 0..100);
    assert!(shown.contains("let x: String ="), "{shown}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Arms with the same event wait once, and only the first one is in the tree.
#[test]
fn hover_shows_the_event_of_a_crate_in_each_arm_of_a_select() {
    let dir = workspace("select-crate");
    std::fs::write(dir.join("package.toml"), "[rust]\ntokio = { version = \"1\", features = [\"sync\"] }\n").unwrap();
    let source = "use Rust.tokio.sync.mpsc.UnboundedReceiver

let async serve (jobs: &mut UnboundedReceiver<u32>) =
  select
    | Some job <- jobs.recv when job > 4 -> print job
    | Some job <- jobs.recv -> print (job + 1)
    | None <- jobs.recv -> print \"done\"

let main () = ()
";
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, source);

    for (line, column) in [(4, 24), (5, 24), (6, 20)] {
        let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, line, column)));
        assert!(hover.contains("val recv : &mut self -> async T?"), "{line}: {hover}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The file that "Go to definition" opens for a word, and its line from there on.
fn opened(c: &mut Client, uri: &str, source: &str, line: &str, word: &str) -> Option<(PathBuf, String)> {
    let at = source.find(line).unwrap() + line.find(word).unwrap();
    let (line, column) = (source[..at].matches('\n').count(), source[..at].rsplit('\n').next().unwrap().len());
    let answer = c.call("textDocument/definition", td_pos(uri, line as i64, column as i64));
    let place = answer.get("result")?;
    let file = uri_to_path(place.get("uri")?.str()?);
    let start = place.get("range")?.get("start")?;
    let text = std::fs::read_to_string(&file).unwrap();
    let line = text.lines().nth(start.get("line")?.usize()?).unwrap();
    Some((file, line[start.get("character")?.usize()?..].to_string()))
}

const CUPS: &str = "\
//! [![build](https://a.b/c.svg)](https://a.b)
//!
//! Cups for a shop.

/// A cup of [`Tea`], see [the book](https://a.b/cups).
///
/// It breaks.
#[derive(Debug, Clone)]
pub struct Cup {
    /// How much is in it, in ml.
    pub level: u32,
}

pub struct Tea;

impl Cup {
    /// An empty one.
    /// ```
    /// # use cups::Cup;
    /// let one = Cup::new();
    /// let two = Cup::new();
    /// let three = Cup::new();
    /// let four = Cup::new();
    /// let five = Cup::new();
    /// let six = Cup::new();
    /// ```
    ///
    /// Each has a place.
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Cup { level: 0 }
    }

    /// Fills it up to its line.
    pub fn level(&self) -> u32 {
        self.level
    }
}

/// What can be poured.
pub trait Pour {
    /// Pours *all* of it.
    fn pour(&mut self) -> u32;
}

impl Pour for Cup {
    fn pour(&mut self) -> u32 {
        std::mem::take(&mut self.level)
    }
}

#[derive(Debug)]
pub enum Size {
    /// For an espresso.
    Small,
    Other { ml: u32 },
}

pub mod shelf {
    //! Where they stand.

    pub use crate::hidden::stack;
}

mod hidden {
    /// Puts one on top of another one.
    pub fn stack(all: &[super::Cup]) -> usize {
        all.len()
    }
}
";

#[test]
fn a_name_of_a_crate_leads_to_its_source_and_shows_its_docs() {
    // Not in our own `target`: the docs of a crate are read from there again.
    let dir = for_test("lsp-crate-source");
    let krate = dir.join("cups");
    std::fs::create_dir_all(krate.join("src")).unwrap();
    let manifest = "[package]\nname = \"cups\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n";
    std::fs::write(krate.join("Cargo.toml"), manifest).unwrap();
    std::fs::write(krate.join("src/lib.rs"), CUPS).unwrap();
    std::fs::write(dir.join("package.toml"), "[rust]\ncups = { path = \"cups\" }\n").unwrap();
    let source = "\
use Rust.cups.{Cup, Pour, Size}
use Rust.cups.shelf.stack

let size (size: &Size) : u32 =
  match size with
    | .Small -> 30
    | .Other { ml } -> ml

let main () =
  let mut cup = Cup.new
  cup.level = 3
  print \"#{cup.level} #{stack [cup.clone]}\"
  print \"#{cup.pour} #{size (Size.Other { ml: 5 })}\"
";
    std::fs::write(dir.join("main.nz"), source).unwrap();
    let uri = path_to_uri(&dir.join("main.nz"));
    let mut c = Client::start(&dir.join("std"));
    c.initialize(true, false);
    c.did_open(&uri, 1, source);
    assert_eq!(c.next_diagnostics_for(&uri), vec![]);

    for (line, word, there, about) in [
        ("use Rust.cups.{Cup", "cups", "//! [!", "The Rust crate `cups`.\n\nCups for a shop."),
        ("use Rust.cups.{Cup", "Cup", "Cup {", "A cup of `Tea`, see [the book](https://a.b/cups)."),
        ("Cup.new", "Cup", "Cup {", "A cup of `Tea`, see [the book](https://a.b/cups)."),
        ("Cup.new", "new", "new() -> Self", "An empty one."),
        ("cup.level = 3", "level", "level: u32", "How much is in it, in ml."),
        ("cup.pour", "pour", "pour(&mut self) -> u32 {", "Pours *all* of it."),
        ("use Rust.cups.{Cup, Pour", "Pour", "Pour {", "`Pour` comes from a Rust crate.\n\nWhat can be poured."),
        ("| .Small", "Small", "Small,", "For an espresso."),
        ("Other { ml: 5", "ml", "ml: u32 }", ""),
        ("use Rust.cups.shelf.stack", "shelf", "shelf {", "A module of the Rust crate `cups`.\n\nWhere they stand."),
        ("stack [cup", "stack", "stack(all", "Puts one on top of another one."),
    ] {
        let (file, text) = opened(&mut c, &uri, source, line, word).unwrap_or_else(|| panic!("`{word}` in `{line}`"));
        assert_eq!(file, krate.join("src/lib.rs"), "`{word}` in `{line}`");
        assert!(text.starts_with(there), "`{word}` in `{line}`: {text}");
        let shown = hover_text(&mut c, &uri, source, line, word);
        let said = shown.split_once("\n```").unwrap().1.trim();
        assert_eq!(said, about, "`{word}` in `{line}`");
    }

    // Without the source, the `use` still stands for it.
    std::fs::remove_file(krate.join("src/lib.rs")).unwrap();
    let (file, text) = opened(&mut c, &uri, source, "Cup.new", "Cup").unwrap();
    assert_eq!((file, text.as_str()), (dir.join("main.nz"), "Cup, Pour, Size}"));
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Rust's own library is there if its source is, which Nozomi needs to read it.
#[test]
fn a_name_of_rusts_own_library_leads_to_its_source() {
    let dir = workspace("rust-source");
    let source = "\
use Rust.std.rc.Rc
use Rust.std.collections.VecDeque

let main () =
  let name = Rc.new \"tea\"
  let mut all: VecDeque<u32> = VecDeque.new
  all.push_back 3
  print \"#{Rc.strong_count &name} #{all.iter.count} #{Rust.std.cmp.max 1u32 2}\"
";
    let uri = path_to_uri(&dir.join("main.nz"));
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(true, false);
    c.did_open(&uri, 1, source);
    assert_eq!(c.next_diagnostics_for(&uri), vec![]);

    for (line, word, file, there, about) in [
        ("Rc.new", "Rc", "alloc/src/rc.rs", "Rc<", "A single-threaded reference-counting pointer."),
        ("Rc.new", "new", "alloc/src/rc.rs", "new(value: T)", "Constructs a new `Rc<T>`."),
        ("all.push_back", "push_back", "alloc/src/collections/vec_deque/mod.rs", "push_back(", "Appends an element"),
        ("cmp.max", "max", "core/src/cmp.rs", "max<T", "Compares and returns the maximum of two values."),
    ] {
        let (opened, text) = opened(&mut c, &uri, source, line, word).unwrap();
        assert!(opened.ends_with(Path::new("library").join(file)), "{}", opened.display());
        assert!(text.starts_with(there), "`{word}` in `{line}`: {text}");
        let shown = hover_text(&mut c, &uri, source, line, word);
        assert!(shown.contains(about), "`{word}` in `{line}`: {shown}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_name_of_a_crate_from_crates_io_leads_to_its_source() {
    let dir = workspace("crates-io-source");
    let listed = "[rust]\nregex = \"1\"\ntokio = { version = \"1\", features = [\"sync\"] }\n";
    std::fs::write(dir.join("package.toml"), listed).unwrap();
    let source = "\
use Rust.regex.{Regex, escape}
use Rust.tokio.sync.mpsc.{UnboundedReceiver, unbounded_channel}

let async first (jobs: &mut UnboundedReceiver<u32>) : u32? = await jobs.recv

let async main () =
  let word = Regex.new \"[a-z]+\" |> .unwrap
  print (word.find_iter \"a tea\" |> .count)
  print (escape \"a.b\")
  let (sender, mut jobs) = unbounded_channel
  _ = sender.send 3u32
  print \"#{await first &mut jobs:?}\"
";
    let uri = path_to_uri(&dir.join("main.nz"));
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(true, false);
    c.did_open(&uri, 1, source);
    assert_eq!(c.next_diagnostics_for(&uri), vec![]);

    for (line, word, file, there, about) in [
        ("use Rust.regex.{Regex", "Regex", "src/regex/string.rs", "Regex {", "A compiled regular expression"),
        ("Regex.new", "new", "src/regex/string.rs", "new(re: &str)", "Compiles a regular expression."),
        ("word.find_iter", "find_iter", "src/regex/string.rs", "find_iter<", "Returns an iterator that yields"),
        ("print (escape", "escape", "src/lib.rs", "escape(", "Escapes all regular expression meta characters"),
        ("jobs: &mut Unb", "Unb", "src/sync/mpsc/unbounded.rs", "UnboundedReceiver<T> {", "Receive values from"),
        ("jobs.recv", "recv", "src/sync/mpsc/unbounded.rs", "recv(", "Receives the next value for this receiver."),
        ("= unbounded_channel", "unb", "src/sync/mpsc/unbounded.rs", "unbounded_channel<", "Creates an unbounded"),
    ] {
        let (opened, text) = opened(&mut c, &uri, source, line, word).unwrap();
        assert!(opened.ends_with(file), "{}", opened.display());
        assert!(text.starts_with(there), "`{word}` in `{line}`: {text}");
        let shown = hover_text(&mut c, &uri, source, line, word);
        assert!(shown.contains(about), "`{word}` in `{line}`: {shown}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_name_in_the_example_leads_to_its_crate() {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/shop");
    let shop = for_test("lsp-shop");

    for file in [
        "Cargo.toml",
        "crates/orders/Cargo.toml",
        "crates/orders/src/lib.rs",
        "report/package.toml",
        "report/package.lock",
        "report/src/main.nz",
    ] {
        std::fs::create_dir_all(shop.join(file).parent().unwrap()).unwrap();
        std::fs::copy(from.join(file), shop.join(file)).unwrap();
    }

    let main = shop.join("report/src/main.nz");
    let source = std::fs::read_to_string(&main).unwrap().replace("{Status", "{Order, Status");
    let source = source.replace("order.status == .Open", "is_open order");
    let source = source + "\nlet is_open (order: &Order) = order.status == .Open\n";
    let uri = path_to_uri(&main);
    let mut c = Client::start(&shop.join("std"));
    c.initialize(true, false);
    c.did_open(&uri, 1, &source);
    assert_eq!(c.next_diagnostics_for(&uri), vec![]);

    for (line, word, there) in [
        ("order: &Order", "Order", "Order {"),
        ("use Rust.orders.{Order, Status", "Status", "Status {"),
        ("try read_orders", "read_orders", "read_orders("),
        ("!order.is_late", "is_late", "is_late(&self)"),
        ("order.customer", "customer", "customer: String"),
    ] {
        let (file, text) = opened(&mut c, &uri, &source, line, word).unwrap();
        assert_eq!(file, shop.join("crates/orders/src/lib.rs"));
        assert!(text.starts_with(there), "`{word}` in `{line}`: {text}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn hover_shows_what_a_rust_function_asks_for() {
    let dir = workspace("rust-bounds");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, "use Rust.std.cmp.max\n\nlet main () =\n  let n: u32 = 1\n  print (max n 2)\n");
    let hover = format!("{:?}", c.call("textDocument/hover", td_pos(&uri, 4, 10)));
    assert!(hover.contains("<T: Ord>"), "{hover}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The folds of a file as `first-last kind`, one for each part that an editor can fold.
fn folds(c: &mut Client, uri: &str, text: &str) -> Vec<String> {
    c.did_open(uri, 1, text);
    let document = Json::Object(vec![("uri".into(), Json::Str(uri.into()))]);
    let answer = c.call("textDocument/foldingRange", Json::Object(vec![("textDocument".into(), document)]));
    let folds = answer.get("result").unwrap_or_else(|| panic!("{answer:?}")).items();

    folds
        .iter()
        .map(|f| {
            let first = f.get("startLine").and_then(Json::i64).unwrap();
            let last = f.get("endLine").and_then(Json::i64).unwrap();
            let kind = f.get("kind").and_then(Json::str).unwrap_or("code");
            format!("{first}-{last} {kind}")
        })
        .collect()
}

#[test]
fn folding_ranges_have_items_arms_comments_and_imports() {
    let dir = workspace("folding");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "// First line.\n// Second line.\nuse Nozomi.Deque\nuse Nozomi.Core.Eight\n\n/// Doc.\n/// More.\nstruct Order\n  id: u32\n  name: String\n\nenum Shape\n  | Dot\n  | Box { w: u32 }\n\ntrait Named\n  val name : () -> String\n  default val twice : () -> String\n  let twice () = \"#{Self.name} #{Self.name}\"\n\nimpl Order\n  let label &self : String =\n    \"order\"\n\nlet main () =\n  match 1 with\n    | 1 ->\n      print \"one\"\n      print \"two\"\n    | _ -> print \"other\"\n  print \"done\"\n\nlet x = 1 // note\n// Block one.\n// Block two.\n\nlet broken = (1 +\n";
    let shown = folds(&mut c, &uri, source);
    assert_eq!(
        shown,
        [
            "0-1 comment",
            "2-3 imports",
            "5-6 comment",
            "7-9 code",
            "11-13 code",
            "15-18 code",
            "20-22 code",
            "21-22 code",
            "24-30 code",
            "26-28 code",
            "33-34 comment",
        ],
        "{shown:?}"
    );
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// Each fold ends before the next one that isn't inside it starts, or an editor drops one of them.
#[test]
fn folding_ranges_never_hide_code_that_is_not_theirs() {
    let dir = workspace("folding-apart");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);

    for (i, (source, expected)) in [
        ("", &[][..]),
        ("\n\n", &[]),
        ("// a\r\n// b\r\n\r\nlet f () =\r\n  print 1\r\n", &["0-1 comment", "3-4 code"]),
        // A `\r` alone is a new line for editors, and not for Nozomi.
        ("// a\r// b\rlet f () =\r  /* c\r     d */\r  print 1\r", &["0-5 comment"]),
        // Code after a comment, on its last line.
        ("// a\n/* b */ let f () =\n  print 1\n", &["1-2 code"]),
        ("/* a\n   b */ let f () =\n            print 1\n", &["1-2 code"]),
        ("/* a\n   b\n   c */ let f () =\n            print 1\n", &["0-1 comment", "2-3 code"]),
        ("let f () =\n  /* a\n     b */ print 1\n// c\n// d\n", &["0-2 code", "3-4 comment"]),
        ("/* a\n   b */ // c\n// d\n", &["0-2 comment"]),
        // Functions that call each other.
        (
            "let even n =\n  if n == 0 then true\n  else odd (n - 1)\nand odd n =\n  if n == 0 then false\n  else even (n - 1)\n",
            &["0-2 code", "3-5 code"],
        ),
        ("const ALL: [u32; 2] = [\n  1,\n  2,\n]\n\ntype Pair = (\n  u32,\n  u32,\n)\n", &["0-3 code", "5-8 code"]),
        // A `match` in an arm, and a bracket that nothing closes.
        (
            "let f a =\n  match a with\n    | Some b ->\n      match b with\n        | Some c ->\n          print (c\n        | None ->\n          print 1\n          print 2\n    | None -> print 3\n\nlet g () =\n  print 1\n",
            &["0-9 code", "2-8 code", "4-5 code", "6-8 code", "11-12 code"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let uri = path_to_uri(&dir.join(format!("file{i}.nz")));
        assert_eq!(folds(&mut c, &uri, source), expected, "{source}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn completion_hides_private_items_of_nested_submodule_with_interface() {
    let dir = workspace("nested-nzi-completion");
    std::fs::create_dir_all(dir.join("check")).unwrap();
    std::fs::write(dir.join("main.nz"), "mod Check\n\nlet main () = print Check.run\n").unwrap();
    std::fs::write(dir.join("check.nzi"), "val run : () -> u32\n").unwrap();
    std::fs::write(dir.join("check/sub.nzi"), "val shown : () -> u32\n").unwrap();
    std::fs::write(dir.join("check/sub.nz"), "let secret () : u32 = 1\nlet shown () : u32 = secret\n").unwrap();
    let check_path = dir.join("check.nz");
    let source = "mod Sub\n\nlet run () : u32 =\n  let x = Sub.\n  x\n";
    std::fs::write(&check_path, source).unwrap();

    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&check_path);
    c.did_open(&uri, 1, source);
    let res = c.call("textDocument/completion", td_pos(&uri, 3, 14));
    let labels: Vec<&str> =
        res.get("result").unwrap().items().iter().filter_map(|i| i.get("label").and_then(Json::str)).collect();
    assert!(labels.contains(&"shown"), "{labels:?}");
    assert!(!labels.contains(&"secret"), "private item leaked: {labels:?}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// What an editor shows now: the last diagnostics of each file.
#[derive(Default)]
struct Shown(std::collections::BTreeMap<String, String>);

impl Shown {
    /// After all changes that were sent before.
    fn update(&mut self, c: &mut Client, uri: &str) {
        let document = Json::Object(vec![("uri".into(), Json::Str(uri.into()))]);
        c.call("textDocument/documentSymbol", Json::Object(vec![("textDocument".into(), document)]));

        for m in c.pending_diags.drain(..) {
            let params = m.get("params").unwrap();
            let uri = params.get("uri").and_then(Json::str).unwrap().to_string();
            self.0.insert(uri, params.get("diagnostics").unwrap().to_json_string());
        }
    }
}

/// The check of the first program is still running when the second one changes.
#[test]
fn changes_in_two_programs_check_both() {
    let dir = workspace("two-programs");
    let uris = ["one.nz", "two.nz"].map(|name| path_to_uri(&dir.join(name)));
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let mut shown = Shown::default();
    let good = "let main () = print \"ok\"\n";
    uris.iter().for_each(|uri| c.did_open(uri, 1, good));

    for i in 0..24 {
        // More than a line changes, so nothing waits.
        c.did_change_full(
            &uris[0],
            i + 2,
            &format!("let main () =\n  print unknown_{i}\n{}", "\n".repeat(i as usize % 2)),
        );
        std::thread::sleep(std::time::Duration::from_micros(i as u64 * 250));
        c.did_change_full(&uris[1], i + 2, good);
        shown.update(&mut c, &uris[0]);
        let problems = &shown.0[&uris[0]];
        assert!(problems.contains(&format!("unknown_{i}`")), "{i}: {problems}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// A line is written letter by letter, taken away again, and written once more. The answers
/// depend on the text alone, and a server that was just started gives the same.
#[test]
fn typing_gives_the_answers_of_the_text_that_is_there() {
    let dir = workspace("typing");
    let main = "mod shapes\n\nuse Crate.shapes.{Shape, area}\n\nlet main () =\n  let one = Shape { width: 2, height: 3 }\n  print (area one)\n";
    let shapes =
        "struct Shape\n  width: u32\n  height: u32\n\nlet area (shape: &Shape) : u32 =\n  shape.width * shape.height\n";
    let line = "  let é = \"#{shape.width}\"; let grow = fun (n: u32) -> n * 2\n";
    let files = [("main.nz", main), ("shapes.nz", shapes)].map(|(name, text)| {
        std::fs::write(dir.join(name), text).unwrap();
        (path_to_uri(&dir.join(name)), text)
    });
    let (uri, at) = (&files[1].0, 5);
    let before: String = shapes.split_inclusive('\n').take(at as usize).collect();
    let after = &shapes[before.len()..];

    let start = || {
        let mut c = Client::start(&dir.join("std-cache"));
        c.initialize(false, false);
        files.iter().for_each(|(uri, text)| c.did_open(uri, 1, text));
        c
    };
    // `area` in the other file, with its type.
    let answers = |c: &mut Client, shown: &mut Shown| {
        shown.update(c, uri);
        // Now nothing waits for somebody who still types.
        c.notify("textDocument/didSave", about(uri));
        shown.update(c, uri);
        let hover = c.call("textDocument/hover", td_pos(&files[0].0, 6, 10)).get("result").cloned();
        format!("{:?} {:?}", shown.0, hover)
    };

    let (mut c, mut shown) = (start(), Shown::default());
    let clean = answers(&mut c, &mut shown);
    assert!(clean.contains("val area") && !clean.contains("message"), "{clean}");
    let ends: Vec<usize> = line.char_indices().map(|(i, _)| i).chain([line.len()]).collect();
    let column = |end: usize| match line[..end].strip_suffix('\n') {
        Some(_) => (at + 1, 0),
        None => (at, line[..end].encode_utf16().count() as i64),
    };
    let mut version = 1;
    let mut seen = vec![clean.clone()];

    for step in ends.windows(2) {
        version += 1;
        let (l, col) = column(step[0]);
        c.did_change_range(uri, version, l, col, l, col, &line[step[0]..step[1]]);
        seen.push(answers(&mut c, &mut shown));
    }

    // Saved halfway, by an editor that says nothing about it.
    std::fs::write(dir.join("shapes.nz"), format!("{before}{}", &line[..9])).unwrap();

    for (i, step) in ends.windows(2).enumerate().rev() {
        version += 1;
        let ((l, col), (to_l, to_col)) = (column(step[0]), column(step[1]));
        c.did_change_range(uri, version, l, col, to_l, to_col, "");
        assert_eq!(answers(&mut c, &mut shown), seen[i], "{:?}", &line[..step[0]]);
    }

    for (i, &end) in ends.iter().enumerate().skip(1).step_by(17) {
        let text = format!("{before}{}{after}", &line[..end]);
        c.did_change_full(uri, version + i as i64, &text);
        assert_eq!(answers(&mut c, &mut shown), seen[i], "{text}");
        let (mut new, mut new_shown) = (start(), Shown::default());
        new.did_change_full(uri, 2, &text);
        let expected = answers(&mut new, &mut new_shown);
        // The first server has also said that a file has no problems any more.
        let problems = |s: &Shown| s.0.values().filter(|p| *p != "[]").cloned().collect::<Vec<_>>();
        assert_eq!(problems(&new_shown), problems(&shown), "{text}");
        assert_eq!(expected.split("Some(").last(), seen[i].split("Some(").last(), "{text}");
        assert_eq!(new.shutdown_and_exit(), 0);
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

fn about(uri: &str) -> Json {
    Json::Object(vec![("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.into()))]))])
}

/// What is shown for a file by now, if the server said something new.
fn shown_by_now(c: &mut Client, uri: &str) -> Option<Vec<Json>> {
    c.call("textDocument/documentSymbol", about(uri));
    let is_here = |d: &Json| d.get("params").unwrap().get("uri").and_then(Json::str) == Some(uri);
    let (mut here, other): (Vec<Json>, _) = std::mem::take(&mut c.pending_diags).into_iter().partition(is_here);
    c.pending_diags = other;
    here.pop().map(|d| d.get("params").unwrap().get("diagnostics").unwrap().items().to_vec())
}

/// Somebody types and closes the file before it is checked.
#[test]
fn a_file_closed_right_after_an_edit_shows_nothing() {
    let dir = workspace("closed");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, "print 1u8\n");
    assert!(c.next_diagnostics_for(&uri).is_empty());

    let save = [("method", "textDocument/didSave"), ("jsonrpc", "2.0")];
    let close = [("method", "textDocument/didClose"), ("jsonrpc", "2.0")];
    let message = |of: [(&str, &str); 2]| {
        let mut fields: Vec<(String, Json)> =
            of.iter().map(|(k, v)| (k.to_string(), Json::Str(v.to_string()))).collect();
        fields.push(("params".into(), about(&uri)));
        frame(&Json::Object(fields))
    };
    std::fs::write(dir.join("main.nz"), "print nothing\n").unwrap();
    c.send_raw(&[message(save), message(close)].concat());
    assert_eq!(shown_by_now(&mut c, &uri).unwrap_or_default(), []);
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn errors_that_wait_are_shown_after_an_edit_in_another_program() {
    let dir = workspace("errors-wait-in-two");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let (first, other) = (path_to_uri(&dir.join("first.nz")), path_to_uri(&dir.join("other.nz")));
    c.did_open(&first, 1, "let n: u32 = 3\nlet m: u32 = n\nprint m\n");
    assert!(c.next_diagnostics_for(&first).is_empty());
    c.did_open(&other, 1, "print 1u8\n");
    assert!(c.next_diagnostics_for(&other).is_empty());

    c.did_change_full(&first, 2, "let n: u64 = 3\nlet m: u32 = n\nprint m\n");
    assert!(c.next_diagnostics_for(&first).is_empty());
    c.did_change_full(&other, 2, "print 12u8\n");
    std::thread::sleep(std::time::Duration::from_millis(1200));
    assert_eq!(shown_by_now(&mut c, &first).map(|all| all.len()), Some(1), "after a pause");
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_file_that_leaves_a_program_is_checked_on_its_own() {
    let dir = workspace("leaves");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let (main, shapes) = (path_to_uri(&dir.join("main.nz")), path_to_uri(&dir.join("shapes.nz")));
    let module = "let side () = 2u32\n\nlet area () = side () * depth\n";
    c.did_open(&main, 1, "mod Shapes\n\nlet main () = print 1u8\n");
    c.did_open(&shapes, 1, module);
    assert!(!c.next_diagnostics_for(&shapes).is_empty());

    // Its line is gone, and then the file changes too.
    c.did_change_full(&main, 2, "let main () = print 1u8\n");
    assert!(shown_by_now(&mut c, &shapes).is_some_and(|all| !all.is_empty()));
    let moved = format!("// é\n{module}");
    c.did_change_full(&shapes, 2, &moved);
    c.did_change_full(&main, 3, "let main () = print 2u8\n");
    let hover = c.call("textDocument/hover", td_pos(&shapes, 1, 5));
    assert!(hover.to_json_string().contains("side"), "{hover:?}");
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_file_that_leaves_a_program_keeps_its_own_errors() {
    let dir = workspace("leaves-with-errors");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let (main, shapes) = (path_to_uri(&dir.join("main.nz")), path_to_uri(&dir.join("shapes.nz")));
    std::fs::write(dir.join("shapes.nz"), "let side () = 2u32\n").unwrap();
    c.did_open(&main, 1, "mod Shapes\n\nlet main () = print 1u8\n");
    c.did_open(&shapes, 1, "let side () = 2u32\n");
    shown_by_now(&mut c, &shapes);

    // Both at once: the file is checked before the program that it was in.
    c.did_change_full(&shapes, 2, "let side () = 2u32\nlet area () = depth\n\nlet n = 1\n");
    c.did_change_full(&main, 2, "let main () = print 1u8\n");
    assert!(shown_by_now(&mut c, &shapes).is_some_and(|all| !all.is_empty()));
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_closed_file_shows_nothing_once_no_open_file_is_in_its_program() {
    let dir = workspace("closed-alone");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let (main, shapes) = (path_to_uri(&dir.join("main.nz")), path_to_uri(&dir.join("shapes.nz")));
    c.did_open(&main, 1, "mod Shapes\n\nlet main () = print nothing\n");
    c.did_open(&shapes, 1, "let side () = 2u32\n");
    assert!(shown_by_now(&mut c, &main).is_some_and(|all| !all.is_empty()));

    let new = "let main () = print nothing\n";
    c.did_change_full(&main, 2, new);
    std::fs::write(dir.join("main.nz"), new).unwrap();
    c.notify("textDocument/didClose", about(&main));
    assert_eq!(shown_by_now(&mut c, &main), Some(Vec::new()));
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_question_about_a_half_written_line_has_an_answer() {
    let dir = workspace("half-written");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    c.did_open(&uri, 1, "modé Shapes\n\nml } t main\n");

    for what in ["references", "documentHighlight"] {
        let answer = c.call(&format!("textDocument/{what}"), td_pos(&uri, 2, 8));
        assert!(answer.get("error").is_none(), "{answer:?}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The one in the module comes first in the program, but its file is after the main file.
#[test]
fn hints_come_with_statements_in_a_module_and_the_main_file() {
    let dir = workspace("hints-statements");
    std::fs::write(dir.join("shapes.nz"), "print 1u8\n").unwrap();
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "mod Shapes\n\nlet n = 1u8 + 2\nprint n\n";
    c.did_open(&uri, 1, source);
    assert_eq!(hinted(&mut c, &uri, source, 0..100), source.replace("let n =", "let n: u8 ="));
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_method_called_main_gets_another_name() {
    let dir = workspace("method-main");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let uri = path_to_uri(&dir.join("main.nz"));
    let source = "struct Tool\n  n: u32\n\nimpl Tool\n  let main &self = self.n\n\nlet main () =\n  print (Tool { n: 1 }).main\n";
    c.did_open(&uri, 1, source);
    let mut rename = |line, column| {
        let Json::Object(mut params) = td_pos(&uri, line, column) else { unreachable!() };
        params.push(("newName".into(), Json::Str("start".into())));
        c.call("textDocument/rename", Json::Object(params))
    };
    let edits = rename(4, 7).get("result").and_then(|r| r.get("changes")?.get(&uri).cloned()).unwrap();
    let expected = source.replace("main &self", "start &self").replace(").main", ").start");
    assert_eq!(apply_utf16_edits(source, edits.items()), expected);
    assert!(rename(6, 5).to_json_string().contains("starts at `main`"));
    assert_eq!(c.shutdown_and_exit(), 0);
}

/// What is borrowed is only known without errors. While there are some, it is what it was.
#[test]
fn hover_still_says_what_is_borrowed_while_there_is_an_error() {
    let dir = workspace("hover-borrows");
    let source = "let longest words =\n  let mut best = \"\"\n  for word in words\n    if word.len > best.len then best = word.clone\n  best\n\nlet main () =\n  let n = 1u32\n  let words = [\"a\", \"bc\"]\n  for w in &words\n    print w\n  print (longest &words)\n  print n\n";
    let uri = path_to_uri(&dir.join("main.nz"));
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    c.did_open(&uri, 1, source);
    let all = |c: &mut Client, text: &str| {
        [("for word in", "word"), ("for w in", "w in"), ("longest words", "longest"), ("let n", "n")]
            .map(|(line, word)| hovered(c, &uri, text, line, word))
    };
    let before = all(&mut c, source);
    assert_eq!(before[2], "val longest : &Vector<String> -> String");

    for (i, line) in ["  let n = tru", "  let n = 1u32 + \"a\"", "  let n: String = 1", "  let n = 1u32\n  let m = nn"]
        .iter()
        .enumerate()
    {
        let broken = source.replace("  let n = 1u32", line);
        c.did_change_full(&uri, 2 + i as i64, &broken);
        assert_eq!(all(&mut c, &broken)[..3], before[..3], "{line}");
    }
}

/// What is used most comes before what comes first in the alphabet.
#[test]
fn a_completion_starts_with_what_is_usual() {
    let dir = workspace("usual");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    // An editor shows those that go on with what is written.
    let mut at = |source: &str| -> Vec<String> {
        let (before, _) = source.split_once('‸').unwrap();
        let typed = &before[before.trim_end_matches(|c: char| c.is_alphanumeric()).len()..];
        let found = completions(&mut c, &dir, source).into_iter().map(|i| i.0);
        found.filter(|name| name.starts_with(typed)).collect()
    };
    let program = |line: &str| format!("{TRAINS}{line}");

    let methods = at(&program("  let mut ns = [1u32]\n  ns.‸\n"));
    let place = |name: &str| methods.iter().position(|n| n == name).unwrap_or(usize::MAX);
    assert!(place("push") < 5 && place("len") < 5 && place("map") < 10, "{methods:?}");
    assert!(place("push") < place("binary_search") && place("len") < place("all"), "{methods:?}");

    // At the start of a line, a word of the language. In it, a name of the program.
    for (line, first) in [
        ("  f‸\n", "for"),
        ("  w‸\n", "while"),
        ("  m‸\n", "match"),
        ("  l‸\n", "let"),
        ("  let n = f‸\n", "first"),
        ("  let n = t‸\n", "trains"),
        ("  print f‸\n", "first"),
        ("  for t ‸\n", "in"),
        ("  let n = S‸\n", "Status"),
        ("  let f = fun (x: &‸) -> 1\n", "mut"),
    ] {
        assert_eq!(at(&program(line))[0], first, "{line}");
    }

    // The types that a program needs all the time.
    let types = at("struct Item\n  name: ‸\n");
    let place = |name: &str| types.iter().position(|n| n == name).unwrap_or(usize::MAX);
    assert!(place("String") < 4 && place("u32") < 6 && place("String") < place("Atomic"), "{types:?}");

    // A program without a `main` needs one.
    assert_eq!(at("let twice (n: u32) = n * 2\n\nlet m‸\n"), ["main", "mut"]);
    assert_eq!(at("let main () = print 1\n\nlet m‸\n"), ["mut"]);
    assert_eq!(at("let main () =\n  let m‸\n"), ["mut"]);
}

/// A variant that another arm takes comes after those that none takes.
#[test]
fn completes_the_variants_that_have_no_arm() {
    let dir = workspace("arms-left");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    let mut at = |arms: &str| -> Vec<String> {
        let source = format!("{TRAINS}  match first.status with\n{arms}");
        completions(&mut c, &dir, &source).into_iter().map(|i| i.0).collect()
    };
    assert_eq!(at("    | .Waiting -> print 1\n    | .‸\n"), ["Left", "Waiting"]);
    assert_eq!(at("    | .Left n -> print n\n    | .‸\n"), ["Waiting", "Left"]);
    assert_eq!(at("    | .‸\n    | .Waiting -> print 1\n"), ["Left", "Waiting"]);
    // One that takes only a part leaves the rest.
    assert_eq!(at("    | .Waiting when false -> print 1\n    | .‸\n"), ["Waiting", "Left"]);
}

/// The library writes down what its methods do, also of those that the compiler has itself.
#[test]
fn hover_shows_what_a_method_of_the_library_does() {
    let dir = workspace("hover-library");
    let source = "struct Id deriving Clone\n  n: u32\n\nlet main () =\n  let mut xs = [Id { n: 1 }]\n  xs.push (Id { n: 2 })\n  print (xs.map .n).len\n  for part in \" a b \".trim.split \" \"\n    print part\n  let mut ages: Map<String, u32> = Map.new\n  ages.insert \"a\" 1\n  print 5u32.to_string\n";
    let uri = path_to_uri(&dir.join("main.nz"));
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);
    c.did_open(&uri, 1, source);

    for (line, word) in [
        ("xs.push (Id", "push"),
        ("(xs.map .n)", "map"),
        (".n).len", "len"),
        (".trim.split", "trim"),
        (".trim.split", "split"),
        ("ages.insert", "insert"),
        ("deriving Clone", "Clone"),
        ("ages: Map", "Map"),
    ] {
        let hover = hover_text(&mut c, &uri, source, line, word);
        let (code, doc) = hover.split_once("\n```\n\n").unwrap_or((&hover, ""));
        assert!(code.contains(word) && doc.len() > 10, "{word}: {hover}");
    }

    assert_eq!(c.shutdown_and_exit(), 0);
}

/// The code that the first fix for a problem leaves.
fn repaired(c: &mut Client, dir: &Path, source: &str) -> String {
    let uri = path_to_uri(&dir.join(format!("repair{}.nz", c.next_id)));
    c.did_open(&uri, 1, source);
    let params = vec![
        ("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri))])),
        ("range".into(), lsp_range(0, 0, source.lines().count() as i64, 0)),
        ("context".into(), Json::Object(vec![("diagnostics".into(), Json::Array(vec![]))])),
    ];
    let answer = c.call("textDocument/codeAction", Json::Object(params));
    let Some(action) = answer.get("result").and_then(|r| r.items().first().cloned()) else { return "no fix".into() };
    let changes = action.get("edit").and_then(|e| e.get("changes")).cloned().unwrap();
    let edits = match &changes {
        Json::Object(files) => files[0].1.items(),
        _ => panic!("no files"),
    };
    let mut text = source.to_string();
    let lines: Vec<usize> = std::iter::once(0).chain(source.match_indices('\n').map(|(at, _)| at + 1)).collect();

    for edit in edits.iter().rev() {
        let place = |end: &str| {
            let at = edit.get("range").and_then(|r| r.get(end)).unwrap();
            let number = |key: &str| at.get(key).and_then(Json::i64).unwrap() as usize;
            lines[number("line")] + number("character")
        };
        text.replace_range(place("start")..place("end"), edit.get("newText").and_then(Json::str).unwrap());
    }

    text
}

/// What is missing can be added at once, with a typed hole for what only the author knows.
#[test]
fn a_fix_adds_what_is_missing() {
    let dir = workspace("adds");
    let mut c = Client::start(&dir.join("std-cache"));
    c.initialize(false, false);

    let point = "struct Point\n  x: u32\n  y: u32\n  z: u32\n\nlet main () =\n  let x: u32 = 1\n  let p = ";
    let end = "\n  print (p.x + p.y + p.z)\n";

    for (value, after) in [
        ("Point { y: 1 }", "Point { y: 1, x: ???, z: ??? }"),
        ("Point { y: 1, z: 2, }", "Point { y: 1, z: 2, x: ??? }"),
        ("Point { x, y: 1 }", "Point { x, y: 1, z: ??? }"),
        ("Point {}", "Point { x: ???, y: ???, z: ??? }"),
        ("Point {\n    x: 1, // one\n    y: 1\n  }", "Point {\n    x: 1, // one\n    y: 1,\n    z: ???,\n  }"),
        ("Point {\n    x: 1,\n    y: 1, // two\n  }", "Point {\n    x: 1,\n    y: 1, // two\n    z: ???,\n  }"),
    ] {
        assert_eq!(repaired(&mut c, &dir, &format!("{point}{value}{end}")), format!("{point}{after}{end}"));
    }

    let named = "struct Cup\n  size: u32\n\ntrait Named\n  val name : &self -> String\n  val rename : &mut self -> String -> u32 -> ()\n  val twin : &self -> &Self -> bool\n  val zero : () -> Self\n\nimpl Named for Cup";
    let end = "\n\nlet main () = print (Cup { size: 1 }).size\n";
    let all =
        "\n  let name &self = ???\n  let rename &mut self a b = ???\n  let twin &self other = ???\n  let zero () = ???";
    assert_eq!(repaired(&mut c, &dir, &format!("{named}{end}")), format!("{named}{all}{end}"));
    let written = "\n  let name &self = \"cup\"\n  let zero () = Cup { size: 0 }\n  let twin &self other = self.size == other.size";
    let left = "\n  let rename &mut self a b = ???";
    assert_eq!(repaired(&mut c, &dir, &format!("{named}{written}{end}")), format!("{named}{written}{left}{end}"));
}

/// Only generated code is as long.
#[test]
fn a_very_long_expression_leaves_the_server_running() {
    let dir = workspace("long-expression");
    let uri = path_to_uri(&dir.join("a.nz"));
    let mut c = Client::start(&dir.join("std"));
    c.initialize(false, false);

    let long = format!("let all (a: bool): bool =\n  {}\n\nprint (all true)\n", vec!["a"; 3200].join(" && "));
    c.did_open(&uri, 1, &long);
    let said = lines_and_messages(&c.next_diagnostics_for(&uri));
    assert!(said.iter().any(|line| line.contains("this is nested too deeply")), "{said:?}");

    // As long as it may be.
    c.did_change_full(&uri, 2, &long.replacen(&"a && ".repeat(1300), "", 1));
    assert_eq!(lines_and_messages(&c.next_diagnostics_for(&uri)), [""; 0]);
    assert_eq!(c.shutdown_and_exit(), 0);
}

#[test]
fn a_crash_is_told_once() {
    let dir = workspace("crash");
    let uri = path_to_uri(&dir.join("a.nz"));
    let mut server = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    let mut c = Client::of(server.arg("lsp").env("NOZOMI_STD_CACHE", dir.join("std")).env("NOZOMI_CRASH", "editor"));
    c.initialize(false, false);
    c.did_open(&uri, 1, "print 1i64\n");
    c.did_change_full(&uri, 2, "print 2i64\n");
    let id = c.request("textDocument/hover", td_pos(&uri, 0, 0));
    let mut told = Vec::new();

    loop {
        let msg = read_msg(&mut c.stdout);

        if msg.get("method").and_then(Json::str) == Some("window/showMessage") {
            let params = msg.get("params").unwrap();
            assert_eq!(params.get("type"), Some(&Json::Int(1)));
            told.push(params.get("message").and_then(Json::str).unwrap().to_string());
        }

        if msg.get("id").and_then(Json::i64) == Some(id) {
            break;
        }
    }

    let [told] = &told[..] else { panic!("{told:?}") };
    assert!(told.starts_with("Nozomi itself crashed. This is not a mistake in your program."), "{told}");
    assert!(told.contains("https://github.com/nozomi-lang/nozomi/issues/new/choose"), "{told}");
    assert_eq!(c.shutdown_and_exit(), 0);
}
