//! `Test.record`: shows the difference when recorded output changes, and
//! `--promote` writes the new text back into the source file.

use nozomi_compiler::link::Sources;
use nozomi_syntax::ast::{BinOp, Expr, ExprKind, Stmt, StrPart, TryLabel};
use nozomi_syntax::parser::parse_file;
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const DIFF_MARK: &str = "\u{1}record-diff ";
const RECORDS_MARK: &str = "\u{1}records ";
const CONTEXT: usize = 2;

/// One `Test.record` call observed during a `--promote` run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub at: String,
    pub value: String,
    pub changed: bool,
    pub conflict: bool,
}

/// Replaces a trailing `Test.record` failure note with a readable line diff.
pub fn explained(said: String) -> String {
    let Some((prefix, rest)) = said.rsplit_once(DIFF_MARK) else { return said };
    let Some((at, expected, value, tail)) = parse_diff(rest) else { return said };
    let diff = diff_lines(expected, value);
    format!(
        "{prefix}error: the recorded output changed\n --> {at}\n{diff}\n\
         run `nozomi test --promote` to accept the new output\n{tail}"
    )
}

fn parse_diff(rest: &str) -> Option<(&str, &str, &str, &str)> {
    let (header, body) = rest.split_once('\n')?;
    let mut parts = header.split(' ');
    let at_len: usize = parts.next()?.parse().ok()?;
    let exp_len: usize = parts.next()?.parse().ok()?;
    let val_len: usize = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let at = body.get(..at_len)?;
    let expected = body.get(at_len..at_len + exp_len)?;
    let value = body.get(at_len + exp_len..at_len + exp_len + val_len)?;
    let tail = body.get(at_len + exp_len + val_len..)?;
    Some((at, expected, value, tail))
}

/// Strips a trailing `--promote` records block from test output.
pub fn take_records(said: String) -> (String, Vec<Recorded>) {
    let Some((prefix, rest)) = said.rsplit_once(RECORDS_MARK) else {
        return (said, Vec::new());
    };
    let Some(records) = parse_records(rest) else {
        return (said, Vec::new());
    };
    (prefix.to_string(), records)
}

fn parse_records(rest: &str) -> Option<Vec<Recorded>> {
    let (count_str, mut body) = rest.split_once('\n')?;
    let count: usize = count_str.parse().ok()?;
    let mut records = Vec::with_capacity(count);

    for _ in 0..count {
        let (header, next) = body.split_once('\n')?;
        let mut parts = header.split(' ');
        let flag = parts.next()?;
        let at_len: usize = parts.next()?.parse().ok()?;
        let val_len: usize = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let at = next.get(..at_len)?;
        let value = next.get(at_len..at_len + val_len)?;
        body = next.get(at_len + val_len..)?;
        let (changed, conflict) = match flag {
            "=" => (false, false),
            "!" => (true, false),
            "X" => (true, true),
            _ => return None,
        };
        records.push(Recorded { at: at.to_string(), value: value.to_string(), changed, conflict });
    }

    if !body.is_empty() {
        return None;
    }

    Some(records)
}

