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
//! - `NOZOMI_FUZZ_ONLY`: only one kind of program: `any`, `lent`, `plain`, `chains`, `closures`,
//!   `own`, `ends` or `replaced`
//! - `NOZOMI_FUZZ_SHOW`: print generated batches, and don't run them if it is `only`

mod common;

use common::gen::{shrink_source, Batch};
use common::interpret::{interpreted, stopped, Ran};
use common::plain::constants_as_variables;
use common::programs::{format_build_error, refused, run_binary};
use common::{install_panic_hook, run_catching, setting};
use nozomi_compiler::build::{build, check, check_to_run, to_rust, BuildError, ToRun};
use nozomi_compiler::disk::for_test;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DEFAULT_SEED: u64 = 1;
const DEFAULT_BATCHES: usize = 8;
const KINDS: [&str; 8] = ["any", "lent", "plain", "chains", "closures", "own", "ends", "replaced"];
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
        match run_catching("fuzz-torust".into(), CHECK_TIMEOUT, move || {
            (to_rust("main.nz", &src2).is_ok(), check_to_run("main.nz", &src2, false).is_ok())
        }) {
            Ok(Ok((true, _))) => {
                return Some((
                    "build-accepted-invalid".into(),
                    "check rejected program, but to_rust accepted it".into(),
                ));
            }
            Ok(Ok((_, true))) => {
                return Some(("run-accepted-invalid".into(), "check rejected program, but `run` accepts it".into()));
            }
            Ok(Err((at, msg))) => return Some(("to-rust-panic".into(), format!("panic at {at}: {msg}"))),
            Err(()) => return Some(("to-rust-timeout".into(), "to_rust timed out".into())),
            Ok(Ok(_)) => return None,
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

    let checked = check_to_run("main.nz", source, false).ok().filter(|run| run.engine.is_ok())?.into();
    compare_runs(&checked, &[], &Built { code: exe_code, out: exe_out, err: exe_err }, &mut Stats::default())
}

/// What a built program did.
struct Built {
    code: Option<i32>,
    out: String,
    err: String,
}

/// `nozomi run` has to do the same as the built program, and what stops it has the same text and the
/// same place.
fn compare_runs(checked: &Arc<ToRun>, args: &[String], built: &Built, stats: &mut Stats) -> Option<(String, String)> {
    stats.interpreted += 1;

    match caught("run", checked, args) {
        Ok(ran) => differs(ran, checked, built),
        Err(bug) => Some(bug),
    }
}

/// `check` says of a constant that it can't be made if the same value in a variable stops the
/// program, and only then.
fn constants_differ(batch: &Batch, i: usize, stats: &mut Stats) -> Option<(String, String, String)> {
    let variables = constants_as_variables(&batch.funs[i])?;
    let program = check_to_run("main.nz", &variables, false).ok().filter(|program| program.engine.is_ok())?;
    let why = |message: &str| message.split(" (").next().unwrap_or_default().to_string();

    let stopped = match caught("constant", &program.into(), &[]) {
        Ok((result, _)) => result.err().map(|e| why(&e.msg)),
        Err((kind, detail)) => return Some((kind, detail, variables)),
    };
    let source = batch.assemble(&[i]);
    let said: Vec<String> = match check("main.nz", &source) {
        Err(BuildError::Program(errors, _)) if errors.iter().all(|e| e.code == "const-stops") => {
            errors.iter().filter_map(|e| e.message.strip_prefix("this constant can't be made: ").map(why)).collect()
        }
        // Something else is wrong with it.
        Err(_) => return None,
        Ok(_) => Vec::new(),
    };
    stats.constants += 1;
    stats.stopped += !said.is_empty() as usize;
    let is_same = stopped.as_ref().map_or(said.is_empty(), |why| said.contains(why));
    let detail = format!("check: {said:?}\na variable: {stopped:?}\n{variables}");
    (!is_same).then(|| ("constant-diff".into(), detail, source))
}

fn caught(what: &str, program: &Arc<ToRun>, args: &[String]) -> Result<Ran, (String, String)> {
    let (program, args) = (program.clone(), args.to_vec());

    match run_catching(format!("fuzz-{what}"), RUN_TIMEOUT, move || interpreted(&program, &args)) {
        Ok(Ok(ran)) => Ok(ran),
        Ok(Err((at, msg))) => Err((format!("{what}-panic"), format!("panic at {at}: {msg}"))),
        Err(()) => Err((format!("{what}-timeout"), "it ran for too long".into())),
    }
}

