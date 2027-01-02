//! What the processor runs for a function: `nozomi asm`.
//!
//! This reads the program that `nozomi build` makes, with the tools that come with a linker.
//! `rustc --emit=asm` would be easier to read, but it divides a program in another way, and then
//! about one function in seven has other instructions than in the real one.

mod names;

use crate::ast::Span;
use crate::build::{build_to_read, BuildError, Translated, CRATE};
use crate::core::Program;
use crate::link::Sources;
use crate::lower::source_name;
use crate::release::arch;
use crate::rust::{in_source, File, Output};
use crate::toolchain::{find, Needs};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::ops::RangeInclusive;
use std::path::Path;
use std::process::Command;

pub struct Assembly {
    /// The names of the program's functions, without the library's, and where they are.
    pub functions: Vec<(String, Span)>,
    pub code: Vec<Code>,
    pub sources: Sources,
}

/// The instructions of one function. A generic one is there for each type that it is used with.
pub struct Code {
    /// `Order.total`, or `Blocks::give_list` for one of Rust.
    pub name: String,
    /// The function of the program that this is, also if it is a closure in it.
    pub of: Option<Span>,
    pub instructions: Vec<Instruction>,
}

pub struct Instruction {
    /// `L4c`, if there is a jump to it.
    pub label: Option<String>,
    pub text: String,
    /// The Nozomi code that it is for, and the calls around that if it was inlined.
    pub from: Vec<Span>,
}

/// The assembly of the program that this file belongs to. `rustc` works in the folder `work`.
pub fn assembly(path: &str, source: &str, work: &Path) -> Result<Assembly, BuildError> {
    let program = work.join("program");
    let (t, rust) = build_to_read(path, source, work, &program)?;
    let arch = find(Needs::Rustc).and_then(|rust| arch(&rust)).map_err(BuildError::Tool)?;
    let text = disassembled(&program, arch == "x86_64").map_err(BuildError::Tool)?;
    let mut found = functions(&text);
    // Rust's library has thousands that no code of the program is in.
    found.retain(|f| f.symbol.contains(CRATE));

    let addresses: Vec<u64> = found.iter().flat_map(|f| f.instructions.iter().map(|i| i.0)).collect();
    let lines = lines(&program, &addresses, work).map_err(BuildError::Tool)?;
    let mut places = Places::new(&t, &rust, work);
    let mut from: HashMap<u64, Vec<Span>> =
        addresses.into_iter().zip(lines).map(|(at, lines)| (at, places.all(&lines))).collect();

    let names = Names(&t.program);
    let mut code: Vec<Code> = found.iter().map(|f| names.code(f, &mut from)).collect();
    code.sort_by_key(|c| c.of.as_ref().map(|of| of.start));

    let is_library = |at: &Span| t.file.library.iter().any(|l| l.contains(&at.start));
    let own = t.program.fns.iter().filter(|f| !is_library(&f.span));
    let mut functions: Vec<_> = own.filter_map(|f| Some((f.written.clone()?, f.span.clone()))).collect();
    functions.sort_by_key(|f| f.1.start);
    functions.dedup();
    Ok(Assembly { functions, code, sources: t.sources })
}

/// A function as those tools show it.
struct Found<'a> {
    symbol: &'a str,
    /// The address of each instruction, and its text.
    instructions: Vec<(u64, &'a str)>,
}

impl Found<'_> {
    fn addresses(&self) -> RangeInclusive<u64> {
        let at = |i: Option<&(u64, &str)>| i.map_or(0, |i| i.0);
        at(self.instructions.first())..=at(self.instructions.last())
    }
}

