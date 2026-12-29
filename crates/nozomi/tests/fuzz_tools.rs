//! Differential and property fuzzers for the tools around the Nozomi compiler:
//! `nozomi fmt`, `nozomi fix`, `nozomi lsp`, and `nozomi types`.
//!
//! Shares the type-directed program generator with `crates/nozomi_compiler/tests/random_programs.rs`.
//!
//! Environment variables:
//! - `NOZOMI_FUZZ_SEED`: starting seed (default `1`)
//! - `NOZOMI_FUZZ_SECONDS`: run continuously with incrementing seeds for this many seconds
//! - `NOZOMI_FUZZ_CONTINUE`: if set, keep running after a find and report all distinct finds at the end

#[path = "../../nozomi_compiler/tests/common/mod.rs"]
mod common;

use common::gen::{shrink_source, Batch};
use common::{install_panic_hook, run_catching, setting, Rng};
use nozomi_compiler::build::{check, check_to_run, types, BuildError, ToRun};
use nozomi_compiler::disk::for_test;
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::json::{self, Json};
use nozomi_compiler::must_build::{must_build, uses_tasks};
use nozomi_syntax::format::format;
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const DEFAULT_SEED: u64 = 1;
const FMT_DEFAULT_ITERS: usize = 24;
const FIX_DEFAULT_ITERS: usize = 12;
const LSP_DEFAULT_SESSIONS: usize = 4;
const TYPES_DEFAULT_ITERS: usize = 16;

const SHRINK_BUDGET: Duration = Duration::from_secs(10);
const TOOL_TIMEOUT: Duration = Duration::from_secs(15);
const LSP_REPLY_LIMIT: Duration = Duration::from_secs(2);

/// Generate one `check`-clean standalone program (`f0` + `main`) for `seed`.
fn clean_program(seed: u64, funs: usize) -> Option<String> {
    let batch = Batch::generate(seed, funs);
    for i in 0..batch.funs.len() {
        let src = batch.assemble(&[i]);
        if check("main.nz", &src).is_ok() {
            return Some(src);
        }
    }
    None
}

/// Run an interpretable program and return `Ok(stdout)` or `Err(runtime_err)`.
/// Returns `None` if the program requires native build (`must_build` / `uses_tasks` / `changes_copy`).
fn interpret_if_possible(source: &str) -> Option<Result<String, String>> {
    let ToRun { file, facts, uses_rust, changes_copy, .. } = check_to_run("main.nz", source, false).ok()?;
    if uses_rust || changes_copy || must_build(&file) || uses_tasks(&file) {
        return None;
    }
    let (res, out) = run_checked(&file, vec![], Output::Capture(String::new()), facts);
    let Output::Capture(said) = out else { unreachable!() };
    Some(res.map(|_| said).map_err(|e| e.msg))
}

fn error_count(source: &str) -> usize {
    match check("main.nz", source) {
        Ok(_) => 0,
        Err(BuildError::Program(errs, _)) => errs.len(),
        Err(_) => 1,
    }
}

fn syntax_error_count(source: &str) -> usize {
    nozomi_syntax::parser::parse_file(source).1.len()
}

// ===========================================================================
// 1. `nozomi fmt` fuzzer
// ===========================================================================

/// Insert random blank lines, `// c{k}` comments, `/* c{k} */` comments, and extra spaces.
fn perturb_formatting(rng: &mut Rng, source: &str) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut markers = Vec::new();
    let mut cid = 0usize;

    for line in source.lines() {
        if rng.chance(1, 5) {
            out.push('\n');
        }
        let indent_len = line.len() - line.trim_start_matches(' ').len();
        let indent = &line[..indent_len];
        let body = &line[indent_len..];

        // Occasionally add a standalone line comment with the same indentation.
        if !body.is_empty() && rng.chance(1, 6) {
            let tag = format!("c{cid}");
            cid += 1;
            out.push_str(indent);
            out.push_str("// ");
            out.push_str(&tag);
            out.push('\n');
            markers.push(tag);
        }

        // Occasionally add extra spaces around ` = ` or `, ` (outside strings).
        let mut modified = body.to_string();
        if !modified.contains('"') && rng.chance(1, 4) {
            modified = modified.replace(" = ", "   =   ").replace(", ", " ,  ");
        }

        // Occasionally insert a block comment after `= ` on a simple binding.
        if !modified.contains('"') && modified.contains(" = ") && rng.chance(1, 7) {
            let tag = format!("c{cid}");
            cid += 1;
            modified = modified.replacen(" = ", &format!(" = /* {tag} */ "), 1);
            markers.push(tag);
        }

        out.push_str(indent);
        out.push_str(&modified);

        // Occasionally add a trailing line comment (avoid lines ending with `->` or `=`).
        if !body.is_empty()
            && !body.ends_with("->")
            && !body.ends_with('=')
            && !body.ends_with("then")
            && !body.ends_with("with")
            && rng.chance(1, 7)
        {
            let tag = format!("c{cid}");
            cid += 1;
            out.push_str("  // ");
            out.push_str(&tag);
            markers.push(tag);
        }
        out.push('\n');
    }

    (out, markers)
}

