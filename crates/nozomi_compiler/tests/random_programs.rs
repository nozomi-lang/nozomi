//! Differential fuzzer: generates typed Nozomi programs heavily weighted toward
//! stored closures, closures that lend, borrows in values, and futures, then checks that `check`,
//! `run`, and `build` agree (same acceptance, same output, same exit status,
//! no `rustc` error, no compiler panic, and termination within a time limit).
//!
//! Many functions are batched into one program so `rustc` runs once per batch.
//! Any failure is isolated to one function and shrunk automatically.
//!
//! Environment variables:
//! - `NOZOMI_FUZZ_SEED`: starting seed (default `1`)
//! - `NOZOMI_FUZZ_BATCHES`: number of batches to run (default `8`)
//! - `NOZOMI_FUZZ_SECONDS`: run continuously with incrementing seeds for this many seconds
//! - `NOZOMI_FUZZ_CONTINUE`: if set, keep running after a find and report all distinct finds at the end
//! - `NOZOMI_FUZZ_ONLY`: only one kind of program: `any`, `lent` or `closures`
//! - `NOZOMI_FUZZ_SHOW`: print generated batches, and don't run them if it is `only`

mod common;

use common::gen::{shrink_source, Batch};
use common::{install_panic_hook, run_catching, setting};
use nozomi_compiler::build::{build, check, check_to_run, to_rust, BuildError, ToRun};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::disk::for_test;
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::link::Sources;
use nozomi_compiler::must_build::{must_build, uses_tasks};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const DEFAULT_SEED: u64 = 1;
const DEFAULT_BATCHES: usize = 8;
const FUNS_PER_BATCH: usize = 20;
const CHECK_TIMEOUT: Duration = Duration::from_secs(120);
const BUILD_TIMEOUT: Duration = Duration::from_secs(120);
const RUN_TIMEOUT: Duration = Duration::from_secs(60);
const SHRINK_BUDGET: Duration = Duration::from_secs(15);