fn disassembled(program: &Path, is_x86: bool) -> Result<String, String> {
    let (tool, args): (_, &[&str]) = match (cfg!(target_os = "macos"), is_x86) {
        // `objdump` doesn't know the newer instructions of ARM there, and `otool` no Intel syntax.
        (true, false) => ("otool", &["-tV"]),
        // With `--macho` it writes the same as `otool`.
        (true, true) => ("objdump", &["--macho", "-d", "--no-show-raw-insn", "-M", "intel"]),
        (false, false) => ("objdump", &["-d", "--no-show-raw-insn"]),
        (false, true) => ("objdump", &["-d", "--no-show-raw-insn", "-M", "intel"]),
    };

    output(Command::new(tool).args(args).arg(program))
}

/// For each address the line that it is for, and then the calls around that if it was inlined, as
/// `main.rs:12`.
fn lines(program: &Path, addresses: &[u64], work: &Path) -> Result<Vec<Vec<String>>, String> {
    let list = work.join("addresses");
    let text: String = addresses.iter().map(|at| format!("{at:#x}\n")).collect();
    std::fs::write(&list, text).map_err(|e| format!("cannot write to the build folder: {e}"))?;

    let all = if cfg!(target_os = "macos") {
        of_atos(output(Command::new("atos").args(["-i", "-fullPath", "-o"]).arg(program).arg("-f").arg(&list))?)
    } else {
        let list = std::fs::File::open(&list).map_err(|e| format!("cannot read the build folder: {e}"))?;
        of_addr2line(output(Command::new("addr2line").args(["-i", "-a", "-e"]).arg(program).stdin(list))?)
    };

    // Otherwise they would stand beside the wrong instructions.
    match all.len() == addresses.len() {
        true => Ok(all),
        false => Err(format!("cannot read the lines of {} instructions: there are {}", addresses.len(), all.len())),
    }
}

/// `main_01 (in program) (/tmp/main.rs:12)`, and an empty line after each address.
fn of_atos(text: String) -> Vec<Vec<String>> {
    let line = |l: &str| Some(l.rsplit_once(" (")?.1.strip_suffix(')')?.to_string());
    let text = text.strip_suffix("\n\n").unwrap_or(&text);
    text.split("\n\n").map(|all| all.lines().filter_map(line).collect()).collect()
}

/// The address, and then lines such as `/tmp/main.rs:12 (discriminator 3)`.
fn of_addr2line(text: String) -> Vec<Vec<String>> {
    let mut all: Vec<Vec<String>> = Vec::new();

    for line in text.lines() {
        match all.last_mut() {
            Some(last) if !line.starts_with("0x") => last.extend(line.split(" (").next().map(String::from)),
            _ => all.push(Vec::new()),
        }
    }

    all
}

fn output(command: &mut Command) -> Result<String, String> {
    let tool = command.get_program().to_string_lossy().into_owned();
    let help = match cfg!(target_os = "macos") {
        true => "`xcode-select --install` installs it",
        false => "it is in the package `binutils`",
    };
    let done = command
        .output()
        .map_err(|e| format!("cannot run `{tool}`, which `nozomi asm` needs: {e}\n   = help: {help}"))?;

    match done.status.success() {
        true => Ok(String::from_utf8_lossy(&done.stdout).into_owned()),
        false => Err(format!("`{tool}` failed: {}", String::from_utf8_lossy(&done.stderr).trim())),
    }
}

/// Reads `401136: push %rbp` below `0000000000401136 <main>:`. On a Mac there is only `_main:`,
/// and no colon after an address.
fn functions(text: &str) -> Vec<Found<'_>> {
    let mut all: Vec<Found> = Vec::new();

    for line in text.lines() {
        let instruction = line.split_once([':', '\t']).and_then(|(at, text)| Some((address(at.trim())?, text.trim())));

        match (instruction, all.last_mut()) {
            (Some((at, text)), Some(last)) if !text.is_empty() => last.instructions.push((at, text)),
            _ => {
                let Some(name) = line.strip_suffix(':') else { continue };
                let symbol = name.split_once(" <").map_or(name, |(_, name)| name.trim_end_matches('>'));
                all.push(Found { symbol, instructions: Vec::new() });
            }
        }
    }

    all
}

