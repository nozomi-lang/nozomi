//! Has `rustc` work out what each `const` of a program needs of a crate, so that `nozomi check`
//! knows of one that stops. In the program these calls are in a `const { … }`.

use super::*;
use crate::check::CheckError;
use crate::constants::{cannot_use, MAKE_IN_MAIN, NOT_CONST};
use crate::disk::Work;
use crate::json::{parse, Json};
use crate::release::Options;
use crate::rust_crates::{cache, kept, Libraries, Path};
use crate::steps::step;
use std::process::Command;

const NAME: &str = "constants";

/// What `rustc` says about one of them: its number, the code of the mistake, and the message.
type Said = (usize, String, String);

pub fn check(p: &Program, sources: &crate::link::Sources, libraries: &Libraries) -> Vec<CheckError> {
    if p.rust_constants.is_empty() {
        return Vec::new();
    }

    let copied = HashSet::new();
    let mut printer = Printer::new(p, sources, &copied);
    let mut lines = String::from("#![allow(warnings)]\n");
    let mut errors = Vec::new();

    for (_, x) in &p.rust_constants {
        let Kind::Rust(f, xs) = &x.kind else { unreachable!("a call of a crate") };

        // A `&` in a constant can't lead to what a `Mutex` or an `Atomic` can change.
        match printer.constant_call(f, xs) {
            Some(call) => lines += &format!("const _: &dyn ::core::any::Any = &({call});\n"),
            None => {
                errors.push(not_known(x));
                lines.push('\n');
            }
        }
    }

    for (line, code, message) in step("constants", || answers(&lines, libraries)).unwrap_or_default() {
        // The first line isn't one of them.
        let Some((name, x)) = line.checked_sub(1).and_then(|i| p.rust_constants.get(i)) else { continue };
        errors.push(error(crate::link::short_name(name), x, &code, &message));
    }

    errors.sort_by_key(|e| e.span.start);
    errors.iter_mut().for_each(|e| crate::fix::constants::write_let(e, sources));
    errors
}

fn error(constant: &str, x: &Expr, code: &str, message: &str) -> CheckError {
    let why = match code {
        "E0080" => message.split_once("evaluation panicked: ").map_or(message, |(_, why)| why),
        "long_running_const_eval" => "it takes too long",
        "E0492" => return shared(x),
        _ => {
            let (label, help) = (Some(NOT_CONST.into()), Some(MAKE_IN_MAIN.into()));
            return CheckError { label, help, ..CheckError::new("const-call", &x.span, cannot_use(called(x))) };
        }
    };
    let label = Some(format!("`{constant}` is worked out before the program runs"));
    CheckError { label, ..CheckError::new("const-stops", &x.span, format!("this constant can't be made: {why}")) }
}
fn not_known(x: &Expr) -> CheckError {
    let message = format!("a `const` can't call `{}` with these values", called(x));
    let label = "only numbers, texts, lists of them and other values of Rust are there before the program runs";
    let (label, help) = (Some(label.into()), Some(MAKE_IN_MAIN.into()));
    CheckError { label, help, ..CheckError::new("const-call", &x.span, message) }
}
fn shared(x: &Expr) -> CheckError {
    let of = x.ty.to_string().replace("Rust.", "");
    let message = format!("a `const` can't have the type `{}`", of.rsplit('.').next().unwrap_or(&of));
    let label = Some("each use of the constant would have one of its own, so nobody sees a change".into());
    let help = Some(MAKE_IN_MAIN.into());
    CheckError { label, help, ..CheckError::new("const-call", &x.span, message) }
}
/// The name of what is called there.
fn called(x: &Expr) -> &str {
    match &x.kind {
        Kind::Rust(f, xs) => match &f.path {
            // An `unwrap` or `expect`.
            Path::Method(RustTy::Option(_), ..) => called(&xs[0]),
            Path::Free(name) | Path::Twice(name, _) | Path::Method(.., name) | Path::Variant(_, name) => {
                name.rsplit("::").next().unwrap()
            }
            _ => "this",
        },
        _ => "this",
    }
}

/// `rustc` needs a moment for it, so its answer is kept.
fn answers(lines: &str, libraries: &Libraries) -> Option<Vec<Said>> {
    let rust = crate::rust_crates::rust().ok()?;
    let place = crate::kept::place_for(lines, &Options::debug(), &rust.version, libraries);
    let folder = cache().join(NAME);
    let file = folder.join(place.file_name()?);

    let kept = kept::read(&file, lines);
    // It is used now.
    _ = kept.is_some() && crate::disk::use_now(&file);

    let text = kept.or_else(|| {
        let mut rustc = rust.rustc();
        libraries.add_to(&mut rustc);
        let text = ask(lines, rustc, &Work::new(NAME).folder)?;
        // If that fails, the next command asks again.
        _ = std::fs::create_dir_all(&folder).and_then(|_| kept::write(&file, &text, lines));
        crate::kept::remove_old(&folder);
        Some(text)
    })?;

    let said = |line: &str| {
        let mut parts = line.splitn(3, '\t');
        Some((parts.next()?.parse().ok()?, parts.next()?.into(), parts.next()?.into()))
    };
    Some(text.lines().filter_map(said).collect())
}

/// A line for each mistake: where it is, its code and what it is.
fn ask(lines: &str, mut rustc: Command, work: &std::path::Path) -> Option<String> {
    let file = work.join(format!("{NAME}.rs"));
    std::fs::write(&file, lines).ok()?;
    rustc.args(["--edition=2024", "--error-format=json", "--crate-type=lib", "--emit=metadata", "--out-dir"]);
    let out = rustc.arg(work).arg(&file).output().ok()?;
    let mut said = String::new();

    for message in String::from_utf8_lossy(&out.stderr).lines().filter_map(parse) {
        let code = message.has("code").and_then(|c| c.get("code")).and_then(Json::str);
        let spans = message.get("spans").map(Json::items).unwrap_or_default();
        let own = spans.iter().filter(|s| s.get("file_name").and_then(Json::str) == file.to_str());
        let line = own.filter_map(|s| s.get("line_start").and_then(Json::usize)).next();

        if let (Some(code), Some(line), Some(text)) = (code, line, message.get("message").and_then(Json::str)) {
            said += &format!("{}\t{code}\t{}\n", line - 1, text.lines().next().unwrap_or_default());
        }
    }

    (out.status.success() || !said.is_empty()).then_some(said)
}