/// Applies promoted records to the source files. Returns `(promoted_places, errors)`.
pub fn promote(sources: &Sources, records: &[Recorded]) -> (Vec<String>, Vec<String>) {
    let mut merged: BTreeMap<String, (String, bool, bool)> = BTreeMap::new();

    for r in records {
        match merged.get_mut(&r.at) {
            Some((value, changed, conflict)) => {
                if r.conflict || *value != r.value {
                    *conflict = true;
                }
                if r.changed {
                    *changed = true;
                }
            }
            None => {
                merged.insert(r.at.clone(), (r.value.clone(), r.changed, r.conflict));
            }
        }
    }

    let mut by_file: BTreeMap<String, Vec<(String, usize, usize, String, bool)>> = BTreeMap::new();
    let mut errors = Vec::new();

    for (at, (value, changed, conflict)) in merged {
        if !changed && !conflict {
            continue;
        }
        let Some((file, line, col)) = split_place(&at) else {
            errors.push(format!("error: cannot locate `{at}` to promote it"));
            continue;
        };
        by_file.entry(file.to_string()).or_default().push((at, line, col, value, conflict));
    }

    let mut promoted = Vec::new();

    for (file_path, items) in by_file {
        let Some((_, original, _)) = sources.files().find(|(path, ..)| *path == file_path) else {
            errors.push(format!("error: cannot find `{file_path}` to promote it"));
            continue;
        };

        let (ast, _) = parse_file(original);
        let mut file_errors = Vec::new();
        let mut edits: Vec<(Range<usize>, String, String)> = Vec::new();

        for (at, line, col, value, conflict) in items {
            if conflict {
                file_errors
                    .push(format!("error: `{at}` was reached with different values, so `--promote` can't update it"));
                continue;
            }
            let Some(offset) = byte_offset(original, line, col) else {
                file_errors.push(format!(
                    "error: the expected text at `{at}` isn't a written text, so `--promote` can't update it"
                ));
                continue;
            };
            let Some(arg) = find_expected_arg(&ast.items, offset) else {
                file_errors.push(format!(
                    "error: the expected text at `{at}` isn't a written text, so `--promote` can't update it"
                ));
                continue;
            };
            if !is_plain_string(arg, original) {
                file_errors.push(format!(
                    "error: the expected text at `{at}` isn't a written text, so `--promote` can't update it"
                ));
                continue;
            }
            let replacement = format_literal(&value, original, arg.span.start);
            edits.push((arg.span.clone(), replacement, at));
        }

        if !file_errors.is_empty() {
            errors.extend(file_errors);
            continue;
        }

        if edits.is_empty() {
            continue;
        }

        match std::fs::read_to_string(&file_path) {
            Ok(current) if current == original => {}
            Ok(_) => {
                errors.push(format!(
                    "error: `{file_path}` changed since the tests started, so `--promote` didn't write it"
                ));
                continue;
            }
            Err(e) => {
                errors.push(format!("error: cannot read `{file_path}`: {e}"));
                continue;
            }
        }

        edits.sort_by_key(|(span, ..)| span.start);
        let mut updated = original.to_string();

        for (span, replacement, _) in edits.iter().rev() {
            updated.replace_range(span.clone(), replacement);
        }

        if let Err(e) = write_safely(Path::new(&file_path), &updated) {
            errors.push(format!("error: cannot write `{file_path}`: {e}"));
            continue;
        }

        promoted.extend(edits.into_iter().map(|(_, _, at)| at));
    }

    (promoted, errors)
}

fn split_place(at: &str) -> Option<(&str, usize, usize)> {
    let mut parts = at.rsplitn(3, ':');
    let col: usize = parts.next()?.parse().ok()?;
    let line: usize = parts.next()?.parse().ok()?;
    let file = parts.next()?;
    Some((file, line, col))
}

fn byte_offset(source: &str, line: usize, col: usize) -> Option<usize> {
    if line == 0 || col == 0 {
        return None;
    }
    let mut cur_line = 1;
    let mut line_start = 0;

    if line > 1 {
        for (i, b) in source.bytes().enumerate() {
            if b == b'\n' {
                cur_line += 1;
                if cur_line == line {
                    line_start = i + 1;
                    break;
                }
            }
        }
        if cur_line != line {
            return None;
        }
    }

    let rest = source.get(line_start..)?;
    let (byte_in_line, _) = rest.char_indices().nth(col - 1)?;
    Some(line_start + byte_in_line)
}

fn is_plain_string(expr: &Expr, source: &str) -> bool {
    let ExprKind::Str(parts) = &expr.kind else { return false };
    if !parts.iter().all(|p| matches!(p, StrPart::Text(_))) {
        return false;
    }
    let Some(raw) = source.get(expr.span.clone()) else { return false };
    (raw.starts_with('"') || raw.starts_with("r\"")) && raw.ends_with('"')
}