#[derive(Debug)]
struct Bug {
    kind: String,
    detail: String,
    source: String,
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

/// Run a compiled binary with a timeout, killing it if it hangs.
fn run_binary(bin: &Path, args: &[String], timeout: Duration) -> Result<(Option<i32>, String, String), String> {
    let mut child = Command::new(bin)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn binary: {e}"))?;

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
                    return Err(format!("binary timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Check a single standalone program (`let main () = ...`) for any bug.
fn test_standalone(source: &str, work: &Path) -> Option<(String, String)> {
    let src_owned = source.to_string();
    let chk = match run_catching("fuzz-check".into(), CHECK_TIMEOUT, move || check("main.nz", &src_owned)) {
        Ok(Ok(res)) => res,
        Ok(Err((at, msg))) => return Some(("check-panic".into(), format!("panic at {at}: {msg}"))),
        Err(()) => return Some(("check-timeout".into(), "check timed out".into())),
    };

    if chk.is_err() {
        let src2 = source.to_string();
        match run_catching("fuzz-torust".into(), CHECK_TIMEOUT, move || to_rust("main.nz", &src2)) {
            Ok(Ok(Ok(_))) => {
                return Some((
                    "build-accepted-invalid".into(),
                    "check rejected program, but to_rust accepted it".into(),
                ));
            }
            Ok(Err((at, msg))) => return Some(("to-rust-panic".into(), format!("panic at {at}: {msg}"))),
            Err(()) => return Some(("to-rust-timeout".into(), "to_rust timed out".into())),
            Ok(Ok(Err(_))) => return None,
        }
    }

    let bin = work.join("prog");
    let _ = std::fs::remove_file(&bin);
    let src3 = source.to_string();
    let work_owned = work.to_path_buf();
    let bin_owned = bin.clone();
    let bld = match run_catching("fuzz-build".into(), BUILD_TIMEOUT, move || {
        build("main.nz", &src3, &work_owned, &bin_owned, false)
    }) {
        Ok(Ok(res)) => res,
        Ok(Err((at, msg))) => return Some(("build-panic".into(), format!("panic at {at}: {msg}"))),
        Err(()) => return Some(("build-timeout".into(), "build timed out".into())),
    };

    if let Err(e) = bld {
        return Some(("build-failed-after-check".into(), format_build_error(e)));
    }

    let (exe_code, exe_out, exe_err) = match run_binary(&bin, &[], RUN_TIMEOUT) {
        Ok(v) => v,
        Err(msg) => return Some(("exe-timeout".into(), msg)),
    };
    if exe_code.is_none() {
        return Some(("exe-signal".into(), format!("binary terminated by signal\nstderr: {exe_err}")));
    }

    let Ok(ToRun { file, facts, uses_rust, changes_copy, .. }) = check_to_run("main.nz", source, false) else {
        return None;
    };
    if uses_rust || changes_copy || must_build(&file) || uses_tasks(&file) {
        return None;
    }

    let interp = match run_catching("fuzz-run".into(), RUN_TIMEOUT, move || {
        let (res, out) = run_checked(&file, vec![], Output::Capture(String::new()), facts);
        let Output::Capture(said) = out else { unreachable!() };
        (res.map_err(|e| e.msg), said)
    }) {
        Ok(Ok(v)) => v,
        Ok(Err((at, msg))) => return Some(("run-panic".into(), format!("interpreter panic at {at}: {msg}"))),
        Err(()) => return Some(("run-timeout".into(), "interpreter timed out".into())),
    };

    let (run_res, run_out) = interp;
    let run_ok = run_res.is_ok();
    let exe_ok = exe_code == Some(0);
    if run_ok != exe_ok {
        return Some((
            "exit-code-diff".into(),
            format!(
                "run_ok={run_ok} (err={:?}), exe_code={exe_code:?}\nrun_out={run_out:?}\nexe_out={exe_out:?}\nexe_err={exe_err:?}",
                run_res.err()
            ),
        ));
    }
    if run_ok && run_out != exe_out {
        return Some(("stdout-diff".into(), format!("run_out:\n{run_out}\n--- exe_out:\n{exe_out}")));
    }
    None
}

fn shrink(initial: String, expected_kind: &str, work: &Path) -> String {
    shrink_source(
        initial,
        SHRINK_BUDGET,
        true,
        |cand| matches!(test_standalone(cand, work), Some((k, _)) if k == expected_kind),
    )
}

fn bisect_function(batch: &Batch, indices: &[usize], fails: impl Fn(&str) -> bool) -> usize {
    let mut cur = indices.to_vec();
    while cur.len() > 1 {
        let mid = cur.len() / 2;
        let left = &cur[..mid];
        let right = &cur[mid..];
        if fails(&batch.assemble(left)) {
            cur = left.to_vec();
        } else if fails(&batch.assemble(right)) {
            cur = right.to_vec();
        } else {
            break;
        }
    }
    cur[0]
}

/// The numbers of the functions that these errors are in.
fn refused(source: &str, errors: &[CheckError], sources: &Sources) -> BTreeSet<usize> {
    let number = |line: &str| -> Option<usize> {
        let rest = line.strip_prefix("let f").or_else(|| line.strip_prefix("let async f"))?;
        rest.split_whitespace().next()?.parse().ok()
    };
    let starts: Vec<_> = source.lines().enumerate().filter_map(|(i, l)| Some((i + 1, number(l)?))).collect();
    let function = |e: &CheckError| {
        let (_, text, at) = sources.locate(&e.span);
        let line = nozomi_compiler::line_col(text, at.start).0;
        starts.iter().rev().find(|s| s.0 <= line).map(|s| s.1)
    };
    errors.iter().filter_map(function).collect()
}

/// What `NOZOMI_FUZZ_ONLY` says, or all kinds in turn. Also how many of its functions should
/// at least be right: the last two kinds are often wrong on purpose.
fn batch(seed: u64) -> (Batch, usize) {
    let only = std::env::var("NOZOMI_FUZZ_ONLY").ok();

    match only.as_deref().unwrap_or(["any", "lent", "any", "closures"][seed as usize % 4]) {
        "lent" => (Batch::lent(seed, FUNS_PER_BATCH), FUNS_PER_BATCH / 4),
        "closures" => (Batch::closures(seed, FUNS_PER_BATCH), FUNS_PER_BATCH / 4),
        _ => (Batch::generate(seed, FUNS_PER_BATCH), FUNS_PER_BATCH / 2),
    }
}

fn check_batch(seed: u64, work: &Path, stats: &mut Stats) -> Option<Bug> {
    let (batch, wanted) = batch(seed);
    stats.wanted += wanted;
    let all: Vec<usize> = (0..batch.funs.len()).collect();
    let source = batch.assemble(&all);

    if std::env::var("NOZOMI_FUZZ_SHOW").is_ok() {
        eprintln!("=== seed {seed} ===\n{source}");
    }

    if std::env::var("NOZOMI_FUZZ_SHOW").is_ok_and(|how| how == "only") {
        stats.checked_ok += all.len();
        return None;
    }

    let (mut clean_indices, mut clean_source) = (all, source);

    // The errors of one step of `check` hide those of the next, so it looks again.
    loop {
        let src_owned = clean_source.clone();
        let chk = match run_catching(format!("fuzz-check-{seed}"), CHECK_TIMEOUT, move || check("main.nz", &src_owned))
        {
            Ok(Ok(res)) => res,
            Ok(Err((at, msg))) => {
                let idx = bisect_function(&batch, &clean_indices, |s| {
                    let s = s.to_string();
                    matches!(run_catching("bisect".into(), CHECK_TIMEOUT, move || check("main.nz", &s)), Ok(Err(_)))
                });
                let shrunk = shrink(batch.assemble(&[idx]), "check-panic", work);
                return Some(Bug {
                    kind: "check-panic".into(),
                    detail: format!("panic at {at}: {msg}"),
                    source: shrunk,
                });
            }
            Err(()) => {
                let (kind, detail) = ("check-timeout".into(), "check timed out".into());
                return Some(Bug { kind, detail, source: clean_source });
            }
        };

        let (errors, sources) = match chk {
            Ok(_) => break,
            Err(BuildError::Program(errors, sources)) => (errors, sources),
            Err(e) => {
                if std::env::var("NOZOMI_FUZZ_SHOW").is_ok() {
                    eprintln!("  check BuildError: {}", format_build_error(e));
                }
                return None;
            }
        };

        if std::env::var("NOZOMI_FUZZ_SHOW").is_ok() {
            for e in errors.iter().take(10) {
                eprintln!("  check err: {} [{}]: {}", sources.place(&e.span), e.code, e.message);
            }
        }

        let bad = refused(&clean_source, &errors, &sources);
        let Some(&bad_idx) = bad.first() else { return None };
        let single = batch.assemble(&[bad_idx]);

        if let Some((kind, detail)) = test_standalone(&single, work) {
            let shrunk = shrink(single, &kind, work);
            return Some(Bug { kind, detail, source: shrunk });
        }

        clean_indices.retain(|i| !bad.contains(i));

        if clean_indices.is_empty() {
            return None;
        }

        clean_source = batch.assemble(&clean_indices);
    }

    stats.checked_ok += clean_indices.len();
    stats.batches_built += 1;

    let bin = work.join("batch_prog");
    let _ = std::fs::remove_file(&bin);
    let src_for_build = clean_source.clone();
    let work_owned = work.to_path_buf();
    let bin_owned = bin.clone();
    let bld = match run_catching(format!("fuzz-build-{seed}"), BUILD_TIMEOUT, move || {
        build("main.nz", &src_for_build, &work_owned, &bin_owned, false)
    }) {
        Ok(Ok(res)) => res,
        Ok(Err((at, msg))) => {
            let idx = bisect_function(
                &batch,
                &clean_indices,
                |s| matches!(test_standalone(s, work), Some((k, _)) if k == "build-panic"),
            );
            let shrunk = shrink(batch.assemble(&[idx]), "build-panic", work);
            return Some(Bug { kind: "build-panic".into(), detail: format!("panic at {at}: {msg}"), source: shrunk });
        }
        Err(()) => {
            return Some(Bug { kind: "build-timeout".into(), detail: "build timed out".into(), source: clean_source });
        }
    };

    if let Err(e) = bld {
        let detail = format_build_error(e);
        let idx = bisect_function(
            &batch,
            &clean_indices,
            |s| matches!(test_standalone(s, work), Some((k, _)) if k == "build-failed-after-check"),
        );
        let single = batch.assemble(&[idx]);
        let kind = "build-failed-after-check";
        let shrunk = shrink(single, kind, work);
        return Some(Bug { kind: kind.into(), detail, source: shrunk });
    }

    let checked_for_run = check_to_run("main.nz", &clean_source, false).ok();
    let can_interpret = checked_for_run
        .as_ref()
        .is_some_and(|tr| !tr.uses_rust && !tr.changes_copy && !must_build(&tr.file) && !uses_tasks(&tr.file));

    for (pos, &fn_idx) in clean_indices.iter().enumerate() {
        let args = if clean_indices.len() == 1 { vec![] } else { vec![pos.to_string()] };
        let (exe_code, exe_out, exe_err) = match run_binary(&bin, &args, RUN_TIMEOUT) {
            Ok(v) => v,
            Err(msg) => {
                let single = batch.assemble(&[fn_idx]);
                let shrunk = shrink(single, "exe-timeout", work);
                return Some(Bug { kind: "exe-timeout".into(), detail: msg, source: shrunk });
            }
        };
        if exe_code.is_none() {
            let single = batch.assemble(&[fn_idx]);
            let shrunk = shrink(single, "exe-signal", work);
            return Some(Bug {
                kind: "exe-signal".into(),
                detail: format!("terminated by signal\nstderr: {exe_err}"),
                source: shrunk,
            });
        }

        if can_interpret {
            stats.interpreted += 1;
            let tr = checked_for_run.as_ref().unwrap();
            let file_clone = tr.file.clone();
            let facts_clone = tr.facts.clone();
            let args_clone = args.clone();
            let interp = match run_catching(format!("fuzz-run-{seed}-{pos}"), RUN_TIMEOUT, move || {
                let (res, out) = run_checked(&file_clone, args_clone, Output::Capture(String::new()), facts_clone);
                let Output::Capture(said) = out else { unreachable!() };
                (res.map_err(|e| e.msg), said)
            }) {
                Ok(Ok(v)) => v,
                Ok(Err((at, msg))) => {
                    let single = batch.assemble(&[fn_idx]);
                    let shrunk = shrink(single, "run-panic", work);
                    return Some(Bug {
                        kind: "run-panic".into(),
                        detail: format!("interpreter panic at {at}: {msg}"),
                        source: shrunk,
                    });
                }
                Err(()) => {
                    let single = batch.assemble(&[fn_idx]);
                    let shrunk = shrink(single, "run-timeout", work);
                    return Some(Bug {
                        kind: "run-timeout".into(),
                        detail: "interpreter timed out".into(),
                        source: shrunk,
                    });
                }
            };

            let (run_res, run_out) = interp;
            let run_ok = run_res.is_ok();
            let exe_ok = exe_code == Some(0);
            if run_ok != exe_ok {
                let single = batch.assemble(&[fn_idx]);
                let detail = format!(
                    "run_ok={run_ok} (err={:?}), exe_code={exe_code:?}\nrun_out={run_out:?}\nexe_out={exe_out:?}\nexe_err={exe_err:?}",
                    run_res.err()
                );
                let shrunk = shrink(single, "exit-code-diff", work);
                return Some(Bug { kind: "exit-code-diff".into(), detail, source: shrunk });
            }
            if run_ok && run_out != exe_out {
                let single = batch.assemble(&[fn_idx]);
                let detail = format!("run_out:\n{run_out}\n--- exe_out:\n{exe_out}");
                let shrunk = shrink(single, "stdout-diff", work);
                return Some(Bug { kind: "stdout-diff".into(), detail, source: shrunk });
            }
        }
    }

    None
}

#[derive(Default)]
struct Stats {
    wanted: usize,
    checked_ok: usize,
    batches_built: usize,
    interpreted: usize,
}

#[test]
fn random_programs_agree_across_check_run_and_build() {
    install_panic_hook();
    let start_seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let max_seconds = setting("NOZOMI_FUZZ_SECONDS");
    let batches = setting("NOZOMI_FUZZ_BATCHES").map_or(DEFAULT_BATCHES, |n| n as usize);
    let keep_going = std::env::var("NOZOMI_FUZZ_CONTINUE").is_ok();

    let work = for_test(&format!("test-fuzz-{start_seed}-{}", std::process::id()));
    let started = Instant::now();
    let mut seed = start_seed;
    let mut done_batches = 0usize;
    let mut stats = Stats::default();
    let mut findings: Vec<String> = Vec::new();
    let mut seen_sources: BTreeSet<String> = BTreeSet::new();

    loop {
        if let Some(secs) = max_seconds {
            if started.elapsed() >= Duration::from_secs(secs) {
                break;
            }
        } else if done_batches >= batches {
            break;
        }

        if let Some(bug) = check_batch(seed, &work, &mut stats) {
            let cmd = format!(
                "NOZOMI_FUZZ_SEED={seed} NOZOMI_FUZZ_BATCHES=1 cargo test -p nozomi_compiler --test random_programs -- --nocapture"
            );
            let report = format!(
                "=== FIND ({}) with seed {seed} ===\n{}\nRepeat: `{cmd}`\n--- minimal program\n{}",
                bug.kind, bug.detail, bug.source
            );
            if seen_sources.insert(bug.source) {
                eprintln!("{report}");
                findings.push(report);
            }
            if !keep_going {
                break;
            }
        }

        seed += 1;
        done_batches += 1;
    }

    let _ = std::fs::remove_dir_all(&work);
    let _ = std::panic::take_hook();
    let generated = done_batches * FUNS_PER_BATCH;
    eprintln!(
        "fuzzer ran {done_batches} batches ({generated} generated, {} check-clean, {} built, {} interpreted) in {:.1}s, {} finding(s)",
        stats.checked_ok,
        stats.batches_built,
        stats.interpreted,
        started.elapsed().as_secs_f64(),
        findings.len()
    );
    assert!(findings.is_empty(), "fuzzer found {} bug(s):\n\n{}", findings.len(), findings.join("\n\n"));
    assert!(
        stats.checked_ok >= stats.wanted,
        "too few generated functions passed check: {} of {generated}",
        stats.checked_ok
    );
}
