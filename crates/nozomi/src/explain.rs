//! `nozomi explain <code>`: what an error or a warning means, and how to solve it.

use std::path::PathBuf;
use std::process::ExitCode;

/// The pages, by code.
const PAGES: &[(&str, &str)] = &[
    ("wrong-test", include_str!("../explain/wrong-test.md")),
    ("annotation-needed", include_str!("../explain/annotation-needed.md")),
    ("atomic-ordering", include_str!("../explain/atomic-ordering.md")),
    ("double-slash", include_str!("../explain/double-slash.md")),
    ("lock-while-waiting", include_str!("../explain/lock-while-waiting.md")),
    ("atomic-type", include_str!("../explain/atomic-type.md")),
    ("await-outside-async", include_str!("../explain/await-outside-async.md")),
    ("blocking-wait", include_str!("../explain/blocking-wait.md")),
    ("backend", include_str!("../explain/backend.md")),
    ("bool-comparison", include_str!("../explain/bool-comparison.md")),
    ("borrow-conflict", include_str!("../explain/borrow-conflict.md")),
    ("borrow-outlives-value", include_str!("../explain/borrow-outlives-value.md")),
    ("c-library", include_str!("../explain/c-library.md")),
    ("changed-copy", include_str!("../explain/changed-copy.md")),
    ("const-call", include_str!("../explain/const-call.md")),
    ("const-stops", include_str!("../explain/const-stops.md")),
    ("data-race", include_str!("../explain/data-race.md")),
    ("drop-by-hand", include_str!("../explain/drop-by-hand.md")),
    ("duplicate-name", include_str!("../explain/duplicate-name.md")),
    ("field-method-clash", include_str!("../explain/field-method-clash.md")),
    ("float-equality", include_str!("../explain/float-equality.md")),
    ("foreign-impl", include_str!("../explain/foreign-impl.md")),
    ("endless-loop", include_str!("../explain/endless-loop.md")),
    ("endless-type", include_str!("../explain/endless-type.md")),
    ("format-spec", include_str!("../explain/format-spec.md")),
    ("interface-mismatch", include_str!("../explain/interface-mismatch.md")),
    ("jump-in-par-for", include_str!("../explain/jump-in-par-for.md")),
    ("last-return", include_str!("../explain/last-return.md")),
    ("memory-leak", include_str!("../explain/memory-leak.md")),
    ("missing-impl", include_str!("../explain/missing-impl.md")),
    ("missing-method", include_str!("../explain/missing-method.md")),
    ("missing-module", include_str!("../explain/missing-module.md")),
    ("missing-mut-borrow", include_str!("../explain/missing-mut-borrow.md")),
    ("missing-type", include_str!("../explain/missing-type.md")),
    ("move-out-of-borrow", include_str!("../explain/move-out-of-borrow.md")),
    ("named-nothing", include_str!("../explain/named-nothing.md")),
    ("needless-borrow", include_str!("../explain/needless-borrow.md")),
    ("needless-clone", include_str!("../explain/needless-clone.md")),
    ("needs-unsafe", include_str!("../explain/needs-unsafe.md")),
    ("no-dyn", include_str!("../explain/no-dyn.md")),
    ("no-main", include_str!("../explain/no-main.md")),
    ("non-canonical", include_str!("../explain/non-canonical.md")),
    ("non-exhaustive", include_str!("../explain/non-exhaustive.md")),
    ("not-for-c", include_str!("../explain/not-for-c.md")),
    ("not-for-rust", include_str!("../explain/not-for-rust.md")),
    ("not-mutable", include_str!("../explain/not-mutable.md")),
    ("outside-loop", include_str!("../explain/outside-loop.md")),
    ("package", include_str!("../explain/package.md")),
    ("plain-braces", include_str!("../explain/plain-braces.md")),
    ("private", include_str!("../explain/private.md")),
    ("rust-crate", include_str!("../explain/rust-crate.md")),
    ("self-comparison", include_str!("../explain/self-comparison.md")),
    ("shadow-type-change", include_str!("../explain/shadow-type-change.md")),
    ("statement-beside-main", include_str!("../explain/statement-beside-main.md")),
    ("statement-in-module", include_str!("../explain/statement-in-module.md")),
    ("stopped-without-error", include_str!("../explain/stopped-without-error.md")),
    ("syntax", include_str!("../explain/syntax.md")),
    ("type-mismatch", include_str!("../explain/type-mismatch.md")),
    ("typed-hole", include_str!("../explain/typed-hole.md")),
    ("undefined-behaviour", include_str!("../explain/undefined-behaviour.md")),
    ("unknown-name", include_str!("../explain/unknown-name.md")),
    ("unknown-type", include_str!("../explain/unknown-type.md")),
    ("unmet-expect", include_str!("../explain/unmet-expect.md")),
    ("unreachable-arm", include_str!("../explain/unreachable-arm.md")),
    ("unreachable-code", include_str!("../explain/unreachable-code.md")),
    ("unsupported", include_str!("../explain/unsupported.md")),
    ("unused-future", include_str!("../explain/unused-future.md")),
    ("unused-function", include_str!("../explain/unused-function.md")),
    ("unused-mut", include_str!("../explain/unused-mut.md")),
    ("unused-result", include_str!("../explain/unused-result.md")),
    ("unused-use", include_str!("../explain/unused-use.md")),
    ("unused-variable", include_str!("../explain/unused-variable.md")),
    ("use-after-move", include_str!("../explain/use-after-move.md")),
    ("wait-in-handler", include_str!("../explain/wait-in-handler.md")),
    ("whole-map", include_str!("../explain/whole-map.md")),
    ("wildcard-match", include_str!("../explain/wildcard-match.md")),
];

fn last_error() -> PathBuf {
    nozomi_compiler::rust_crates::cache().join("last-error.txt")
}

/// Keep an error or warning for `nozomi explain --last`.
pub fn remember(code: &str, text: &str) {
    let file = last_error();
    // Without it, only `--last` is missing.
    let _ = std::fs::create_dir_all(file.parent().unwrap());
    let _ = std::fs::write(file, format!("{code}\n{text}"));
}

/// The last error, in the user's own code, before what it means in general.
fn last() -> ExitCode {
    let kept = std::fs::read_to_string(last_error()).unwrap_or_default();
    let Some((code, text)) = kept.split_once('\n') else {
        eprintln!("there was no error yet");
        return ExitCode::FAILURE;
    };
    println!("{text}");
    command(&[code.to_string()])
}

pub fn command(args: &[String]) -> ExitCode {
    let [code] = args else {
        println!("usage: nozomi explain --last, or nozomi explain <code> with one of:");
        PAGES.iter().for_each(|(code, _)| println!("  {code}"));
        return if args.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    };

    if code == "--last" {
        return last();
    }

    // `nozomi explain "error[use-after-move]"` is easy to copy.
    let code = code.trim_start_matches("error[").trim_start_matches("warning[").trim_end_matches(']');

    match PAGES.iter().find(|p| p.0 == code) {
        Some((code, text)) => {
            println!("# {code}\n\n{}", text.trim_end());
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("there is no error or warning `{code}`: `nozomi explain` lists them");
            ExitCode::FAILURE
        }
    }
}