fn find_expected_arg(stmts: &[Stmt], offset: usize) -> Option<&Expr> {
    for stmt in stmts {
        if let Some(found) = find_in_stmt(stmt, offset) {
            return Some(found);
        }
    }
    None
}

fn find_in_stmt(stmt: &Stmt, offset: usize) -> Option<&Expr> {
    match stmt {
        Stmt::Let { value, else_, .. } => {
            find_in_expr(value, offset).or_else(|| else_.as_ref().and_then(|e| find_in_expr(e, offset)))
        }
        Stmt::Fns { fns, .. } => fns.iter().find_map(|f| find_in_expr(&f.body, offset)),
        Stmt::Impl(d) => find_expected_arg(&d.items, offset),
        Stmt::Trait(d) => find_expected_arg(&d.items, offset),
        Stmt::Const { value, .. } => find_in_expr(value, offset),
        Stmt::Assign { target, value, .. } => find_in_expr(target, offset).or_else(|| find_in_expr(value, offset)),
        Stmt::For { iter, body, .. } => find_in_expr(iter, offset).or_else(|| find_in_expr(body, offset)),
        Stmt::While { cond, body, .. } => find_in_expr(cond, offset).or_else(|| find_in_expr(body, offset)),
        Stmt::Return { value, guard, .. } => value
            .as_ref()
            .and_then(|e| find_in_expr(e, offset))
            .or_else(|| guard.as_ref().and_then(|e| find_in_expr(e, offset))),
        Stmt::Continue { guard, .. } | Stmt::Break { guard, .. } => {
            guard.as_ref().and_then(|e| find_in_expr(e, offset))
        }
        Stmt::Fail { value, guard, .. } => {
            find_in_expr(value, offset).or_else(|| guard.as_ref().and_then(|e| find_in_expr(e, offset)))
        }
        Stmt::Expr(e) => find_in_expr(e, offset),
        Stmt::Struct(_)
        | Stmt::Enum(_)
        | Stmt::Type(_)
        | Stmt::Val(_)
        | Stmt::Mod { .. }
        | Stmt::Use { .. }
        | Stmt::Extern(_)
        | Stmt::Decl { .. } => None,
    }
}