fn address(text: &str) -> Option<u64> {
    u64::from_str_radix(text.strip_prefix("0x").unwrap_or(text), 16).ok()
}

/// Finds the names in the source for those in the program.
struct Names<'a>(&'a Program);

impl Names<'_> {
    fn code(&self, found: &Found, from: &mut HashMap<u64, Vec<Span>>) -> Code {
        let mut labels = HashSet::new();
        let texts: Vec<_> = found.instructions.iter().map(|i| self.text(i.1, found, &mut labels)).collect();
        let instructions = found.instructions.iter().zip(texts).map(|((at, _), text)| Instruction {
            label: labels.contains(at).then(|| label(*at, found)),
            text,
            from: from.remove(at).unwrap_or_default(),
        });

        Code { name: self.shown(found.symbol), of: self.function(found.symbol), instructions: instructions.collect() }
    }

    /// `bl nz::flush`, with spaces after the name of the instruction. Notes the addresses in the
    /// function that it can jump to.
    fn text(&self, instruction: &str, inside: &Found, labels: &mut HashSet<u64>) -> String {
        let (instruction, comment) = without_comment(instruction);
        let Some((name, operands)) = instruction.split_once(char::is_whitespace) else { return instruction.into() };
        let mut text = format!("{name:<7} ");

        // `bl 0x10003f164 ; symbol stub for: _malloc`
        if let Some((_, symbol)) = comment.split_once("symbol stub for: ") {
            return text + &self.shown(symbol);
        }

        let mut rest = operands.trim();

        while let Some(start) = rest.find(is_in_name) {
            let end = rest[start..].find(|c| !is_in_name(c)).map_or(rest.len(), |n| start + n);
            let word = &rest[start..end];
            // `401150 <main+0x1a>`, and only `0x401150` on a Mac. `#0x10` is a number.
            let place = rest[end..].strip_prefix(" <").and_then(|after| after.split_once('>'));
            let is_address =
                place.is_some() || is_jump(name) && word.starts_with("0x") && !rest[..start].ends_with('#');
            // A function that calls itself: its name says more than the label of its start.
            let calls = matches!(name, "call" | "bl") && place.is_some_and(|(symbol, _)| !symbol.contains('+'));
            let to = address(word).filter(|to| is_address && !calls && inside.addresses().contains(to));

            text.push_str(&rest[..start]);
            text.push_str(&match (to, place) {
                (Some(to), _) => {
                    labels.insert(to);
                    label(to, inside)
                }
                (None, Some((symbol, _))) if !symbol.contains('+') => self.shown(symbol),
                _ => self.shown(word),
            });
            rest = place.map_or(&rest[end..], |place| place.1);
        }

        text += rest;

        match comment.split_once("literal pool for: ") {
            Some((_, literal)) => format!("{text}  ; {literal}"),
            None => text,
        }
    }

    fn function(&self, symbol: &str) -> Option<Span> {
        let path = names::path(symbol)?;
        Some(self.0.fns.get(self.own_name(&path)?.0)?.span.clone())
    }

    /// The name of a function in the generated Rust, and what follows for a closure in it.
    fn own_name<'p>(&self, path: &'p [String]) -> Option<(&'p str, &'p [String])> {
        let (first, rest) = path.split_first()?;
        let is_part = rest.first().is_some_and(|p| p.starts_with("part_"));
        let (name, inside) = rest[is_part as usize..].split_first()?;
        // What a function does after an early `return` can be another one: `total_01_rest`.
        let whole = name.strip_suffix("_rest").filter(|whole| self.0.fns.get(*whole).is_some());
        (first == CRATE).then_some((whole.unwrap_or(name), inside))
    }

    /// The name of a function as it is in the source.
    fn shown(&self, symbol: &str) -> String {
        let Some(path) = names::path(symbol) else { return symbol.to_string() };
        let Some((name, inside)) = self.own_name(&path) else {
            // `Order_3` is a type of the program.
            return path.iter().map(|p| source_name(p).unwrap_or(p)).collect::<Vec<_>>().join("::");
        };
        let name = match self.0.fns.get(name) {
            Some(f) => f.written.clone().unwrap_or_else(|| of_library(name)),
            None => name.to_string(),
        };
        inside.iter().fold(name, |name, part| format!("{name}::{part}"))
    }
}