fn check_fmt_invariants(source: &str, markers: &[String]) -> Option<(String, String)> {
    let (before_ast, before_errs) = nozomi_syntax::parser::parse_file(source);
    if !before_errs.is_empty() {
        return None;
    }

    let src_owned = source.to_string();
    let once = match run_catching("fuzz-fmt".into(), TOOL_TIMEOUT, move || format(&src_owned)) {
        Ok(Ok(s)) => s,
        Ok(Err((at, msg))) => return Some(("fmt-panic".into(), format!("panic at {at}: {msg}"))),
        Err(()) => return Some(("fmt-timeout".into(), "format timed out".into())),
    };

    let (after_ast, after_errs) = nozomi_syntax::parser::parse_file(&once);
    if let Some(e) = after_errs.first() {
        return Some(("fmt-breaks-parse".into(), format!("formatted code fails parse_file: {}", e.message)));
    }
    let tree_errs = nozomi_syntax::parse(&once).errors;
    if let Some(e) = tree_errs.first() {
        return Some(("fmt-breaks-tree-parse".into(), format!("formatted code fails syntax::parse: {}", e.message)));
    }

    let before_printed = nozomi_compiler::print::file(&before_ast);
    let after_printed = nozomi_compiler::print::file(&after_ast);
    if before_printed != after_printed {
        let (a, b) = before_printed.lines().zip(after_printed.lines()).find(|(a, b)| a != b).unwrap_or(("", ""));
        return Some(("fmt-changes-ast".into(), format!("AST changed:\n  before: {a}\n  after:  {b}")));
    }

    let twice = format(&once);
    if once != twice {
        let (a, b) = once.lines().zip(twice.lines()).find(|(a, b)| a != b).unwrap_or(("", ""));
        return Some(("fmt-not-idempotent".into(), format!("second format differs:\n  once:  {a}\n  twice: {b}")));
    }

    for tag in markers {
        if source.contains(tag.as_str()) && !once.contains(tag.as_str()) {
            return Some(("fmt-lost-comment".into(), format!("comment marker `{tag}` disappeared after formatting")));
        }
    }

    None
}

#[test]
fn fuzz_fmt() {
    install_panic_hook();
    let start_seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let max_seconds = setting("NOZOMI_FUZZ_SECONDS");
    let iters = setting("NOZOMI_FUZZ_BATCHES").map_or(FMT_DEFAULT_ITERS, |n| n as usize);
    let keep_going = std::env::var("NOZOMI_FUZZ_CONTINUE").is_ok();

    let started = Instant::now();
    let mut seed = start_seed;
    let mut done = 0usize;
    let mut checked = 0usize;
    let mut findings: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    loop {
        if let Some(secs) = max_seconds {
            if started.elapsed() >= Duration::from_secs(secs) {
                break;
            }
        } else if done >= iters {
            break;
        }

        let batch = Batch::generate(seed, 4);
        let base = batch.assemble(&[0, 1]);
        let mut rng = Rng::from_seed(seed ^ 0x5555_aaaa);
        let (noisy, markers) = perturb_formatting(&mut rng, &base);
        let candidate = if syntax_error_count(&noisy) == 0 { noisy } else { base };
        checked += 1;

        if let Some((kind, detail)) = check_fmt_invariants(&candidate, &markers) {
            let shrunk = shrink_source(
                candidate,
                SHRINK_BUDGET,
                false,
                |cand| matches!(check_fmt_invariants(cand, &markers), Some((k, _)) if k == kind),
            );
            let cmd = format!(
                "NOZOMI_FUZZ_SEED={seed} NOZOMI_FUZZ_BATCHES=1 cargo test -p nozomi --test fuzz_tools fuzz_fmt -- --nocapture"
            );
            let report =
                format!("=== FMT FIND ({kind}) seed {seed} ===\n{detail}\nRepeat: `{cmd}`\n--- minimal\n{shrunk}");
            if seen.insert(shrunk) {
                eprintln!("{report}");
                findings.push(report);
            }
            if !keep_going {
                break;
            }
        }

        seed += 1;
        done += 1;
    }

    let _ = std::panic::take_hook();
    eprintln!(
        "fuzz_fmt ran {checked} programs in {:.1}s, {} finding(s)",
        started.elapsed().as_secs_f64(),
        findings.len()
    );
    assert!(findings.is_empty(), "fuzz_fmt found {} bug(s):\n\n{}", findings.len(), findings.join("\n\n"));
}