fn find_in_expr(expr: &Expr, offset: usize) -> Option<&Expr> {
    if expr.span.start == offset {
        match &expr.kind {
            ExprKind::Call(_, args) => return args.last().map(|a| &a.value),
            ExprKind::Binary(BinOp::Pipe, _, rhs) => {
                if let ExprKind::Call(_, args) = &rhs.kind {
                    return args.last().map(|a| &a.value);
                }
            }
            _ => {}
        }
    }

    match &expr.kind {
        ExprKind::Str(parts) | ExprKind::Tagged { parts, .. } => parts.iter().find_map(|p| match p {
            StrPart::Hole { expr, .. } => find_in_expr(expr, offset),
            StrPart::Text(_) => None,
        }),
        ExprKind::Field(e, _)
        | ExprKind::Unary(_, e)
        | ExprKind::Ref { expr: e, .. }
        | ExprKind::Dyn(e)
        | ExprKind::Move(e)
        | ExprKind::Unsafe(e)
        | ExprKind::Await(e)
        | ExprKind::Exit(e) => find_in_expr(e, offset),
        ExprKind::Call(f, args) => {
            find_in_expr(f, offset).or_else(|| args.iter().find_map(|a| find_in_expr(&a.value, offset)))
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::Range { start: a, end: b, .. } => {
            find_in_expr(a, offset).or_else(|| find_in_expr(b, offset))
        }
        ExprKind::Tuple(xs) | ExprKind::Array(xs) => xs.iter().find_map(|x| find_in_expr(x, offset)),
        ExprKind::Struct { fields, .. } => fields.iter().find_map(|(_, e)| find_in_expr(e, offset)),
        ExprKind::RecordUpdate { base, fields } => {
            find_in_expr(base, offset).or_else(|| fields.iter().find_map(|(_, e)| find_in_expr(e, offset)))
        }
        ExprKind::Closure { body, .. } => find_in_expr(body, offset),
        ExprKind::Function(arms) => arms.iter().find_map(|a| {
            a.guard.as_ref().and_then(|g| find_in_expr(g, offset)).or_else(|| find_in_expr(&a.body, offset))
        }),
        ExprKind::If { cond, then, else_ } => find_in_expr(cond, offset)
            .or_else(|| find_in_expr(then, offset))
            .or_else(|| else_.as_ref().and_then(|e| find_in_expr(e, offset))),
        ExprKind::IfLet { value, then, else_, .. } => find_in_expr(value, offset)
            .or_else(|| find_in_expr(then, offset))
            .or_else(|| else_.as_ref().and_then(|e| find_in_expr(e, offset))),
        ExprKind::Match { scrutinee, arms } => find_in_expr(scrutinee, offset).or_else(|| {
            arms.iter().find_map(|a| {
                a.guard.as_ref().and_then(|g| find_in_expr(g, offset)).or_else(|| find_in_expr(&a.body, offset))
            })
        }),
        ExprKind::Block(stmts) => find_expected_arg(stmts, offset),
        ExprKind::Try { expr, label } => find_in_expr(expr, offset).or_else(|| match label {
            Some(TryLabel::Context(e) | TryLabel::Error(e)) => find_in_expr(e, offset),
            Some(TryLabel::Variant { payload: Some(e), .. }) => find_in_expr(e, offset),
            _ => None,
        }),
        ExprKind::Unit
        | ExprKind::Bool(_)
        | ExprKind::Int(..)
        | ExprKind::Float(..)
        | ExprKind::Char(_)
        | ExprKind::Bytes(_)
        | ExprKind::Name(_)
        | ExprKind::Variant(_)
        | ExprKind::End
        | ExprKind::Todo => None,
    }
}

/// Formats `value` as a Nozomi string literal (single-line or multi-line).
pub(crate) fn format_literal(value: &str, source: &str, span_start: usize) -> String {
    let is_multiline = value.find('\n').is_some_and(|i| i + 1 < value.len());

    if !is_multiline {
        return format!("\"{}\"", escape(value, false));
    }

    let line_start = source[..span_start].rfind('\n').map_or(0, |i| i + 1);
    let line_indent = source[line_start..].bytes().take_while(|&b| b == b' ').count();
    let alone = source[line_start..span_start].bytes().all(|b| b == b' ');
    let indent = if alone { line_indent } else { line_indent + 2 };
    let pad = " ".repeat(indent);
    let mut out = String::from("\"\n");

    for line in value.split('\n') {
        if !line.is_empty() {
            out.push_str(&pad);
            out.push_str(&escape(line, true));
        }
        out.push('\n');
    }

    out.push_str(&pad);
    out.push('"');
    out
}

fn escape(s: &str, multiline: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            '\n' if !multiline => out.push_str("\\n"),
            '#' if chars.peek() == Some(&'{') => out.push_str("\\#"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }

    out
}

/// Writes `content` to a sibling temp file, copies permissions, and renames it into place.
fn write_safely(path: &Path, content: &str) -> std::io::Result<()> {
    let perms = std::fs::metadata(path)?.permissions();
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let pid = std::process::id();
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    let (tmp_path, mut file) = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let candidate: PathBuf = parent.join(format!(".{name}.nozomi-tmp-{pid}-{n}"));
        match OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(file) => break (candidate, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };

    let write_res = (|| -> std::io::Result<()> {
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::set_permissions(&tmp_path, perms)?;
        std::fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }

    write_res
}

fn lines_of(s: &str) -> Vec<&str> {
    if s.is_empty() {
        Vec::new()
    } else {
        s.split('\n').collect()
    }
}

/// Line-by-line diff showing only changed lines with `CONTEXT` lines around them.
pub(crate) fn diff_lines(expected: &str, actual: &str) -> String {
    let a = lines_of(expected);
    let b = lines_of(actual);

    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(x, y)| x == y).count();

    let mut ops: Vec<(char, &str)> = Vec::new();
    for line in &a[..prefix] {
        ops.push((' ', line));
    }

    let a_mid = &a[prefix..a.len() - suffix];
    let b_mid = &b[prefix..b.len() - suffix];
    diff_middle(a_mid, b_mid, &mut ops);

    for line in &a[a.len() - suffix..] {
        ops.push((' ', line));
    }

    let mut keep = vec![false; ops.len()];
    for (i, &(kind, _)) in ops.iter().enumerate() {
        if kind != ' ' {
            let start = i.saturating_sub(CONTEXT);
            let end = (i + CONTEXT + 1).min(ops.len());
            for flag in &mut keep[start..end] {
                *flag = true;
            }
        }
    }

    let mut out = Vec::new();
    let mut skipped = false;

    for (i, &(kind, text)) in ops.iter().enumerate() {
        if !keep[i] {
            if !out.is_empty() {
                skipped = true;
            }
            continue;
        }
        if skipped {
            out.push("...".to_string());
            skipped = false;
        }
        if text.is_empty() {
            out.push(if kind == ' ' { String::new() } else { kind.to_string() });
        } else {
            out.push(format!("{kind} {text}"));
        }
    }

    out.join("\n")
}

fn diff_middle<'a>(a: &[&'a str], b: &[&'a str], out: &mut Vec<(char, &'a str)>) {
    if a.len().saturating_mul(b.len()) > 2_000_000 {
        for line in a {
            out.push(('-', line));
        }
        for line in b {
            out.push(('+', line));
        }
        return;
    }

    let (m, n) = (a.len(), b.len());
    let mut dp = vec![vec![0u32; n + 1]; m + 1];

    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if a[i] == b[j] { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }

    let (mut i, mut j) = (0, 0);
    while i < m || j < n {
        if i < m && j < n && a[i] == b[j] {
            out.push((' ', a[i]));
            i += 1;
            j += 1;
        } else if i < m && (j == n || dp[i + 1][j] >= dp[i][j + 1]) {
            out.push(('-', a[i]));
            i += 1;
        } else {
            out.push(('+', b[j]));
            j += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(value: &str, prefix: &str) {
        let src = format!("{prefix}\"\"");
        let lit = format_literal(value, &src, prefix.len());
        let program = format!("let x = {lit}\n");
        let (file, errors) = parse_file(&program);
        assert!(errors.is_empty(), "parse errors for {value:?}:\n{program}\n{errors:?}");
        let Stmt::Let { value: Expr { kind: ExprKind::Str(parts), .. }, .. } = &file.items[0] else {
            panic!("not a string literal:\n{program}");
        };
        let mut decoded = String::new();
        for p in parts {
            let StrPart::Text(t) = p else { panic!("unexpected hole in:\n{program}") };
            decoded.push_str(t);
        }
        assert_eq!(decoded, value, "round trip mismatch for {value:?}:\n{program}");
    }

    #[test]
    fn literals_round_trip_through_parser() {
        let cases = [
            "",
            "hello",
            "\"quotes\" and \\backslash\\",
            "#{hole} and # not a hole and \\#{escaped}",
            "tabs\there\tand\r\ncarriage\0null\u{1}ctrl",
            "only trailing\n",
            "\nonly leading",
            "\n",
            "\n\n",
            "line 1\nline 2",
            "line 1\nline 2\n",
            "line 1\n\nline 3",
            "  indented 1\n  indented 2",
            "a\n  \nb",
            "éßıİ漢😀\n日本語 \"#{x}\" \\\t",
        ];
        for case in cases {
            round_trip(case, "  Test.record x ");
            round_trip(case, "    ");
        }
    }

    #[test]
    fn diff_shows_trailing_newline_change() {
        assert_eq!(diff_lines("hello", "hello\n"), "  hello\n+");
        assert_eq!(diff_lines("hello\n", "hello"), "  hello\n-");
        assert_eq!(diff_lines("", "hello"), "+ hello");
        assert_eq!(diff_lines("hello", ""), "- hello");
    }
}
