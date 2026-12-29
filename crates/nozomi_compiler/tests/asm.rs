//! `nozomi asm` shows the instructions that are really in the program of `nozomi build`.
#![cfg(target_os = "macos")]

use nozomi_compiler::asm::assembly;
use nozomi_compiler::build::{build, BuildError};
use nozomi_compiler::disk::for_test;
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

/// The names of the instructions in each function of a program, as another tool reads them.
fn in_program(program: &Path) -> Vec<Vec<String>> {
    let out = Command::new("otool").arg("-tV").arg(program).output().unwrap();
    let mut functions: Vec<Vec<String>> = Vec::new();

    for line in String::from_utf8(out.stdout).unwrap().lines() {
        match line.split_once('\t') {
            Some((_, instruction)) => functions.last_mut().unwrap().push(name(instruction)),
            None => functions.push(Vec::new()),
        }
    }

    functions
}

fn name(instruction: &str) -> String {
    instruction.split_ascii_whitespace().next().unwrap().to_string()
}

fn show(e: BuildError) -> String {
    match e {
        BuildError::Program(errors, _) => errors[0].message.clone(),
        BuildError::Tool(m) | BuildError::Elsewhere(m) => m,
    }
}

/// With `rustc --emit=asm`, `main` had other instructions in both of these.
#[test]
fn it_shows_what_is_in_the_program() {
    for file in ["benches/chains.nz", "examples/ids/ids.nz"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(file).to_string_lossy().into_owned();
        let source = std::fs::read_to_string(&path).unwrap();
        let work = for_test("asm");
        let made = assembly(&path, &source, &work.join("asm")).map_err(show).unwrap();
        build(&path, &source, &work, &work.join("program"), true).map_err(show).unwrap();
        let real = in_program(&work.join("program"));
        assert!(made.code.iter().flat_map(|c| &c.instructions).any(|i| !i.from.is_empty()), "{file}");

        for code in &made.code {
            let shown: Vec<String> = code.instructions.iter().map(|i| name(&i.text)).collect();
            assert!(real.contains(&shown), "{file}: `{}` with {} instructions", code.name, shown.len());
        }
    }
}

/// LLVM took registers apart when a loop went on with its last results: into single numbers, or
/// into pieces of 4 and 8 bytes. A CRC-32 took 1.7 times as many cycles.
#[cfg(target_arch = "aarch64")]
#[test]
fn loops_keep_whole_registers() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/programs/lanes_in_loops.nz");
    let source = std::fs::read_to_string(path).unwrap();
    let made = assembly(path, &source, &for_test("asm-lanes")).map_err(show).unwrap();
    let steps: HashSet<&str> = source.lines().map(str::trim).filter(|line| line.starts_with("x = ")).collect();
    let mut seen = HashSet::new();

    for i in made.code.iter().flat_map(|c| &c.instructions) {
        // The first one of the file: the others are the calls around it.
        let own = i.from.iter().map(|at| made.sources.locate(at)).find(|(file, ..)| *file == path);
        let step = own.and_then(|(_, text, at)| steps.iter().find(|step| text[at.start..].starts_with(**step)));
        let Some(step) = step else { continue };
        assert!(is_whole(&name(&i.text)), "`{}` in `{step}`", i.text);
        seen.insert(*step);
    }

    assert_eq!(seen, steps);
}

/// Does an instruction such as `eor.16b` leave no part of a register alone?
fn is_whole(name: &str) -> bool {
    let (does, on) = name.split_once('.').unwrap_or((name, ""));
    let calculates =
        ["add", "sub", "mul", "madd", "and", "bic", "orr", "orn", "eor", "eon", "lsr", "lsl"].contains(&does);
    let is_move = ["fmov", "umov", "smov", "ins"].contains(&does);

    match on {
        "16b" | "8h" | "4s" | "2d" => true,
        // One number of a register.
        "b" | "h" | "s" | "d" => false,
        _ => !calculates && !is_move,
    }
}
