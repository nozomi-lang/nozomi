//! `nozomi asm` shows the instructions that are really in the program of `nozomi build`.
#![cfg(target_os = "macos")]

use nozomi_compiler::asm::{assembly, Instruction};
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

/// The eight answers for an `f64x8` are in four registers. LLVM looked them up in a table of all
/// four to ask for `.any`, and `mandelbrot` took a sixth more cycles.
#[cfg(target_arch = "aarch64")]
#[test]
fn any_of_eight_lanes_needs_no_table() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../benches/mandelbrot.nz");
    let source = std::fs::read_to_string(path).unwrap();
    let made = assembly(path, &source, &for_test("asm-any")).map_err(show).unwrap();
    let all: Vec<&str> = made.code.iter().flat_map(|c| &c.instructions).map(|i| i.text.as_str()).collect();
    assert!(all.iter().any(|text| text.starts_with("uzp1.4s")));
    assert!(!all.iter().any(|text| text.starts_with("tbl")));
}

/// A loop that pushes one item in each round first asks for the memory. That is a call, and what
/// Rust knew about the length has to last longer than it: `dot` checked each round again.
#[test]
fn a_length_is_known_after_a_loop_that_pushes() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../benches/dot.nz");
    let source = std::fs::read_to_string(path).unwrap();
    let made = assembly(path, &source, &for_test("asm-room")).map_err(show).unwrap();
    let all: Vec<&str> = made.code.iter().flat_map(|c| &c.instructions).map(|i| i.text.as_str()).collect();
    assert!(!all.is_empty() && !all.iter().any(|text| text.contains("out_of_bounds")));
}

/// The memory of a text or a Vector is given back in many places. What a large block needs is in
/// one function for all of them, or `rustc` has more to do for each place.
#[test]
fn a_large_block_is_given_back_in_one_place() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../benches/dot.nz");
    let source = std::fs::read_to_string(path).unwrap();
    let made = assembly(path, &source, &for_test("asm-large")).map_err(show).unwrap();
    let all: Vec<&str> = made.code.iter().flat_map(|c| &c.instructions).map(|i| i.text.as_str()).collect();
    assert!(all.iter().any(|text| text.contains("give_back")));
    assert!(!all.iter().any(|text| text.ends_with("_free")));
}

/// `{ order with … }` of a value that is moved changes only the new fields, where the value is: in
/// this loop, in a register. The other fields aren't copied, and nothing is freed.
#[cfg(target_arch = "aarch64")]
#[test]
fn a_record_update_stays_in_place() {
    let update = "order = { order with count: order.count ^ i, is_paid: order.id == i }";
    let source = format!(
        "struct Order
  id: u64
  notes: [u64; 16]
  name: String
  count: u64
  is_paid: bool

let main (n: u64) =
  let notes = [n, n, n, n, n, n, n, n, n, n, n, n, n, n, n, n]
  let mut order = Order {{ id: 1, notes, name: \"a\", count: 0, is_paid: false }}
  for i in 0..n
    {update}
  print \"#{{order.name}} #{{order.count}} #{{order.is_paid}} #{{order.notes[3]}}\"
"
    );
    let made = assembly("orders.nz", &source, &for_test("asm-update")).map_err(show).unwrap();
    let at = source.find(update).unwrap();
    let is_update = |i: &Instruction| i.from.iter().any(|from| (at..at + update.len()).contains(&from.start));
    let all = made.code.iter().flat_map(|c| &c.instructions).filter(|i| is_update(i));
    let all: Vec<&str> = all.map(|i| i.text.as_str()).collect();
    let uses_memory = |text: &&str| ["ld", "st", "bl"].iter().any(|start| text.starts_with(start));
    assert!(!all.is_empty() && !all.iter().any(uses_memory), "{}", all.join("\n"));
}

/// Which way a comparison goes can be a surprise each time. So a number that only counts how often
/// it is true is made from its answer, without a jump, though a NaN ends the program and a number
/// that gets too large does too.
#[cfg(target_arch = "aarch64")]
#[test]
fn counting_what_is_in_order_has_no_jumps() {
    let test = "if x <= 0.7 then n += 1";
    let source = format!(
        "let main (rounds: u64) =
  let (mut n, mut x) = (0u64, 0.5)
  for _ in 0..rounds
    x = x * 3.9 * (1.0 - x)
    {test}
  print n
"
    );
    let made = assembly("counts.nz", &source, &for_test("asm-counts")).map_err(show).unwrap();
    let at = source.find(test).unwrap();
    let is_test = |i: &Instruction| i.from.iter().any(|from| (at..at + test.len()).contains(&from.start));
    let all = made.code.iter().flat_map(|c| &c.instructions).filter(|i| is_test(i));
    let all: Vec<&str> = all.map(|i| i.text.as_str()).collect();
    let jumps = all.iter().filter(|text| text.starts_with("b.") && !text.starts_with("b.vs")).count();
    let chooses = all.iter().any(|text| text.starts_with("cs") || text.starts_with("cinc"));
    assert!(jumps == 0 && chooses, "{}", all.join("\n"));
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
