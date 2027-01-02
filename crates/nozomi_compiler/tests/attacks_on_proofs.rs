//! Random programs that try to break what `ranges.rs` knows, see `common/proofs.rs`. A check that
//! is left out wrongly reads outside of a list, so each program runs in the interpreter and in
//! builds with other uses of the proofs. All have to print the same and stop at the same place:
//!
//! - a debug build says "a bug in the compiler" where a check was needed
//! - one that checks each claim says it where a number isn't what the proofs say, even if
//!   nothing goes wrong because of that
//! - with `NOZOMI_ATTACKS_ALL`, also a debug build without any proofs, and an optimized one
//!
//! Set `NOZOMI_ATTACKS_SEED` for other programs, `NOZOMI_ATTACKS` for more of them,
//! `NOZOMI_ATTACKS_ROUNDS` for so many seeds one after another, and `NOZOMI_ATTACKS_SHOW` to
//! print them. `NOZOMI_ATTACKS_ERRORS` shows why cases are refused.

mod common;

use common::{proofs, setting, Rng};
use nozomi_compiler::build::{build, check_to_run, BuildError, ToRun};
use nozomi_compiler::disk::{for_test, run_new};
use nozomi_compiler::eval::run_checked;
use nozomi_compiler::ranges::claims::{set_proofs, Proofs};
use nozomi_compiler::world::Output;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const CASES: usize = 150;
const INPUTS: [(i64, i64); 7] = [(0, 0), (1, 2), (3, 1), (5, 4), (2, 6), (-1, 255), (i64::MIN, i64::MAX)];

/// The program, and the case of each line.
fn program(cases: &[(usize, String)]) -> (String, Vec<usize>) {
    let mut text = String::from("let main (which: usize) (a: i64) (b: i64) =\n  match which with\n");
    cases.iter().for_each(|(i, _)| text += &format!("    | {i} -> case{i} a b\n"));
    text += "    | _ -> print \"no such case\"\n\n";
    let mut lines = vec![usize::MAX; text.lines().count() + 1];

    for (i, case) in cases {
        text += case;
        text.push('\n');
        lines.resize(text.lines().count() + 1, *i);
    }

    (text, lines)
}

/// Leaves out the cases that the compiler refuses.
fn checked(mut cases: Vec<(usize, String)>) -> (Vec<(usize, String)>, String, ToRun) {
    loop {
        let (source, lines) = program(&cases);

        let (errors, sources) = match check_to_run("main.nz", &source, false) {
            Ok(program) => return (cases, source, program),
            Err(BuildError::Program(errors, sources)) => (errors, sources),
            Err(BuildError::Tool(e) | BuildError::Elsewhere(e)) => panic!("{e}"),
        };
        let mut wrong = Vec::new();

        for e in &errors {
            let place = sources.place(&e.span);
            let line = place.split(':').nth(1).and_then(|n| n.parse::<usize>().ok());
            let case = line.and_then(|n| lines.get(n)).unwrap_or_else(|| panic!("{place}: {}", e.message));
            wrong.push(*case);

            if std::env::var("NOZOMI_ATTACKS_ERRORS").is_ok() {
                let text = source.lines().nth(line.unwrap_or(1) - 1).unwrap_or_default();
                println!("refused: {} | {}", e.message, text.trim());
            }
        }

        let count = cases.len();
        cases.retain(|c| !wrong.contains(&c.0));
        assert!(cases.len() < count, "an error in no case: {}", errors[0].message);
    }
}

