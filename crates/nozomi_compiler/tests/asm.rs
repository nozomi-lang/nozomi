//! `nozomi asm` shows the instructions that are really in the program of `nozomi build`.
#![cfg(target_os = "macos")]

use nozomi_compiler::asm::assembly;
use nozomi_compiler::build::{build, BuildError};
use nozomi_compiler::disk::for_test;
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