/// How far the place is from the start of the function.
fn label(at: u64, inside: &Found) -> String {
    format!("L{:x}", at - inside.addresses().start())
}

/// `vector_push` is `Vector.push`, and `insert_04` is `insert`.
fn of_library(name: &str) -> String {
    match name.split_once('_') {
        Some(("vector", method)) => format!("Vector.{method}"),
        Some(("string", method)) => format!("String.{method}"),
        _ => source_name(name).unwrap_or(name).to_string(),
    }
}

/// `jne` and `call`, or `b.ne`, `bl`, `cbz` and `tbnz` on ARM. For another instruction, `0x401150`
/// is a number.
fn is_jump(name: &str) -> bool {
    matches!(name, "call" | "b" | "bl") || ["j", "b.", "cb", "tb"].iter().any(|start| name.starts_with(start))
}

/// Can this be in the name of a symbol?
fn is_in_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$')
}

/// ARM has `;` or `//` before a comment, and x86-64 has `#` or `##`. `#8` is a number on ARM.
fn without_comment(text: &str) -> (&str, &str) {
    let signs = ["; ", "// ", "# ", "## "];
    let at = signs.iter().filter_map(|sign| text.find(sign)).min().unwrap_or(text.len());
    (text[..at].trim_end(), &text[at..])
}

/// Finds the Nozomi code for a line of the generated Rust.
struct Places<'a> {
    rust: &'a Output,
    files: Vec<File>,
    library: &'a [Span],
    work: &'a Path,
    /// For each file, where its lines start.
    starts: HashMap<String, Vec<usize>>,
    found: HashMap<String, Option<Span>>,
}

impl<'a> Places<'a> {
    fn new(t: &'a Translated, rust: &'a Output, work: &'a Path) -> Self {
        let starts = |text: &str| [0].into_iter().chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
        let files = rust.files();
        let starts = files.iter().map(|file| (file.name.clone(), starts(&file.text))).collect();
        Places { rust, files, library: &t.file.library, work, starts, found: HashMap::new() }
    }

    /// Those of the lines that are for code of the program, and not of a library.
    fn all(&mut self, lines: &[String]) -> Vec<Span> {
        lines.iter().filter_map(|line| self.one(line)).collect()
    }

    fn one(&mut self, line: &str) -> Option<Span> {
        if let Some(known) = self.found.get(line) {
            return known.clone();
        }

        let found = self.find(line).filter(|s| !self.library.iter().any(|l| l.contains(&s.start)));
        self.found.insert(line.to_string(), found.clone());
        found
    }