/// Which cases the interpreter can run. In others it would change a copy, so `nozomi run` builds
/// them.
fn for_interpreter(cases: &[(usize, String)]) -> Vec<bool> {
    let part = |cases: &[(usize, String)]| -> Vec<bool> {
        let alone = cases.chunks(1).map(|case| check_to_run("main.nz", &program(case).0, false));
        alone.map(|program| program.is_ok_and(|p| !p.changes_copy)).collect()
    };
    std::thread::scope(|s| {
        let threads: Vec<_> = cases.chunks(cases.len().div_ceil(4)).map(|cases| s.spawn(move || part(cases))).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

fn built(source: &str, work: &Path, name: &str, proofs: Proofs, optimize: bool) -> PathBuf {
    let (folder, out) = (work.join(format!("{name}-work")), work.join(name));
    std::fs::create_dir_all(&folder).unwrap();
    set_proofs(proofs);

    if let Err(e) = build("main.nz", source, &folder, &out, optimize) {
        let shown = match e {
            BuildError::Tool(e) | BuildError::Elsewhere(e) => e,
            BuildError::Program(errors, sources) => {
                errors.iter().map(|e| format!("{}: {}\n", sources.place(&e.span), e.message)).collect()
            }
        };
        panic!("{name} doesn't build: {shown}\n{source}");
    }

    out
}

/// The error and the line. Who called what is in other tests, and in `xs[a |> f]` the interpreter
/// shows the start of the index, and a build its last call.
fn line_of(error: &str) -> String {
    let mut lines = error.lines();
    let (first, place) = (lines.next().unwrap_or_default(), lines.next().unwrap_or_default());
    let line = place.rsplit_once(':').map_or(place, |p| p.0);
    if first.is_empty() {
        String::new()
    } else {
        format!("{first}\n{line}\n")
    }
}

fn attack(seed: u64, count: usize, with_all: bool) {
    let mut rng = Rng::from_seed(seed);
    let cases: Vec<_> = (0..count).map(|i| (i, proofs::case(&mut rng, i))).collect();

    if std::env::var("NOZOMI_ATTACKS_SHOW").is_ok() {
        println!("{}", program(&cases).0);
    }

    let (cases, source, program) = checked(cases);
    let compared = if program.changes_copy { for_interpreter(&cases) } else { vec![true; cases.len()] };
    let work = for_test("test-attacks");
    let mut ways = vec![("usual", Proofs::Used, false), ("claims", Proofs::Claimed, false)];

    if with_all {
        ways.extend([("all-checks", Proofs::Left, false), ("optimized", Proofs::Used, true)]);
    }

    let programs: Vec<_> = ways.iter().map(|w| (w.0, built(&source, &work, w.0, w.1, w.2))).collect();
    set_proofs(Proofs::Used);

    let run = |args: &[String]| {
        let said = Output::Capture(String::new());
        let (code, said) = run_checked(&program.file, args.to_vec(), said, program.facts.clone());
        let Output::Capture(said) = said else { unreachable!() };
        let stopped = |e: nozomi_compiler::world::RtError| {
            line_of(&format!("error: {}\n --> {}\n", e.msg, program.sources.place(&e.span)))
        };
        (said, code.map_or_else(stopped, |_| String::new()))
    };
    let (next, stopped, wrong) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(Vec::new()));
    let all = cases.len() * INPUTS.len();
    let check_some = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);

        if i >= all {
            break;
        }

        let ((case, text), (a, b)) = (&cases[i / INPUTS.len()], INPUTS[i % INPUTS.len()]);
        let args = [case.to_string(), a.to_string(), b.to_string()];
        // More than one round of a `par for` can stop the program.
        let is_par = text.contains("par for");
        let expected = if compared[i / INPUTS.len()] { Some(run(&args)) } else { None };
        let mut results: Vec<(&str, (String, String))> = Vec::new();

        for (name, built) in &programs {
            let out = run_new(Command::new(built).args(&args)).unwrap();
            let (said, error) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            let error = line_of(&error);
            results.push((name, (said.into_owned(), error)));
        }

        let first = expected.unwrap_or_else(|| results[0].1.clone());
        stopped.fetch_add(!first.1.is_empty() as usize, Ordering::Relaxed);

        for (name, result) in results {
            let is_same = result == first || is_par && result.1.is_empty() == first.1.is_empty();

            if !is_same || result.1.contains("a bug in the compiler") {
                let (said, got) = (format!("{}{}", first.0, first.1), format!("{}{}", result.0, result.1));
                let line = result.1.trim_end().rsplit(':').next().and_then(|n| n.parse::<usize>().ok());
                let line = line.and_then(|n| source.lines().nth(n - 1)).unwrap_or_default();
                let head = format!("== seed {seed}, case {case} {a} {b}, {name}\n{line}");
                wrong
                    .lock()
                    .unwrap()
                    .push((*case, format!("{head}\n--- expected\n{said}--- got\n{got}--- of\n{text}")));
            }
        }
    };
    std::thread::scope(|s| (0..4).for_each(|_| drop(s.spawn(check_some))));
    let mut wrong = wrong.into_inner().unwrap();
    wrong.sort();
    // One input for each case is enough to see.
    wrong.dedup_by_key(|w| w.0);
    let shown: Vec<_> = wrong.into_iter().map(|w| w.1).collect();
    let stopped = stopped.into_inner();
    let of_interpreter = compared.iter().filter(|c| **c).count();
    println!(
        "seed {seed}: {} of {count} cases, {of_interpreter} in the interpreter, {all} runs, {stopped} of them stop",
        cases.len()
    );
    assert!(shown.is_empty(), "{} cases\n{}", shown.len(), shown.join("\n"));
    assert!(cases.len() > count / 3, "only {} of {count} cases are programs", cases.len());
    assert!((all / 10..all * 9 / 10).contains(&stopped), "{stopped} of {all} runs stop");
}

#[test]
fn no_proof_is_wrong() {
    let seed = setting("NOZOMI_ATTACKS_SEED").unwrap_or(1);
    let count = setting("NOZOMI_ATTACKS").map_or(CASES, |n| n as usize);

    for round in 0..setting("NOZOMI_ATTACKS_ROUNDS").unwrap_or(1) {
        attack(seed + round, count, std::env::var("NOZOMI_ATTACKS_ALL").is_ok());
    }
}