// ===========================================================================
// 2. `nozomi fix` fuzzer
// ===========================================================================

/// Plant one mistake of the chosen kind into `source`. Returns `Some((kind_name, broken_source))`.
fn plant_mistake(rng: &mut Rng, source: &str) -> Option<(&'static str, String)> {
    let kinds = ["missing-amp", "missing-mut", "missing-clone", "wrong-name", "missing-import", "leftover-do"];
    let start = rng.below(kinds.len());

    for offset in 0..kinds.len() {
        let kind = kinds[(start + offset) % kinds.len()];
        let broken = match kind {
            "missing-amp" => {
                if source.contains("&mut ") {
                    Some(source.replacen("&mut ", "", 1))
                } else if source.contains("[&") {
                    Some(source.replacen("[&", "[", 1))
                } else {
                    None
                }
            }
            "missing-mut" => {
                if source.contains("let mut ") {
                    Some(source.replacen("let mut ", "let ", 1))
                } else if source.contains("for mut ") {
                    Some(source.replacen("for mut ", "for ", 1))
                } else {
                    None
                }
            }
            "missing-clone" => {
                if source.contains(".clone") {
                    Some(source.replacen(".clone", "", 1))
                } else {
                    None
                }
            }
            "wrong-name" => {
                if source.contains(".len") {
                    Some(source.replacen(".len", ".length", 1))
                } else if source.contains("print ") {
                    Some(source.replacen("print ", "println ", 1))
                } else {
                    None
                }
            }
            "missing-import" => {
                let target = if source.contains("let main () =\n") {
                    "let main () =\n"
                } else if source.contains("let async main () =\n") {
                    "let async main () =\n"
                } else {
                    ""
                };
                if !target.is_empty() {
                    let snippet = match rng.below(3) {
                        0 => "  let _d: Deque<i32> = Deque.new\n",
                        1 => "  let _h: Heap<i32> = Heap.new\n",
                        _ => "  let _m: SortedMap<i32, i32> = SortedMap.new\n",
                    };
                    Some(source.replacen(target, &format!("{target}{snippet}"), 1))
                } else {
                    None
                }
            }
            "leftover-do" => {
                if source.contains(" then\n") {
                    Some(source.replacen(" then\n", " do\n", 1))
                } else if source.contains("continue if ") {
                    Some(source.replacen("continue if ", "next if ", 1))
                } else if source.contains("for ") {
                    let mut out = String::new();
                    let mut done = false;
                    for line in source.lines() {
                        if !done && line.trim_start().starts_with("for ") {
                            out.push_str(line);
                            out.push_str(" do\n");
                            done = true;
                        } else {
                            out.push_str(line);
                            out.push('\n');
                        }
                    }
                    done.then_some(out)
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(b) = broken {
            if b != source {
                return Some((kind, b));
            }
        }
    }
    None
}

fn run_nozomi_fix(path: &Path, timeout: Duration) -> Result<(Option<i32>, String, String), String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nozomi"))
        .args(["fix", "--allow-dirty", &path.to_string_lossy()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn nozomi fix: {e}"))?;

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let out = child.wait_with_output().map_err(|e| e.to_string())?;
                return Ok((
                    out.status.code(),
                    String::from_utf8_lossy(&out.stdout).into_owned(),
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ));
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("nozomi fix timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn check_fix_invariants(broken: &str, work: &Path) -> Option<(String, String)> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let main_path = work.join("main.nz");
    let sentinel_path = work.join("sentinel.txt");
    let sentinel_text = "do-not-touch\n";
    std::fs::write(&main_path, broken).unwrap();
    std::fs::write(&sentinel_path, sentinel_text).unwrap();

    let before_syntax = syntax_error_count(broken);
    let before_errs = error_count(broken);

    let (code, _stdout, stderr) = match run_nozomi_fix(&main_path, TOOL_TIMEOUT) {
        Ok(v) => v,
        Err(msg) => return Some(("fix-timeout".into(), msg)),
    };
    if stderr.contains("panicked at") || code.is_none() {
        return Some(("fix-panic".into(), format!("code={code:?}\nstderr:\n{stderr}")));
    }

    // Never writes outside `main.nz`.
    let sentinel_after = std::fs::read_to_string(&sentinel_path).unwrap_or_default();
    if sentinel_after != sentinel_text {
        return Some(("fix-wrote-outside".into(), "sentinel.txt was modified".into()));
    }
    let entries: BTreeSet<String> =
        std::fs::read_dir(work).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    let expected: BTreeSet<String> = ["main.nz".into(), "sentinel.txt".into()].into_iter().collect();
    if entries != expected {
        return Some(("fix-wrote-outside".into(), format!("unexpected files in dir: {entries:?}")));
    }

    let fixed = std::fs::read_to_string(&main_path).unwrap();
    let after_syntax = syntax_error_count(&fixed);
    if before_syntax == 0 && after_syntax > 0 {
        return Some((
            "fix-broke-parse".into(),
            format!("program parsed before fix, but has {after_syntax} syntax error(s) after fix:\n{fixed}"),
        ));
    }

    let after_errs = error_count(&fixed);
    if after_errs > before_errs {
        return Some((
            "fix-more-errors".into(),
            format!("errors increased from {before_errs} to {after_errs}\n--- after fix\n{fixed}"),
        ));
    }

    None
}

#[test]
fn fuzz_fix() {
    let start_seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let max_seconds = setting("NOZOMI_FUZZ_SECONDS");
    let iters = setting("NOZOMI_FUZZ_BATCHES").map_or(FIX_DEFAULT_ITERS, |n| n as usize);
    let keep_going = std::env::var("NOZOMI_FUZZ_CONTINUE").is_ok();

    let work = for_test(&format!("fuzz-fix-{start_seed}-{}", std::process::id()));
    let started = Instant::now();
    let mut seed = start_seed;
    let mut done = 0usize;
    let mut runs = 0usize;
    let mut findings: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    loop {
        if let Some(secs) = max_seconds {
            if started.elapsed() >= Duration::from_secs(secs) {
                break;
            }
        } else if done >= iters {
            break;
        }

        if let Some(base) = clean_program(seed, 4) {
            let mut rng = Rng::from_seed(seed ^ 0x1234_5678);
            for attempt in 0..2 {
                let _ = attempt;
                if let Some((mistake, broken)) = plant_mistake(&mut rng, &base) {
                    runs += 1;
                    if let Some((kind, detail)) = check_fix_invariants(&broken, &work) {
                        let shrunk = shrink_source(
                            broken,
                            SHRINK_BUDGET,
                            true,
                            |cand| matches!(check_fix_invariants(cand, &work), Some((k, _)) if k == kind),
                        );
                        let cmd = format!(
                            "NOZOMI_FUZZ_SEED={seed} NOZOMI_FUZZ_BATCHES=1 cargo test -p nozomi --test fuzz_tools fuzz_fix -- --nocapture"
                        );
                        let report = format!(
                            "=== FIX FIND ({kind}, mistake={mistake}) seed {seed} ===\n{detail}\nRepeat: `{cmd}`\n--- minimal\n{shrunk}"
                        );
                        if seen.insert(shrunk) {
                            eprintln!("{report}");
                            findings.push(report);
                        }
                        if !keep_going {
                            let _ = std::fs::remove_dir_all(&work);
                            panic!("fuzz_fix found bug:\n\n{}", findings.join("\n\n"));
                        }
                    }
                }
            }
        }

        seed += 1;
        done += 1;
    }

    let _ = std::fs::remove_dir_all(&work);
    eprintln!("fuzz_fix ran {runs} cases in {:.1}s, {} finding(s)", started.elapsed().as_secs_f64(), findings.len());
    assert!(findings.is_empty(), "fuzz_fix found {} bug(s):\n\n{}", findings.len(), findings.join("\n\n"));
    assert!(runs > 0, "fuzz_fix ran 0 cases");
}

// ===========================================================================
// 3. `nozomi lsp` fuzzer
// ===========================================================================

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

struct LspClient {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<Result<Json, String>>,
    next_id: i64,
    pending_diags: Vec<Json>,
}

impl LspClient {
    fn start(std_cache: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_nozomi"))
            .arg("lsp")
            .env("NOZOMI_STD_CACHE", std_cache)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn nozomi lsp");
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || loop {
            let res = read_msg_raw(&mut stdout);
            let is_err = res.is_err();
            if tx.send(res).is_err() || is_err {
                break;
            }
        });
        LspClient { child, stdin, rx, next_id: 1, pending_diags: Vec::new() }
    }

    fn send(&mut self, msg: &Json) -> Result<(), String> {
        self.stdin.write_all(&frame(msg)).map_err(|e| format!("write: {e}"))?;
        self.stdin.flush().map_err(|e| format!("flush: {e}"))
    }

    fn notify(&mut self, method: &str, params: Json) -> Result<(), String> {
        self.send(&Json::Object(vec![
            ("jsonrpc".into(), Json::Str("2.0".into())),
            ("method".into(), Json::Str(method.into())),
            ("params".into(), params),
        ]))
    }

    fn call(&mut self, method: &str, params: Json, limit: Duration) -> Result<Json, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&Json::Object(vec![
            ("jsonrpc".into(), Json::Str("2.0".into())),
            ("id".into(), Json::Int(id)),
            ("method".into(), Json::Str(method.into())),
            ("params".into(), params),
        ]))?;
        let deadline = Instant::now() + limit;
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err(format!("{method} took longer than {}ms", limit.as_millis()));
            }
            let msg =
                self.rx.recv_timeout(rem).map_err(|_| format!("{method} timed out (>{}ms)", limit.as_millis()))??;
            if msg.get("id").and_then(Json::i64) == Some(id) {
                return Ok(msg);
            }
            if msg.get("method").and_then(Json::str) == Some("textDocument/publishDiagnostics") {
                self.pending_diags.push(msg);
            }
        }
    }

    fn next_diags(&mut self, uri: &str, limit: Duration) -> Result<Vec<Json>, String> {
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

    fn initialize(&mut self) -> Result<(), String> {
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
fn lsp_lines(text: &str) -> Vec<&str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect()
}

/// Validate that a UTF-16 `(line, character)` position lies inside `text`.
fn check_pos_in_bounds(text: &str, line: i64, ch: i64, what: &str) -> Result<(), String> {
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

fn check_range_in_bounds(text: &str, range: &Json, what: &str) -> Result<(), String> {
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
fn utf16_to_byte(text: &str, line: usize, ch: usize) -> Option<usize> {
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
fn apply_text_edits(text: &str, edits: &[Json]) -> Result<String, String> {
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

fn lsp_pos_json(line: i64, ch: i64) -> Json {
    Json::Object(vec![("line".into(), Json::Int(line)), ("character".into(), Json::Int(ch))])
}

fn lsp_range_json(sl: i64, sc: i64, el: i64, ec: i64) -> Json {
    Json::Object(vec![("start".into(), lsp_pos_json(sl, sc)), ("end".into(), lsp_pos_json(el, ec))])
}

fn compare_diags_with_check(path: &Path, text: &str, diags: &[Json]) -> Result<(), String> {
    for d in diags {
        if let Some(r) = d.get("range") {
            check_range_in_bounds(text, r, "diagnostic")?;
        }
    }
    let mut lsp_err_codes: Vec<String> = diags
        .iter()
        .filter(|d| d.get("severity").and_then(Json::i64) == Some(1))
        .map(|d| d.get("code").and_then(Json::str).unwrap_or("").to_string())
        .collect();
    lsp_err_codes.sort();

    let mut check_err_codes: Vec<String> = match check(&path.to_string_lossy(), text) {
        Ok(_) => vec![],
        Err(BuildError::Program(errs, _)) => errs.into_iter().map(|e| e.code.to_string()).collect(),
        Err(_) => return Ok(()),
    };
    check_err_codes.sort();

    // When the file parses cleanly, `lsp` and `check` must agree on the exact error codes.
    // (When there are syntax errors, `lsp` runs `analyze` which can continue past parse errors,
    //  so both must at least agree that there are errors.)
    if syntax_error_count(text) == 0 {
        if lsp_err_codes != check_err_codes {
            return Err(format!("LSP error codes {lsp_err_codes:?} != check error codes {check_err_codes:?}"));
        }
    } else if lsp_err_codes.is_empty() != check_err_codes.is_empty() {
        return Err(format!("LSP errors {lsp_err_codes:?} vs check errors {check_err_codes:?} on unparseable text"));
    }
    Ok(())
}

fn run_lsp_session(seed: u64, std_cache: &Path, work: &Path) -> Result<(), (String, String, String)> {
    let Some(mut text) = clean_program(seed, 3) else {
        return Ok(());
    };
    // Ensure `é` and `日本` are present in the document.
    if !text.contains("café") {
        text = text.replacen("let main", "let _u () : String = \"café 日本\"\n\nlet main", 1);
    }
    let mut rng = Rng::from_seed(seed ^ 0x9999_1111);
    let use_crlf = rng.chance(1, 2);
    if use_crlf {
        text = text.replace('\n', "\r\n");
    }

    let file = work.join(format!("s{seed}.nz"));
    std::fs::write(&file, &text).unwrap();
    let uri = path_to_uri(&file);

    let mut client = LspClient::start(std_cache);
    client.initialize().map_err(|e| ("lsp-init".into(), e, text.clone()))?;

    let mut version = 1i64;
    client
        .notify(
            "textDocument/didOpen",
            Json::Object(vec![(
                "textDocument".into(),
                Json::Object(vec![
                    ("uri".into(), Json::Str(uri.clone())),
                    ("languageId".into(), Json::Str("nozomi".into())),
                    ("version".into(), Json::Int(version)),
                    ("text".into(), Json::Str(text.clone())),
                ]),
            )]),
        )
        .map_err(|e| ("lsp-open".into(), e, text.clone()))?;

    let diags = client.next_diags(&uri, LSP_REPLY_LIMIT).map_err(|e| ("lsp-diags".into(), e, text.clone()))?;
    compare_diags_with_check(&file, &text, &diags).map_err(|e| ("lsp-diag-mismatch".into(), e, text.clone()))?;

    // Test rename on `seed_n` while the document is clean.
    if let Some((rline, rch)) = lsp_lines(&text)
        .iter()
        .enumerate()
        .find_map(|(li, l)| l.find("seed_n").map(|bi| (li as i64, l[..bi].encode_utf16().count() as i64)))
    {
        let resp = client
            .call(
                "textDocument/rename",
                Json::Object(vec![
                    ("textDocument".into(), Json::Object(vec![("uri".into(), Json::Str(uri.clone()))])),
                    ("position".into(), lsp_pos_json(rline, rch)),
                    ("newName".into(), Json::Str("seed_renamed".into())),
                ]),
                LSP_REPLY_LIMIT,
            )
            .map_err(|e| ("lsp-rename".into(), e, text.clone()))?;
        if let Some(changes) = resp.get("result").and_then(|r| r.get("changes")).and_then(|c| c.get(&uri)) {
            let renamed =
                apply_text_edits(&text, changes.items()).map_err(|e| ("lsp-rename-edit".into(), e, text.clone()))?;
            if let Err(e) = check(&file.to_string_lossy(), &renamed) {
                return Err((
                    "lsp-rename-broke-check".into(),
                    format!("renamed program failed check: {}", format_build_error(e)),
                    renamed,
                ));
            }
            if let (Some(before_out), Some(after_out)) = (interpret_if_possible(&text), interpret_if_possible(&renamed))
            {
                if before_out != after_out {
                    return Err((
                        "lsp-rename-changed-meaning".into(),
                        format!("before={before_out:?}\nafter={after_out:?}"),
                        renamed,
                    ));
                }
            }
        }
    }

    // Perform 6 random requests & incremental edits (including around `é`, `日本`, and `\r\n`).
    for _ in 0..6 {
        let lines = lsp_lines(&text);
        let li = rng.below(lines.len());
        let line_str = lines[li];
        let u16_len = line_str.encode_utf16().count();
        let ch = if u16_len == 0 { 0 } else { rng.below(u16_len + 1) };
        let doc = Json::Object(vec![("uri".into(), Json::Str(uri.clone()))]);

        match rng.below(5) {
            // Hover
            0 => {
                let resp = client
                    .call(
                        "textDocument/hover",
                        Json::Object(vec![
                            ("textDocument".into(), doc),
                            ("position".into(), lsp_pos_json(li as i64, ch as i64)),
                        ]),
                        LSP_REPLY_LIMIT,
                    )
                    .map_err(|e| ("lsp-hover".into(), e, text.clone()))?;
                if let Some(r) = resp.get("result").and_then(|r| r.get("range")) {
                    check_range_in_bounds(&text, r, "hover").map_err(|e| ("lsp-pos".into(), e, text.clone()))?;
                }
            }
            // Completion
            1 => {
                let resp = client
                    .call(
                        "textDocument/completion",
                        Json::Object(vec![
                            ("textDocument".into(), doc),
                            ("position".into(), lsp_pos_json(li as i64, ch as i64)),
                        ]),
                        LSP_REPLY_LIMIT,
                    )
                    .map_err(|e| ("lsp-completion".into(), e, text.clone()))?;
                if let Some(items) = resp.get("result").and_then(|r| r.get("items")) {
                    for it in items.items().iter().take(20) {
                        if let Some(r) = it.get("textEdit").and_then(|te| te.get("range")) {
                            check_range_in_bounds(&text, r, "completion")
                                .map_err(|e| ("lsp-pos".into(), e, text.clone()))?;
                        }
                    }
                }
            }
            // Formatting
            2 => {
                let resp = client
                    .call(
                        "textDocument/formatting",
                        Json::Object(vec![
                            ("textDocument".into(), doc),
                            (
                                "options".into(),
                                Json::Object(vec![
                                    ("tabSize".into(), Json::Int(2)),
                                    ("insertSpaces".into(), Json::Bool(true)),
                                ]),
                            ),
                        ]),
                        LSP_REPLY_LIMIT,
                    )
                    .map_err(|e| ("lsp-formatting".into(), e, text.clone()))?;
                if let Some(edits) = resp.get("result") {
                    for ed in edits.items() {
                        if let Some(r) = ed.get("range") {
                            check_range_in_bounds(&text, r, "formatting")
                                .map_err(|e| ("lsp-pos".into(), e, text.clone()))?;
                        }
                    }
                }
            }
            // Inlay hints
            3 => {
                let last_line = lines.len().saturating_sub(1);
                let last_ch = lines[last_line].encode_utf16().count();
                let resp = client
                    .call(
                        "textDocument/inlayHint",
                        Json::Object(vec![
                            ("textDocument".into(), doc),
                            ("range".into(), lsp_range_json(0, 0, last_line as i64, last_ch as i64)),
                        ]),
                        LSP_REPLY_LIMIT,
                    )
                    .map_err(|e| ("lsp-inlayHint".into(), e, text.clone()))?;
                if let Some(hints) = resp.get("result") {
                    for h in hints.items() {
                        if let Some(p) = h.get("position") {
                            let hl = p.get("line").and_then(Json::i64).unwrap_or(-1);
                            let hc = p.get("character").and_then(Json::i64).unwrap_or(-1);
                            check_pos_in_bounds(&text, hl, hc, "inlayHint")
                                .map_err(|e| ("lsp-pos".into(), e, text.clone()))?;
                        }
                    }
                }
            }
            // Incremental edit (including around `é` / `日本` and with `\r\n`)
            _ => {
                // Pick a valid char-boundary UTF-16 offset on `li` (preferring lines with `é` or `日本` if present).
                let target_line = lines
                    .iter()
                    .position(|l| l.contains('é') || l.contains("日本"))
                    .filter(|_| rng.chance(1, 2))
                    .unwrap_or(li);
                let lstr = lines[target_line];
                let mut offsets: Vec<usize> =
                    lstr.char_indices().map(|(bi, _)| lstr[..bi].encode_utf16().count()).collect();
                offsets.push(lstr.encode_utf16().count());
                let idx = rng.below(offsets.len());
                let sc = offsets[idx];
                let ec = if idx + 1 < offsets.len() && rng.chance(1, 2) { offsets[idx + 1] } else { sc };
                let insert = *rng.pick(&[" ", "x", "é", "日本", "\r\n", "", " + 1"]);

                let sb = utf16_to_byte(&text, target_line, sc).unwrap();
                let eb = utf16_to_byte(&text, target_line, ec).unwrap();
                text.replace_range(sb..eb, insert);
                version += 1;

                client
                    .notify(
                        "textDocument/didChange",
                        Json::Object(vec![
                            (
                                "textDocument".into(),
                                Json::Object(vec![
                                    ("uri".into(), Json::Str(uri.clone())),
                                    ("version".into(), Json::Int(version)),
                                ]),
                            ),
                            (
                                "contentChanges".into(),
                                Json::Array(vec![Json::Object(vec![
                                    (
                                        "range".into(),
                                        lsp_range_json(target_line as i64, sc as i64, target_line as i64, ec as i64),
                                    ),
                                    ("text".into(), Json::Str(insert.into())),
                                ])]),
                            ),
                        ]),
                    )
                    .map_err(|e| ("lsp-change".into(), e, text.clone()))?;

                let diags = client
                    .next_diags(&uri, LSP_REPLY_LIMIT)
                    .map_err(|e| ("lsp-diags-after-edit".into(), e, text.clone()))?;
                compare_diags_with_check(&file, &text, &diags)
                    .map_err(|e| ("lsp-diag-mismatch".into(), e, text.clone()))?;
            }
        }
    }

    Ok(())
}

#[test]
fn fuzz_lsp() {
    let start_seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let max_seconds = setting("NOZOMI_FUZZ_SECONDS");
    let sessions = setting("NOZOMI_FUZZ_BATCHES").map_or(LSP_DEFAULT_SESSIONS, |n| n as usize);
    let keep_going = std::env::var("NOZOMI_FUZZ_CONTINUE").is_ok();

    let work = for_test(&format!("fuzz-lsp-{start_seed}-{}", std::process::id()));
    let std_cache = work.join("std-cache");
    std::fs::create_dir_all(&std_cache).unwrap();

    let started = Instant::now();
    let mut seed = start_seed;
    let mut done = 0usize;
    let mut findings: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    loop {
        if let Some(secs) = max_seconds {
            if started.elapsed() >= Duration::from_secs(secs) {
                break;
            }
        } else if done >= sessions {
            break;
        }

        if let Err((kind, detail, text)) = run_lsp_session(seed, &std_cache, &work) {
            let cmd = format!(
                "NOZOMI_FUZZ_SEED={seed} NOZOMI_FUZZ_BATCHES=1 cargo test -p nozomi --test fuzz_tools fuzz_lsp -- --nocapture"
            );
            let report = format!("=== LSP FIND ({kind}) seed {seed} ===\n{detail}\nRepeat: `{cmd}`\n--- text\n{text}");
            if seen.insert(format!("{kind}:{detail}")) {
                eprintln!("{report}");
                findings.push(report);
            }
            if !keep_going {
                break;
            }
        }

        seed += 1;
        done += 1;
    }

    let _ = std::fs::remove_dir_all(&work);
    eprintln!("fuzz_lsp ran {done} sessions in {:.1}s, {} finding(s)", started.elapsed().as_secs_f64(), findings.len());
    assert!(findings.is_empty(), "fuzz_lsp found {} bug(s):\n\n{}", findings.len(), findings.join("\n\n"));
}

// ===========================================================================
// 4. `nozomi types` fuzzer
// ===========================================================================

/// Remove a few explicit type annotations (so `nozomi types` has inferred types to write).
fn strip_some_annotations(rng: &mut Rng, source: &str) -> String {
    let mut out = String::new();
    for line in source.lines() {
        let mut l = line.to_string();
        if l.contains(": i32 =") && rng.chance(1, 2) {
            l = l.replacen(": i32 =", " =", 1);
        } else if l.contains(": Vector<i32> =") && rng.chance(1, 2) {
            l = l.replacen(": Vector<i32> =", " =", 1);
        } else if l.contains(": String? =") && rng.chance(1, 2) {
            l = l.replacen(": String? =", " =", 1);
        }
        out.push_str(&l);
        out.push('\n');
    }
    out
}

fn format_build_error(e: BuildError) -> String {
    match e {
        BuildError::Tool(m) | BuildError::Elsewhere(m) => m,
        BuildError::Program(errors, sources) => errors
            .iter()
            .map(|e| format!("{}: error[{}]: {}", sources.place(&e.span), e.code, e.message))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn check_types_invariants(source: &str) -> Option<(String, String)> {
    if check("main.nz", source).is_err() {
        return None;
    }
    let src_owned = source.to_string();
    let annotated = match run_catching("fuzz-types".into(), TOOL_TIMEOUT, move || types("main.nz", &src_owned)) {
        Ok(Ok(Ok(s))) => s,
        Ok(Ok(Err(e))) => {
            return Some((
                "types-error".into(),
                format!("types failed on check-clean program: {}", format_build_error(e)),
            ));
        }
        Ok(Err((at, msg))) => return Some(("types-panic".into(), format!("panic at {at}: {msg}"))),
        Err(()) => return Some(("types-timeout".into(), "types timed out".into())),
    };

    if let Err(e) = check("main.nz", &annotated) {
        return Some((
            "types-broke-check".into(),
            format!("annotated program failed check: {}\n--- annotated\n{annotated}", format_build_error(e)),
        ));
    }

    if let (Some(before), Some(after)) = (interpret_if_possible(source), interpret_if_possible(&annotated)) {
        if before != after {
            return Some((
                "types-changed-output".into(),
                format!("before={before:?}\nafter={after:?}\n--- annotated\n{annotated}"),
            ));
        }
    }

    None
}

#[test]
fn fuzz_types() {
    install_panic_hook();
    let start_seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let max_seconds = setting("NOZOMI_FUZZ_SECONDS");
    let iters = setting("NOZOMI_FUZZ_BATCHES").map_or(TYPES_DEFAULT_ITERS, |n| n as usize);
    let keep_going = std::env::var("NOZOMI_FUZZ_CONTINUE").is_ok();

    let started = Instant::now();
    let mut seed = start_seed;
    let mut done = 0usize;
    let mut checked = 0usize;
    let mut findings: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    loop {
        if let Some(secs) = max_seconds {
            if started.elapsed() >= Duration::from_secs(secs) {
                break;
            }
        } else if done >= iters {
            break;
        }

        if let Some(base) = clean_program(seed, 3) {
            let mut rng = Rng::from_seed(seed ^ 0x7777_3333);
            let stripped = strip_some_annotations(&mut rng, &base);
            let input = if check("main.nz", &stripped).is_ok() { stripped } else { base };
            checked += 1;

            if let Some((kind, detail)) = check_types_invariants(&input) {
                let shrunk = shrink_source(
                    input,
                    SHRINK_BUDGET,
                    true,
                    |cand| matches!(check_types_invariants(cand), Some((k, _)) if k == kind),
                );
                let cmd = format!(
                    "NOZOMI_FUZZ_SEED={seed} NOZOMI_FUZZ_BATCHES=1 cargo test -p nozomi --test fuzz_tools fuzz_types -- --nocapture"
                );
                let report = format!(
                    "=== TYPES FIND ({kind}) seed {seed} ===\n{detail}\nRepeat: `{cmd}`\n--- minimal\n{shrunk}"
                );
                if seen.insert(shrunk) {
                    eprintln!("{report}");
                    findings.push(report);
                }
                if !keep_going {
                    break;
                }
            }
        }

        seed += 1;
        done += 1;
    }

    let _ = std::panic::take_hook();
    eprintln!(
        "fuzz_types ran {checked} programs in {:.1}s, {} finding(s)",
        started.elapsed().as_secs_f64(),
        findings.len()
    );
    assert!(findings.is_empty(), "fuzz_types found {} bug(s):\n\n{}", findings.len(), findings.join("\n\n"));
    assert!(checked > 0, "fuzz_types ran 0 programs");
}