    fn find(&self, line: &str) -> Option<Span> {
        let (file, line) = line.rsplit_once(':')?;
        let file = Path::new(file).strip_prefix(self.work).ok()?.to_str()?;
        let starts = self.starts.get(file)?;
        // Line 0 is what `rustc` adds without a reason in the code.
        let line = line.parse::<usize>().ok()?.checked_sub(1)?;
        let start = in_source(&self.files, file, *starts.get(line)?)?;
        let end = self.rust.source[start..].find('\n').map_or(self.rust.source.len(), |n| start + n);
        self.rust.nozomi_line(&(start..end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name of each function, and then its instructions.
    fn read(text: &str) -> Vec<String> {
        let program = Program::default();
        let shown =
            |i: &Instruction| format!("{}{}", i.label.iter().map(|l| format!("{l}: ")).collect::<String>(), i.text);
        let code: Vec<Code> = functions(text).iter().map(|f| Names(&program).code(f, &mut HashMap::new())).collect();
        code.iter().flat_map(|c| [c.name.clone()].into_iter().chain(c.instructions.iter().map(shown))).collect()
    }

    #[test]
    fn it_reads_what_linux_shows() {
        let text = "
program:     file format elf64-x86-64

0000000000001139 <_RNvNtCs6s6vOFra1WD_14nozomi_program2nz5flush>:
    1139:\tpush   rbp
    113a:\tcmp    QWORD PTR [rsi],0x1139
    113e:\tje     1143 <_RNvNtCs6s6vOFra1WD_14nozomi_program2nz5flush+0xa>
    1140:\tlea    rdi,[rip+0xeac]        # 2004 <_IO_stdin_used+0x4>
    1143:\tcall   1030 <puts@plt>
    1148:\tcall   1200 <_RNvNtCs6s6vOFra1WD_14nozomi_program2nz4stop>
    114d:\tcall   1139 <_RNvNtCs6s6vOFra1WD_14nozomi_program2nz5flush>
    1152:\tret
";
        let shown = [
            "nz::flush",
            "push    rbp",
            "cmp     QWORD PTR [rsi],0x1139",
            "je      La",
            "lea     rdi,[rip+0xeac]",
            "La: call    puts@plt",
            "call    nz::stop",
            "call    nz::flush",
            "ret",
        ];
        assert_eq!(read(text), shown);
        let lines = "0x0000000000001139\n/tmp/main.rs:3 (discriminator 2)\n/tmp/main.rs:7\n0x000000000000113a\n??:?\n";
        assert_eq!(of_addr2line(lines.into()), [vec!["/tmp/main.rs:3", "/tmp/main.rs:7"], vec!["??:?"]]);
    }

    #[test]
    fn it_reads_what_a_mac_with_x86_64_shows() {
        let text = "
program:
(__TEXT,__text) section
__RNvNtCs6s6vOFra1WD_14nozomi_program2nz5flush:
100000470:\tpush\trbp
100000471:\tcmp\trbx, 0x100000470
100000478:\tje\t0x100000484
10000047a:\tlea\trdi, [rip + 0x8e] ## literal pool for: \"x\"
10000047f:\tcall\t0x100000516 ## symbol stub for: _rand
100000484:\tcall\t__RNvNtCs6s6vOFra1WD_14nozomi_program2nz4stop
";
        let shown = [
            "nz::flush",
            "push    rbp",
            "cmp     rbx, 0x100000470",
            "je      L14",
            "lea     rdi, [rip + 0x8e]  ; \"x\"",
            "call    _rand",
            "L14: call    nz::stop",
        ];
        assert_eq!(read(text)[1..], shown);
    }

    #[test]
    fn it_reads_what_a_mac_shows() {
        let text = "
program:
(__TEXT,__text) section
__RNvNtCs6s6vOFra1WD_14nozomi_program2nz5flush:
00000001000040f8\tsub\tsp, sp, #0xa0
00000001000040fc\tcbz\tx20, 0x100004104
0000000100004100\tbl\t0x10003f164 ; symbol stub for: _malloc
0000000100004104\tmov\tx0, #0x0 ; =0
0000000100004108\tadd\tx1, x1, #0x9f ; literal pool for: \"a, b\"
000000010000410c\tb\t__RNvNtCs6s6vOFra1WD_14nozomi_program2nz4stop
";
        let shown = [
            "nz::flush",
            "sub     sp, sp, #0xa0",
            "cbz     x20, Lc",
            "bl      _malloc",
            "Lc: mov     x0, #0x0",
            "add     x1, x1, #0x9f  ; \"a, b\"",
            "b       nz::stop",
        ];
        assert_eq!(read(text)[1..], shown);
        let lines =
            "add (in program) (/tmp/a b/main.rs:3)\nmain (in program) (/tmp/main.rs:7)\n\nmain (in program) + 8\n\n\n\n";
        // The last one is after a function, where `atos` knows nothing.
        assert_eq!(of_atos(lines.into()), [vec!["/tmp/a b/main.rs:3", "/tmp/main.rs:7"], vec![], vec![]]);
    }
}