fn differs((result, out): Ran, checked: &ToRun, built: &Built) -> Option<(String, String)> {
    let error = result.as_ref().err().map(|e| stopped(checked, e)).unwrap_or_default();

    if result.is_ok() != (built.code == Some(0)) {
        return Some((
            "run-exit-code-diff".into(),
            format!(
                "run: {error:?}, built: {:?}\nrun_out={out:?}\nexe_out={:?}\nexe_err={:?}",
                built.code, built.out, built.err
            ),
        ));
    }

    // What it printed before it stopped counts too.
    if out != built.out {
        return Some(("run-stdout-diff".into(), format!("run_out:\n{out}\n--- exe_out:\n{}", built.out)));
    }

    (error != built.err).then(|| ("run-error-diff".into(), format!("run:\n{error}\n--- built:\n{}", built.err)))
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

/// What `NOZOMI_FUZZ_ONLY` says, or all kinds in turn. Also how many of its functions should
/// at least be right: some kinds are often wrong on purpose.
fn batch(seed: u64) -> (Batch, usize) {
    let only = std::env::var("NOZOMI_FUZZ_ONLY").ok();

    // One further in each round, so that a kind gets odd and even seeds: some do other things with them.
    let at = seed.wrapping_sub(1) as usize;
    let kind = KINDS[at.wrapping_add(at / KINDS.len()) % KINDS.len()];

    match only.as_deref().unwrap_or(kind) {
        "lent" => (Batch::lent(seed, FUNS_PER_BATCH), FUNS_PER_BATCH / 4),
        "plain" => (Batch::plain(seed, FUNS_PER_BATCH), FUNS_PER_BATCH / 2),
        "chains" => (Batch::chains(seed, FUNS_PER_BATCH), FUNS_PER_BATCH / 2),
        "own" => (Batch::own(seed, FUNS_PER_BATCH), FUNS_PER_BATCH / 2),
        "ends" => (Batch::ends(seed, FUNS_PER_BATCH), FUNS_PER_BATCH / 2),
        "replaced" => (Batch::replaced(seed, FUNS_PER_BATCH), FUNS_PER_BATCH / 2),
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

    for &i in &all {
        if let Some((kind, detail, source)) = constants_differ(&batch, i, stats) {
            return Some(Bug { kind, detail, source });
        }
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

    // One function that needs a build is no reason to leave out the others.
    let to_run = |source: &str| check_to_run("main.nz", source, false).ok().filter(|run| run.engine.is_ok());
    let together = to_run(&clean_source).map(Arc::new);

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

        let built = Built { code: exe_code, out: exe_out, err: exe_err };

        let found = match &together {
            Some(all) => compare_runs(all, &args, &built, stats),
            None => to_run(&batch.assemble(&[fn_idx])).and_then(|one| compare_runs(&one.into(), &[], &built, stats)),
        };

        if let Some((kind, detail)) = found {
            let source = shrink(batch.assemble(&[fn_idx]), &kind, work);
            return Some(Bug { kind, detail, source });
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
    /// The functions with constants, and how many of them have one that stops.
    constants: usize,
    stopped: usize,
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
        "fuzzer ran {done_batches} batches ({generated} generated, {} check-clean, {} built, {} interpreted, {} with constants, {} of them stop) in {:.1}s, {} finding(s)",
        stats.checked_ok,
        stats.batches_built,
        stats.interpreted,
        stats.constants,
        stats.stopped,
        started.elapsed().as_secs_f64(),
        findings.len()
    );
    assert!(findings.is_empty(), "fuzzer found {} bug(s):\n\n{}", findings.len(), findings.join("\n\n"));
    assert!(
        stats.checked_ok >= stats.wanted,
        "too few generated functions passed check: {} of {generated}",
        stats.checked_ok
    );
    // What `nozomi run` builds isn't compared.
    assert!(
        stats.batches_built == 0 || stats.interpreted * 3 >= stats.checked_ok,
        "only {} of {} functions ran without a build",
        stats.interpreted,
        stats.checked_ok
    );
}
