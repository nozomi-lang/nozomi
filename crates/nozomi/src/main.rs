//! `nozomi new <name>` and `nozomi init` make a project (`project.rs`). In one,
//! `run`, `build`, `check`, `lint` and `fmt` need no file.
//!
//! `nozomi add`, `remove` and `update` change the packages and Rust crates of a project
//! (`packages.rs`).
//!
//! `nozomi check <file.nz>` — parse a file and report every parse error as
//! `file:line:column: error: message`, exiting 1 if there were errors.
//!
//! `nozomi check --canonical <file.nz>` — also report every region the
//! formatter rewrites as `file:line:column: error[non-canonical]: …`,
//! naming the pass that rewrote it. CI can run this, so that committed code
//! has one spelling. Parse errors are reported too — the formatter formats
//! broken code, and CI wants both.
//!
//! `nozomi fmt [--check | --diff] [file.nz]` — format a file in place, or check
//! / show a unified diff without writing. Formats broken code too.
//!
//! `nozomi run <file.nz> [args…]`, or without `run` — run a program with the
//! interpreter (`nozomi_compiler::eval`); the arguments after the file go to
//! `main`. `nozomi ast <file.nz>` prints the AST, `nozomi tokens <file.nz>`
//! the compiler's laid-out tokens. `run` type-checks first and refuses a
//! program with type errors. A program that uses Rust crates or `par for` is
//! built and run instead: the interpreter can't call Rust, and has one thread.
//!
//! `nozomi run --check-unsafe <file.nz>` — run it in Miri, which finds wrong
//! `unsafe` code (`nozomi_compiler::miri`).
//!
//! `nozomi eval <expression>` — run an expression, or a few lines, and print what the last
//! one gives. `-` reads it from the standard input.
//!
//! `nozomi repl` — try Nozomi line by line, keeping the lines that worked.
//!
//! `nozomi types <file.nz>` — print the file with the type of everything that
//! has none in it (`nozomi_compiler::annotate`).
//!
//! `nozomi interface <file.nz>` — print a draft of the file's `.nzi`, or write it with `--write`
//! (`nozomi_compiler::interface`).
//!
//! `nozomi build <file.nz> [-o <program>] [--debug]` — compile a program to a
//! native binary, next to the file unless `-o` names a place. It goes through
//! Rust, so it needs `rustc`. `--rust` prints the Rust instead.
//! `--crate <file.nz> -o <folder>` writes a crate that Rust code can use instead,
//! and `--check` compares the one that is there (`nozomi_compiler::export`).
//! `--target-cpu=<cpu>`, `--lto=thin`, `--lto=fat`, `--pgo [-- args…]` and `--target=<system>` are
//! for release builds (`nozomi_compiler::release`).
//!
//! `nozomi test [file or folder…] [name…]` — run the functions with `#[test]`
//! (`testing.rs`).
//!
//! `nozomi bench [name…] [--against <git revision>] [--places]` — time the programs in
//! `benches/` (`bench/`). `--compile` times the compiler itself (`bench/compile.rs`).
//!
//! `nozomi toolchain [install | remove]` — the Rust that `build` uses, and one of
//! Nozomi's own (`nozomi_compiler::toolchain`).
//!
//! `nozomi lint <file.nz>` — like `check`, but a warning fails too, as CI wants
//! it. `--pedantic` adds the ones that fire on good code (`lint/`).
//!
//! `--watch` runs `check`, `test` or `build` again whenever a file changes (`watch.rs`).
//!
//! `nozomi check --json <file.nz>` — one line of JSON for each error, with its
//! fix as edits. `nozomi fix [file.nz]` makes the fixes that need no decision
//! (`fix.rs`), and `nozomi explain <code>` explains an error (`explain.rs`).
//! `nozomi guide` teaches the language to an AI (`guide.rs`).
//!
//! `nozomi why [function] [file.nz]` — the overflow and index checks that stay, and
//! `nozomi why alloc` — what a function gets memory for, and `nozomi why reuse` — which new values
//! need a new box (`why.rs`). `nozomi asm <function>` —
//! the instructions of a function (`asm.rs`).

mod asm;
mod bench;
mod crash;
mod explain;
mod fix;
mod guide;
mod lsp;
mod packages;
mod paint;
mod project;
mod repl;
mod report;
#[cfg(unix)]
mod stopping;
mod testing;
mod watch;
mod why;

use nozomi_compiler::ast::File;
use nozomi_compiler::build::{to_run, BuildError, Engines, ToRun};
use nozomi_compiler::check::Facts;
use nozomi_compiler::disk::Work;
use nozomi_compiler::engine::{self, Choice};
use nozomi_compiler::eval::{run_in, Output, World};
use nozomi_compiler::link::Sources;
use nozomi_compiler::lint::PEDANTIC;
use nozomi_compiler::must_build::must_build;
use nozomi_compiler::release::{Lto, Release};
use nozomi_compiler::report::stopped_at;
use nozomi_compiler::small_blocks::{keep_blocks, SmallBlocks};
use report::{build_failed, print_diagnostic};
use std::collections::BTreeSet;
use std::io::IsTerminal;
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

const USAGE: &str = "\
usage:
nozomi new <name>               start a project in a new folder: --lib makes a
                                library package, with `src/lib.nz` and `src/lib.nzi`
nozomi init                     make a project of this folder, --lib as for `new`
nozomi add <crate>              add a Rust crate to `package.toml`, such as `regex`
                                or `regex@1.10`, with --features <a,b>.
                                --path <folder> adds a package in a folder,
                                and --git <address> one in a Git repository,
                                at a --tag, --branch or --rev
nozomi remove <name>            remove a package or a Rust crate from it
nozomi update [name]            get newer versions of all of them, or of one
nozomi run <file.nz> [args…]    run a program, as `nozomi <file.nz> [args…]`
                                does too: --check-unsafe, before the file,
                                stops at a wrong use of memory
nozomi eval <expression>        print what an expression gives: `-` reads it
                                from the standard input
nozomi repl                     try Nozomi line by line, keeping the lines that
                                worked; Ctrl-D ends it
nozomi test                     run the tests in this folder: a file, a folder
                                or a part of a name chooses some of them,
                                --promote updates `Test.record` in the source,
                                --check-unsafe is as for `run`, and --seed <n>
                                gives `Test.check` the same inputs again
nozomi build <file.nz>          make a program: -o <path> names it, --debug
                                checks memory, --rust prints the Rust code,
                                --target-cpu=native is for this computer only,
                                --lto=thin or --lto=fat takes longer to join it
                                with its Rust crates, --pgo learns from a run
                                with `--` and its arguments, and --target builds
                                a static program for Linux:
                                x86_64-unknown-linux-musl or
                                aarch64-unknown-linux-musl
nozomi build --crate <file.nz> -o <folder>
                                make a crate that Rust code can use, with what
                                the file's `.nzi` lists: --check only looks
                                whether the one in the folder is up to date,
                                and --depfile <path> writes the files it read
nozomi build --c <file.nz> -o <folder>
                                make a library with a header, for a program in
                                C, with what the file's `.nzi` lists
nozomi check <file.nz>          look for errors: --canonical also shows what
                                `nozomi fmt` would change, and --json gives
                                one line of JSON for each error
nozomi lint <file.nz>           the same, but a warning fails too: --pedantic
                                adds stricter ones
nozomi fix [file.nz …]          make the fixes that need no decision
nozomi explain <code>           explain an error, such as `use-after-move`:
                                --last explains the last one you got
nozomi guide                    the whole language, for an AI: a name, such as
                                `Json`, shows a module of the library
nozomi why <function> <file.nz> show the overflow and index checks that stay in
                                a function, and why: without a function, how
                                many there are in each
nozomi why alloc <function> <file.nz>
                                show what a function gets memory for
nozomi why reuse <function> <file.nz>
                                show which new values need a new box, and why
nozomi asm <function> <file.nz> show the instructions of a function, as `build`
                                makes them, below the lines they are for
nozomi types <file.nz>          show the file with every type written out
nozomi interface <file.nz>      show a draft of its `.nzi`, with `_` for what
                                the code doesn't say: --write makes the file,
                                and --all shows one when it has one
nozomi fmt <file.nz>            format the file: --check lists files that would
                                change and fails if any do, and --diff shows a
                                unified diff without writing
nozomi lsp                      run the language server over stdio
nozomi toolchain                show the Rust that `build` uses: `install`
                                downloads one for Nozomi only, and `remove`
                                removes it
nozomi bench [name…]            time the benchmarks: --against <commit>
                                compares with an older version, --places shows
                                how much the place of the code matters,
                                --flagship times only the ones that do a real
                                job, and --report[=<folder>] writes the results
                                to files.
                                --publish times all for `benches/RESULTS.md`, and
                                --page only writes that page again.
                                --compile times `check`, `build` and `run` for
                                programs of up to a million lines

In a project, `run`, `build`, `check` and `why` need no file: they take `src/main.nz`.
`lint` and `fmt` then take all of its files.
With `--locked`, `run`, `build`, `check` and `test` fail if `package.lock` would change,
and with `--offline` they never use the network. For `run`, these go before the file.
With `--watch`, `check`, `test` and `build` run again whenever a file changes, and clear
the terminal between two runs: --no-clear leaves what was there.
`nozomi --version` says which one this is.";

/// What `nozomi` alone says: enough for the first day.
const START: &str = "\
usage: nozomi <command>

nozomi new <name>        start a project in a new folder
nozomi run <file.nz>     run a program
nozomi check <file.nz>   look for errors, without running it
nozomi fix <file.nz>     repair what needs no decision
nozomi test              run the tests
nozomi build <file.nz>   make a program that runs without Nozomi
nozomi add <crate>       use a Rust crate, such as `regex`
nozomi repl              try Nozomi line by line

In a project they need no file. `nozomi --help` lists all commands, `nozomi run --help`
says more about one, and https://github.com/nozomi-lang/nozomi/blob/main/docs/tour.md
shows the language.";

/// The words that `nozomi` takes as a command.
const COMMANDS: &[&str] = &[
    "new",
    "init",
    "add",
    "remove",
    "update",
    "run",
    "eval",
    "repl",
    "test",
    "build",
    "check",
    "lint",
    "fix",
    "explain",
    "guide",
    "why",
    "asm",
    "types",
    "interface",
    "fmt",
    "lsp",
    "toolchain",
    "bench",
    "ast",
    "tokens",
    "help",
];

/// With the commit, unless this is a release. `build.rs` knows it.
const VERSION: &str = env!("NOZOMI_VERSION");

/// The options that each command takes, for suggesting a typo fix.
const BUILD_OPTIONS: &[&str] = &[
    "-o",
    "--debug",
    "--rust",
    "--pgo",
    "--lto=thin",
    "--lto=fat",
    "--target-cpu",
    "--target",
    "--crate",
    "--c",
    "--locked",
    "--offline",
    "--watch",
    "--no-clear",
    "--help",
];
const CRATE_OPTIONS: &[&str] =
    &["--crate", "--check", "-o", "--depfile", "--locked", "--offline", "--watch", "--no-clear", "--help"];
const C_OPTIONS: &[&str] = &["--c", "-o", "--locked", "--offline", "--watch", "--no-clear", "--help"];
const RUN_OPTIONS: &[&str] = &["--check-unsafe", "--locked", "--offline", "--help"];
const CHECK_OPTIONS: &[&str] = &["--canonical", "--json", "--locked", "--offline", "--watch", "--no-clear", "--help"];
const LINT_OPTIONS: &[&str] = &["--pedantic", "--canonical", "--json", "--help"];
const FMT_OPTIONS: &[&str] = &["--check", "--diff", "--help"];
const TYPES_OPTIONS: &[&str] = &["--help"];
pub(crate) const FIX_OPTIONS: &[&str] = &["--allow-dirty", "--help"];
pub(crate) const TEST_OPTIONS: &[&str] =
    &["--promote", "--check-unsafe", "--seed", "--locked", "--offline", "--watch", "--no-clear", "--help"];

/// The parts of `USAGE` about one command. A part starts at a line that begins
/// with `nozomi `, and its lines that follow start with a space.
fn usage_of(command: &str) -> Option<String> {
    let mut lines = USAGE.lines().peekable();
    let mut found = Vec::new();

    while let Some(line) = lines.next() {
        if line.starts_with("nozomi ") && line.split_whitespace().nth(1) == Some(command) {
            found.push(line);
            while lines.peek().is_some_and(|next| next.starts_with(' ')) {
                found.push(lines.next().unwrap());
            }
        }
    }

    (!found.is_empty()).then(|| found.join("\n"))
}

#[global_allocator]
static MEMORY: SmallBlocks = SmallBlocks;

/// A deep program needs a large stack, whatever is done with it.
fn main() -> ExitCode {
    crash::explain();
    let thread = std::thread::Builder::new().name("main".into()).stack_size(nozomi_compiler::eval::STACK);

    match thread.spawn(command) {
        Ok(thread) => thread.join().unwrap_or(ExitCode::from(101)),
        // Without so much room, most programs work too.
        Err(_) => command(),
    }
}

fn command() -> ExitCode {
    keep_blocks();
    crash::on_request("panic");
    crash::on_request("stack");
    let args: Result<Vec<String>, _> = std::env::args_os().skip(1).map(|arg| arg.into_string()).collect();

    let mut args = match args {
        Ok(args) => args,
        Err(arg) => {
            // As a built program says it.
            eprintln!("error: the argument {arg:?} isn't valid UTF-8");
            return ExitCode::from(2);
        }
    };

    // `nozomi hello.nz` is `nozomi run hello.nz`.
    if args.first().is_some_and(|word| !COMMANDS.contains(&word.as_str()) && project::is_program(word)) {
        args.insert(0, "run".into());
    }

    // What follows the file of `nozomi run` is for the program, and an expression can have
    // anything in it.
    let is_run = args.first().is_some_and(|a| a == "run");
    let mut check_unsafe_run = false;

    if is_run {
        let is_own = |a: &&String| *a == "--check-unsafe" || packages::is_flag(a);
        let own = args[1..].iter().take_while(is_own).count();
        let flags: Vec<String> = args.drain(1..=own).collect();
        packages::set(&flags);
        check_unsafe_run = flags.iter().any(|f| f == "--check-unsafe");
    }

    let before_dashes = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let own = if is_run || args.first().is_some_and(|a| matches!(a.as_str(), "eval" | "repl")) {
        before_dashes.min(2)
    } else {
        before_dashes
    };

    if args.iter().take(own).any(|a| a == "--help" || a == "-h") || args.first().is_some_and(|a| a == "help") {
        let command = if args.first().is_some_and(|a| a == "help") { args.get(1) } else { args.first() };
        match command.and_then(|c| usage_of(c)) {
            Some(usage) => println!("{usage}"),
            None => println!("{USAGE}"),
        }
        return ExitCode::SUCCESS;
    }

    if is_run {
        if let Some(flag) = args.get(1).filter(|a| a.starts_with('-') && a.as_str() != "--") {
            return unknown_option("run", flag, RUN_OPTIONS);
        }

        if check_unsafe_run {
            return check_unsafe(&args[1..]);
        }
    }

    if matches!(args.first().map(String::as_str), Some("check" | "test" | "build")) {
        // What follows `--` is for the program that `build --pgo` runs.
        let own = args.iter().position(|a| a == "--").unwrap_or(args.len());
        let is_for_watch = |a: &String| a == "--watch" || a == "--no-clear";
        let (flags, mut rest): (Vec<_>, Vec<_>) = args[..own].iter().cloned().partition(is_for_watch);
        rest.extend_from_slice(&args[own..]);
        let clears = !flags.iter().any(|f| f == "--no-clear");

        if flags.iter().any(|f| f == "--watch") {
            if rest.first().is_some_and(|a| a == "test") && rest.iter().any(|a| a == "--promote") {
                return refused("`--promote` can't be used with `--watch`");
            }
            return watch::command(&rest, clears);
        }

        if !clears {
            return refused("`--no-clear` is for `--watch`: without that, nothing is cleared");
        }

        let own = rest.iter().position(|a| a == "--").unwrap_or(rest.len());
        let after = rest.split_off(own);
        let (flags, own): (Vec<_>, Vec<_>) = rest.into_iter().partition(packages::is_flag);
        packages::set(&flags);
        args = own.into_iter().chain(after).collect();
    }

    if args.first().is_some_and(|a| a == "--version") {
        println!("nozomi {VERSION}");
        return ExitCode::SUCCESS;
    }

    if args.first().is_some_and(|a| a == "toolchain") {
        return toolchain_command(&args[1..]);
    }

    // Those that need Rust may ask whether to download it.
    let needs_rust = ["run", "eval", "repl", "build", "test", "bench", "asm", "add", "remove", "update"];

    if args.first().is_some_and(|a| needs_rust.contains(&a.as_str())) && !packages::is_offline() {
        nozomi_compiler::toolchain::ask();
    }

    match args.first().map(String::as_str) {
        Some("add") => return packages::add(&args[1..]),
        Some("remove") => return packages::remove(&args[1..]),
        Some("update") => return packages::update(&args[1..]),
        _ => {}
    }

    if args.first().is_some_and(|a| a == "new") {
        return project::new_command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "init") {
        return project::init_command(&args[1..]);
    }

    if matches!(args.first().map(String::as_str), Some("run" | "ast" | "tokens")) {
        return compiler_command(&args);
    }

    if args.first().is_some_and(|a| a == "eval") {
        return eval_command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "repl") {
        return repl::command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "build") {
        return build_command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "test") {
        return testing::command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "bench") {
        return bench::command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "explain") {
        return explain::command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "guide") {
        return guide::command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "asm") {
        return asm::command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "why") {
        return why::command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "interface") {
        return interface_command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "fix") {
        return fix::command(&args[1..]);
    }

    if args.first().is_some_and(|a| a == "lsp") {
        return lsp::command(&args[1..]);
    }

    if let Some(cmd @ ("check" | "lint" | "fmt" | "types")) = args.first().map(String::as_str) {
        return inspect_command(cmd, &args[1..]);
    }

    // A word that isn't a command says which one it may be.
    match args.as_slice() {
        [] => {
            eprintln!("{START}");
            ExitCode::FAILURE
        }
        [word, ..] if !word.starts_with('-') && !COMMANDS.contains(&word.as_str()) => unknown_command(word),
        [word] if !COMMANDS.contains(&word.as_str()) => unknown_command(word),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}

/// `check`, `lint`, `fmt` and `types`, accepting only the options that each one has.
fn inspect_command(cmd: &str, args: &[String]) -> ExitCode {
    let options = match cmd {
        "check" => CHECK_OPTIONS,
        "lint" => LINT_OPTIONS,
        "fmt" => FMT_OPTIONS,
        "types" => TYPES_OPTIONS,
        _ => unreachable!(),
    };
    let (mut canonical, mut json, mut pedantic) = (false, false, false);
    let (mut fmt_check, mut fmt_diff) = (false, false);
    let mut paths = Vec::new();
    let mut after_dashes = false;

    for arg in args {
        if after_dashes {
            paths.push(arg.as_str());
        } else if arg == "--" {
            after_dashes = true;
        } else if arg == "--canonical" && matches!(cmd, "check" | "lint") {
            canonical = true;
        } else if arg == "--json" && matches!(cmd, "check" | "lint") {
            json = true;
        } else if arg == "--pedantic" && cmd == "lint" {
            pedantic = true;
        } else if arg == "--check" && cmd == "fmt" {
            fmt_check = true;
        } else if arg == "--diff" && cmd == "fmt" {
            fmt_diff = true;
        } else if arg.starts_with('-') {
            return unknown_option(cmd, arg, options);
        } else {
            paths.push(arg.as_str());
        }
    }

    let fmt_mode = if fmt_diff {
        FmtMode::Diff
    } else if fmt_check {
        FmtMode::Check
    } else {
        FmtMode::Write
    };

    match (cmd, paths.as_slice()) {
        ("check", []) => match project::main_file("check") {
            Ok(path) => checked(&path, canonical, json, None),
            Err(failure) => failure,
        },
        ("lint" | "fmt", []) => {
            let Some(root) = project::root() else { return project::no_file(cmd) };
            all_files(cmd, &project::files(&root), canonical, json, pedantic, fmt_mode)
        }
        ("check", [path]) => checked(path, canonical, json, None),
        ("lint", [path]) => checked(path, canonical, json, Some(pedantic)),
        ("fmt", [path]) => match read(path) {
            Ok(source) => exit_code(fmt(path, &source, fmt_mode)),
            Err(failure) => failure,
        },
        ("types", [path]) => match read(path) {
            Ok(source) => match nozomi_compiler::build::types(path, &source) {
                Ok(text) => {
                    write_out(&text);
                    ExitCode::SUCCESS
                }
                Err(e) => build_failed(e),
            },
            Err(failure) => failure,
        },
        _ => {
            eprintln!("{}", usage_of(cmd).as_deref().unwrap_or(USAGE));
            ExitCode::FAILURE
        }
    }
}

fn read(path: &str) -> Result<String, ExitCode> {
    std::fs::read_to_string(path).map_err(|err| {
        match err.kind() {
            std::io::ErrorKind::NotFound => eprintln!("error: there is no file `{path}`{}", file_like(path)),
            std::io::ErrorKind::IsADirectory => eprintln!("error: `{path}` is a folder, and not a file"),
            _ => eprintln!("{path}: {err}"),
        }

        ExitCode::FAILURE
    })
}

/// A help that names the file that may be meant: `hello.nz` for `hello` or `helo.nz`.
fn file_like(path: &str) -> String {
    let full = Path::new(path);
    let folder = full.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let names: Vec<String> = files.filter_map(|f| f.file_name().into_string().ok()).collect();
    let names = || names.iter().map(String::as_str).filter(|n| n.ends_with(".nz"));
    let name = full.file_name().unwrap_or_default().to_string_lossy();
    let whole = format!("{name}.nz");

    match names().find(|n| *n == whole).or_else(|| nozomi_compiler::check::nearest(&name, names())) {
        Some(near) => format!("\n  = help: did you mean `{}`?", full.with_file_name(near).display()),
        None => String::new(),
    }
}

fn checked(path: &str, canonical: bool, json: bool, lint: Option<bool>) -> ExitCode {
    nozomi_compiler::rust_crates::leave_docs();

    match read(path) {
        Ok(source) => exit_code(check(path, &source, canonical, json, lint)),
        Err(failure) => failure,
    }
}

/// `lint` or `fmt` on every file of a project. A module is linted as a part of
/// its program.
fn all_files(cmd: &str, files: &[PathBuf], canonical: bool, json: bool, pedantic: bool, fmt_mode: FmtMode) -> ExitCode {
    let files: BTreeSet<PathBuf> = match cmd {
        "lint" => files.iter().map(|f| nozomi_compiler::program::main_file(f).unwrap_or(f.clone())).collect(),
        _ => files.iter().cloned().collect(),
    };

    let mut all_ok = true;

    for path in &files {
        let path = &*path.to_string_lossy();
        all_ok &= match cmd {
            "lint" => read(path).is_ok_and(|source| check(path, &source, canonical, json, Some(pedantic))),
            _ => read(path).is_ok_and(|source| fmt(path, &source, fmt_mode)),
        };
    }

    exit_code(all_ok)
}

fn exit_code(ok: bool) -> ExitCode {
    ExitCode::from(!ok as u8)
}

/// Print a draft of a module's `.nzi`, or write it. The one it has decides what is public,
/// so `--all` must ask for the rest, and nothing writes over it.
fn interface_command(args: &[String]) -> ExitCode {
    let (flags, files): (Vec<&String>, Vec<&String>) = args.iter().partition(|a| a.starts_with("--"));
    let writes = flags.iter().any(|f| *f == "--write");
    let is_known = flags.iter().all(|f| *f == if writes { "--write" } else { "--all" });
    let ([path], true) = (files.as_slice(), is_known) else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };

    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(err) => {
            eprintln!("{path}: {err}");
            return ExitCode::FAILURE;
        }
    };

    let own = std::path::Path::new(path).with_extension("nzi");
    // The shell makes an empty one for `nozomi interface order.nz > order.nzi`.
    let has_own = std::fs::read_to_string(&own).is_ok_and(|text| !text.trim().is_empty());

    if (flags.is_empty() || writes) && has_own {
        eprintln!("`{}` is there already: `--all` shows a draft with everything in `{path}`", own.display());
        return ExitCode::FAILURE;
    }

    if writes {
        return write_interface(path, &source, &own);
    }

    match nozomi_compiler::build::interface(path, &source) {
        Ok(draft) => {
            write_out(&draft);
            ExitCode::SUCCESS
        }
        Err(e) => build_failed(e),
    }
}

fn write_interface(path: &str, source: &str, own: &std::path::Path) -> ExitCode {
    use nozomi_compiler::build::{with_interface, BuildError};
    let own_path = own.display();
    let new = match with_interface(path, source) {
        Ok(new) => new,
        Err(e) => {
            if let BuildError::Program(..) = e {
                eprintln!("nothing is changed, because of this:");
            }

            return build_failed(e);
        }
    };
    let written = std::fs::write(own, &new.interface).map_err(|e| format!("{own_path}: {e}")).and_then(|()| {
        std::fs::write(path, &new.source).map_err(|e| {
            // Without the other half it doesn't fit.
            let _ = std::fs::remove_file(own);
            format!("{path}: {e}")
        })
    });

    if let Err(e) = written {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }

    println!("wrote `{own_path}`: it lists all of `{path}`, so remove what is private");

    if source != new.source {
        println!("its enums and other whole types are only there now: to make one private, move it back");
    }

    if !new.open.is_empty() {
        let names: Vec<String> = new.open.iter().map(|name| format!("`{name}`")).collect();
        println!("other modules use the fields of {}, so they stay public", names.join(", "));
    }

    ExitCode::SUCCESS
}

/// Print every error in a file. With `canonical`, also one line for each
/// region that the formatter would rewrite, with the pass that would do it.
/// With `lint`, a warning is a failure; `Some(true)` adds the pedantic ones.
/// Says whether the file passed.
fn check(path: &str, source: &str, canonical: bool, json: bool, lint: Option<bool>) -> bool {
    let mut changes = Vec::new();

    if canonical {
        changes = nozomi_syntax::format::format_report(source).1;
    }

    let text = Sources::of(path, source);

    for change in &changes {
        let (line, column) = text.position(change.start);
        let message = format!("`{}` rewrote this region", change.pass);

        if json {
            let (file, message) = (report::quoted(path), report::quoted(&message));
            println!("{{\"code\":\"non-canonical\",\"message\":{message},\"level\":\"error\",\"file\":{file},\"line\":{line},\"column\":{column}}}");
        } else {
            println!("{path}:{line}:{column}: error[non-canonical]: {message}");
        }
    }

    match nozomi_compiler::build::check(path, source) {
        Err(BuildError::Program(errors, sources)) if json => {
            errors.iter().for_each(|e| println!("{}", report::json(&sources, e, "error")));
            false
        }
        Err(e) => {
            let _ = build_failed(e);
            false
        }
        Ok((mut warnings, sources)) => {
            if lint != Some(true) {
                warnings.retain(|w| !PEDANTIC.contains(&w.code));
            }

            if json {
                warnings.iter().for_each(|w| println!("{}", report::json(&sources, w, "warning")));
            } else {
                report::warnings(&sources, &warnings);
            }

            changes.is_empty() && (lint.is_none() || warnings.is_empty())
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FmtMode {
    Write,
    Check,
    Diff,
}

/// Format `source` canonically, writing it back in place or checking/diffing
/// without touching the file. Formats broken code too.
fn fmt(path: &str, source: &str, mode: FmtMode) -> bool {
    let formatted = nozomi_syntax::format::format(source);
    let parses = |text: &str| nozomi_syntax::parser::parse_file(text).1.is_empty();

    if parses(source) && !parses(&formatted) {
        eprintln!("{path}: not formatted: the result wouldn't parse, which is a bug in `nozomi fmt`");
        return false;
    }

    match mode {
        FmtMode::Write => {
            let written = std::fs::write(path, &formatted);
            written.inspect_err(|err| eprintln!("{path}: {err}")).is_ok()
        }
        FmtMode::Check => {
            if formatted == source {
                true
            } else {
                write_out(&format!("{path}\n"));
                false
            }
        }
        FmtMode::Diff => {
            if formatted == source {
                true
            } else {
                write_out(&unified_diff(path, source, &formatted));
                false
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DiffOp<'a> {
    Keep(&'a str),
    Remove(&'a str),
    Add(&'a str),
}

/// Produce a standard unified diff between `before` and `after` for `path`.
fn unified_diff(path: &str, before: &str, after: &str) -> String {
    const CONTEXT: usize = 3;
    const MAX_DP_CELLS: usize = 4_000_000;

    let old: Vec<&str> = before.split_inclusive('\n').collect();
    let new: Vec<&str> = after.split_inclusive('\n').collect();

    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..].iter().rev().zip(new[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();

    let old_mid = &old[prefix..old.len() - suffix];
    let new_mid = &new[prefix..new.len() - suffix];

    let mut ops = Vec::with_capacity(old.len() + new.len());
    ops.extend(old[..prefix].iter().copied().map(DiffOp::Keep));

    if old_mid.len().saturating_mul(new_mid.len()) <= MAX_DP_CELLS {
        let m = old_mid.len();
        let n = new_mid.len();
        let stride = n + 1;
        let mut dp = vec![0u32; (m + 1) * stride];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * stride + j] = if old_mid[i] == new_mid[j] {
                    dp[(i + 1) * stride + (j + 1)] + 1
                } else {
                    dp[(i + 1) * stride + j].max(dp[i * stride + (j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < m && j < n {
            if old_mid[i] == new_mid[j] {
                ops.push(DiffOp::Keep(old_mid[i]));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
                ops.push(DiffOp::Remove(old_mid[i]));
                i += 1;
            } else {
                ops.push(DiffOp::Add(new_mid[j]));
                j += 1;
            }
        }
        ops.extend(old_mid[i..].iter().copied().map(DiffOp::Remove));
        ops.extend(new_mid[j..].iter().copied().map(DiffOp::Add));
    } else {
        ops.extend(old_mid.iter().copied().map(DiffOp::Remove));
        ops.extend(new_mid.iter().copied().map(DiffOp::Add));
    }

    ops.extend(old[old.len() - suffix..].iter().copied().map(DiffOp::Keep));

    // Group non-Keep ops into unified diff hunks with CONTEXT surrounding lines.
    let changed: Vec<usize> =
        ops.iter().enumerate().filter_map(|(idx, op)| (!matches!(op, DiffOp::Keep(_))).then_some(idx)).collect();
    if changed.is_empty() {
        return String::new();
    }

    let mut out = format!("--- {path}\n+++ {path}\n");
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for idx in changed {
        let start = idx.saturating_sub(CONTEXT);
        let end = (idx + CONTEXT + 1).min(ops.len());
        match hunks.last_mut() {
            Some((_, prev_end)) if start <= *prev_end => *prev_end = (*prev_end).max(end),
            _ => hunks.push((start, end)),
        }
    }

    // Track 1-based line numbers before each op index.
    let mut old_pos = vec![0usize; ops.len() + 1];
    let mut new_pos = vec![0usize; ops.len() + 1];
    for (idx, op) in ops.iter().enumerate() {
        old_pos[idx + 1] = old_pos[idx] + usize::from(!matches!(op, DiffOp::Add(_)));
        new_pos[idx + 1] = new_pos[idx] + usize::from(!matches!(op, DiffOp::Remove(_)));
    }

    for (start, end) in hunks {
        let old_count = old_pos[end] - old_pos[start];
        let new_count = new_pos[end] - new_pos[start];
        let old_start = if old_count == 0 { old_pos[start] } else { old_pos[start] + 1 };
        let new_start = if new_count == 0 { new_pos[start] } else { new_pos[start] + 1 };
        out.push_str(&format!("@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"));
        for &op in &ops[start..end] {
            let (prefix, line) = match op {
                DiffOp::Keep(line) => (' ', line),
                DiffOp::Remove(line) => ('-', line),
                DiffOp::Add(line) => ('+', line),
            };
            out.push(prefix);
            out.push_str(line);
            if !line.ends_with('\n') {
                out.push_str("\n\\ No newline at end of file\n");
            }
        }
    }

    out
}

/// `toolchain`, `toolchain install` and `toolchain remove`.
fn toolchain_command(args: &[String]) -> ExitCode {
    use nozomi_compiler::toolchain;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let done = match args.as_slice() {
        [] => Ok(toolchain::status()),
        ["install"] => toolchain::install(),
        ["remove"] => toolchain::remove().map(|folders| match folders.as_slice() {
            [] => "there is nothing to remove: Nozomi has no Rust of its own".into(),
            _ => folders.iter().map(|f| format!("removed {}", f.display())).collect::<Vec<_>>().join("\n"),
        }),
        _ => {
            eprintln!("usage: nozomi toolchain [install | remove]");
            return ExitCode::FAILURE;
        }
    };

    match done {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(problem) => {
            eprintln!("error: {problem}");
            ExitCode::FAILURE
        }
    }
}

/// `run`, `ast` and `tokens`: the compiler's own front end.
fn compiler_command(args: &[String]) -> ExitCode {
    let (path, rest) = match args.get(1) {
        _ if args[0] == "run" => match project::run_target(&args[1..]) {
            Ok(target) => target,
            Err(failure) => return failure,
        },
        Some(path) => (path.clone(), &args[2..]),
        None => {
            eprintln!("usage: nozomi {} <file.nz>", args[0]);
            return ExitCode::FAILURE;
        }
    };

    let path = &*path;

    let source = match read(path) {
        Ok(source) => source,
        Err(failure) => return failure,
    };

    if args[0] == "tokens" {
        println!("{}", nozomi_syntax::parser::debug_tokens(&source));
        return ExitCode::SUCCESS;
    }

    if args[0] == "ast" {
        let (file, errors) = nozomi_syntax::parser::parse_file(&source);

        for e in &errors {
            print_diagnostic(path, &source, e.range.clone(), &e.message);
        }

        println!("{}", nozomi_compiler::print::file(&file));
        return if errors.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }

    run(path, &source, rest)
}

/// What `eval` and `repl` say where a program would have an error.
const I64_HERE: &str = "a whole number without a type is an `i64` here: a program needs it written, as in `5i64`";

/// `eval`: print what an expression gives. It is a program of its own, checked once to know
/// how its value is printed.
fn eval_command(args: &[String]) -> ExitCode {
    use nozomi_compiler::link::{link, EVAL};

    let source = match args {
        [from] if from == "-" => match std::io::read_to_string(std::io::stdin()) {
            Ok(source) => source,
            Err(e) => return refused(&format!("can't read the expression: {e}")),
        },
        [source] => source.clone(),
        _ => {
            eprintln!("usage: nozomi eval '<expression>'\n\n`nozomi eval -` reads it from the standard input");
            return ExitCode::FAILURE;
        }
    };

    let linked = link(EVAL, &source);

    let checked = match linked.errors.is_empty() {
        true => nozomi_compiler::check::printed_as(&linked.file, &linked.sources),
        false => Err(linked.errors),
    };

    match checked {
        Ok((printed_as, took_i64)) => {
            let code = run(&format!("{EVAL}{printed_as}"), &source, &[]);

            // Only for a person: a script takes what it printed.
            if took_i64 && std::io::stdout().is_terminal() && std::io::stderr().is_terminal() {
                eprintln!("{I64_HERE}");
            }

            code
        }
        Err(errors) => build_failed(BuildError::Program(errors, linked.sources)),
    }
}

/// Checks a program and runs it.
fn run(path: &str, source: &str, rest: &[String]) -> ExitCode {
    let ready = match ready_to_run(path, source) {
        Ok(Ready::Build) => return run_built(path, source, rest),
        Ok(ready) => ready,
        Err(failure) => return failure,
    };

    let program = project::program_name(path).to_string_lossy().into_owned();
    let world = World { program, ..World::new(rest.to_vec(), Output::Stdout) };
    // Deep recursion in the program is deep recursion in the interpreter:
    // run it on a thread with a large stack.
    let thread = std::thread::Builder::new().stack_size(nozomi_compiler::eval::STACK).spawn(move || {
        keep_blocks();
        let (sources, (result, _)) = match ready {
            Ready::Run(engine, sources) => (sources, engine.run(world)),
            Ready::Interpret(file, sources, facts) => (sources, run_in(world, &file, "main", facts)),
            Ready::Build => unreachable!("it is built by now"),
        };

        match result {
            Ok(code) => code,
            Err(e) => {
                report::show(&stopped_at(&sources, &e));
                1
            }
        }
    });

    let Ok(thread) = thread else {
        // As a built program says it.
        eprintln!("error: cannot start the program's thread");
        return ExitCode::FAILURE;
    };

    match thread.join() {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => ExitCode::from(code.clamp(1, 255) as u8),
        Err(_) => ExitCode::FAILURE,
    }
}

/// How to run a program.
enum Ready {
    Run(Arc<engine::Ready>, Sources),
    Interpret(Box<File>, Sources, Facts),
    Build,
}

/// Check a program before it runs in `eval`, or is built.
fn ready(path: &str, source: &str, with_examples: bool) -> Result<Ready, ExitCode> {
    // Reading what a crate has takes a while, so not twice.
    if uses_crate(source) {
        return Ok(Ready::Build);
    }

    let checked = to_run(path, source, with_examples, Engines::Old).map_err(build_failed)?;
    Ok(checked.map_or(Ready::Build, ready_for_eval))
}

/// Check a program for `nozomi run`. The new engine runs what it can.
fn ready_to_run(path: &str, source: &str) -> Result<Ready, ExitCode> {
    let chosen = engine::chosen();
    let engines = if chosen == Choice::Old { Engines::Old } else { Engines::Both };

    let checked = match uses_crate(source) {
        true => None,
        false => to_run(path, source, false, engines).map_err(build_failed)?,
    };

    let ready = match checked {
        Some(ToRun { engine: Ok(engine), sources, .. }) => Ready::Run(engine, sources),
        Some(checked) if chosen != Choice::New => ready_for_eval(checked),
        None if chosen != Choice::New => Ready::Build,
        other => {
            let missing = other.and_then(|checked| checked.engine.err()).unwrap_or("what this needs".into());
            eprintln!("the new engine doesn't have {missing} yet");
            return Err(ExitCode::from(NOT_YET));
        }
    };
    Ok(ready)
}

/// What `NOZOMI_ENGINE=new` ends with for a program that needs something else.
const NOT_YET: u8 = 99;

fn uses_crate(source: &str) -> bool {
    source.lines().any(|line| line.starts_with("use Rust."))
}

fn ready_for_eval(ToRun { file, sources, facts, changes_copy, .. }: ToRun) -> Ready {
    if facts.is_parallel || facts.is_async || changes_copy || must_build(&file) {
        return Ready::Build;
    }

    Ready::Interpret(Box::new(file), sources, facts)
}

/// `run` for a program that the interpreter can't run, or not as fast as its
/// `par for` asks for.
fn run_built(path: &str, source: &str, args: &[String]) -> ExitCode {
    let work = Work::new("run");
    let built = nozomi_compiler::build::build_to_run(path, source, &work.folder);

    let program = match built {
        Ok(program) => program,
        Err(e) => return build_failed(e),
    };

    let mut command = started_as(&project::program_name(path), &program);
    let ended = run_to_end(command.args(args));
    drop(work);

    match ended {
        Ok(status) => {
            #[cfg(unix)]
            stopping::end_like(status);

            if status.code().is_none() {
                eprintln!("error: the program was stopped by {status}");
            }

            ExitCode::from(status.code().unwrap_or(1).clamp(0, 255) as u8)
        }
        Err(e) => {
            eprintln!("cannot run the program: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(unix)]
use stopping::run as run_to_end;
#[cfg(not(unix))]
fn run_to_end(command: &mut std::process::Command) -> std::io::Result<std::process::ExitStatus> {
    command.status()
}

/// A program with a name of its own, for its `--help`: the file is named after what is in it.
fn started_as(name: &Path, program: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::arg0(&mut command, name);
    command
}

/// `run --check-unsafe`: slow, and it needs Miri.
fn check_unsafe(args: &[String]) -> ExitCode {
    let (path, rest) = match project::run_target(args) {
        Ok(target) => target,
        Err(failure) => return failure,
    };

    let path = &*path;

    let source = match read(path) {
        Ok(source) => source,
        Err(failure) => return failure,
    };

    let work = Work::new("check");
    let result = nozomi_compiler::miri::run(path, &source, rest, &work.folder);

    match result {
        Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
        Err(e) => build_failed(e),
    }
}

fn refused(why: &str) -> ExitCode {
    eprintln!("error: {why}");
    ExitCode::FAILURE
}

/// The option closest to `flag`, if one is a typo away. Leading dashes and any
/// `=value` are stripped before measuring so `--foo` does not look close to `--pgo`.
fn nearest_option<'a>(flag: &str, options: &[&'a str]) -> Option<&'a str> {
    fn strip(opt: &str) -> &str {
        opt.split_once('=').map_or(opt, |(name, _)| name).trim_start_matches('-')
    }

    let bare = strip(flag);

    if bare.is_empty() {
        return None;
    }

    let best = nozomi_compiler::check::nearest(bare, options.iter().map(|opt| strip(opt)))?;
    options.iter().copied().find(|opt| strip(opt) == best)
}

/// The message for an option that `command` does not take, with a nearby real
/// option if one looks like a typo.
pub(crate) fn unknown_option_message(command: &str, flag: &str, options: &[&str]) -> String {
    match nearest_option(flag, options) {
        Some(near) => format!("`nozomi {command}` has no `{flag}`; did you mean `{near}`?"),
        None => format!("`nozomi {command}` has no `{flag}`"),
    }
}

pub(crate) fn unknown_option(command: &str, flag: &str, options: &[&str]) -> ExitCode {
    refused(&unknown_option_message(command, flag, options))
}

/// Whether `flag` is an option of `nozomi build` for a program, not `--crate`.
fn is_program_build_flag(flag: &str) -> bool {
    matches!(flag, "--debug" | "--rust" | "--pgo" | "--lto" | "--target-cpu" | "--target")
        || flag.starts_with("--lto=")
        || flag.starts_with("--target-cpu=")
        || flag.starts_with("--target=")
}

/// A word that is not a command, and not a file: say which command it may be.
fn unknown_command(word: &str) -> ExitCode {
    let near = match word {
        "compile" | "make" => Some("build"),
        "start" | "exec" | "execute" => Some("run"),
        "install" | "get" => Some("add"),
        "uninstall" => Some("remove"),
        "upgrade" => Some("update"),
        "create" => Some("new"),
        "format" => Some("fmt"),
        "version" | "-v" | "-V" => Some("--version"),
        _ => {
            let commands = || COMMANDS.iter().copied();
            // Two letters that changed places: `rnu`.
            commands().find(|c| sorted(c) == sorted(word)).or_else(|| nozomi_compiler::check::nearest(word, commands()))
        }
    };
    let help = match near {
        Some(near) => format!("did you mean `{near}`?"),
        None => "`nozomi --help` lists them".into(),
    };
    eprintln!("error: there is no command `{word}`\n  = help: {help}");
    ExitCode::FAILURE
}

fn sorted(word: &str) -> Vec<char> {
    let mut letters: Vec<char> = word.chars().collect();
    letters.sort();
    letters
}

/// `build --crate`: what Rust code can use of a file, as a crate.
fn crate_command(args: &[String]) -> ExitCode {
    let (mut path, mut out, mut depfile, mut check) = (None, None, None, false);
    let mut it = args.iter();

    while let Some(a) = it.next() {
        match a.as_str() {
            "--crate" => {}
            "--check" => check = true,
            "-o" => out = it.next().map(String::as_str),
            "--depfile" => {
                let Some(file) = it.next().filter(|f| !f.starts_with('-')) else {
                    return refused("`--depfile` needs a file path, as in `--depfile pricing.d`");
                };
                depfile = Some(file.as_str());
            }
            a if let Some(file) = a.strip_prefix("--depfile=") => {
                if file.is_empty() {
                    return refused("`--depfile` needs a file path, as in `--depfile pricing.d`");
                }
                depfile = Some(file);
            }
            a if is_program_build_flag(a) => {
                return refused(&format!("`{a}` is for a program, and `--crate` makes none"));
            }
            a if a.starts_with('-') => return unknown_option("build", a, CRATE_OPTIONS),
            _ => path = Some(a),
        }
    }

    let (Some(path), Some(folder)) = (path, out) else {
        return refused("`--crate` needs a file and a folder, as in `nozomi build --crate prices.nz -o ../prices`");
    };

    let out = Path::new(folder);
    let target = out.join("src/lib.rs");

    let source = match read(path) {
        Ok(source) => source,
        Err(failure) => {
            if let Some(dep) = depfile {
                let _ = nozomi_compiler::export::write_depfile(Path::new(dep), &target, path, None);
            }
            return failure;
        }
    };

    let work = Work::new("crate");
    let made = nozomi_compiler::export::to_crate(path, &source, out, &work.folder, VERSION);

    let mut made = match made {
        Ok(made) => made,
        Err(e) => {
            if let Some(dep) = depfile {
                let sources = match &e {
                    BuildError::Program(_, sources) => Some(sources),
                    _ => None,
                };
                let _ = nozomi_compiler::export::write_depfile(Path::new(dep), &target, path, sources);
            }
            return build_failed(e);
        }
    };

    if let Some(dep) = depfile {
        if let Err(why) = nozomi_compiler::export::write_depfile(Path::new(dep), &target, path, Some(&made.sources)) {
            return refused(&why);
        }
    }

    made.warnings.retain(|w| !PEDANTIC.contains(&w.code));
    report::warnings(&made.sources, &made.warnings);

    if !check {
        return made.write(out).map_or_else(|why| refused(&why), |()| ExitCode::SUCCESS);
    }

    let help = format!("run `nozomi build --crate {path} -o {folder}`");

    match made.first_difference(out) {
        None => ExitCode::SUCCESS,
        Some((file, None)) => refused(&format!("`{}` isn't what `{path}` makes now\n  = help: {help}", file.display())),
        Some((_, Some(maker))) => {
            let maker = maker.map_or("an older Nozomi".into(), |version| format!("another Nozomi, {version}"));
            refused(&format!(
                "`{folder}` was made by {maker}, and this one is {VERSION}\n  = help: {help}. That can change the \
                 crate although `{path}` is as it was"
            ))
        }
    }
}

/// `build --c`: what C code can use of a file, as a library with a header.
fn c_command(args: &[String]) -> ExitCode {
    let (mut path, mut out) = (None, None);
    let mut it = args.iter();

    while let Some(a) = it.next() {
        match a.as_str() {
            "--c" => {}
            "-o" => out = it.next(),
            "--crate" => return refused("`--crate` is for Rust and `--c` is for C: make them one after the other"),
            a if is_program_build_flag(a) => {
                return refused(&format!("`{a}` is for a program, and `--c` makes none"));
            }
            a if a.starts_with('-') => return unknown_option("build", a, C_OPTIONS),
            _ => path = Some(a),
        }
    }

    let (Some(path), Some(folder)) = (path, out) else {
        return refused("`--c` needs a file and a folder, as in `nozomi build --c prices.nz -o prices`");
    };

    let source = match read(path) {
        Ok(source) => source,
        Err(failure) => return failure,
    };

    let work = Work::new("c");

    let mut made = match nozomi_compiler::export::c::to_c(path, &project::library_name(path), &source, &work.folder) {
        Ok(made) => made,
        Err(e) => return build_failed(e),
    };

    made.warnings.retain(|w| !PEDANTIC.contains(&w.code));
    report::warnings(&made.sources, &made.warnings);
    made.write(Path::new(folder)).map_or_else(|why| refused(&why), |()| ExitCode::SUCCESS)
}

fn build_command(args: &[String]) -> ExitCode {
    let has = |flag: &str| args.iter().take_while(|a| *a != "--").any(|a| a == flag);

    if has("--c") {
        return c_command(args);
    }

    if has("--crate") {
        return crate_command(args);
    }

    use nozomi_compiler::build::{build_changes, build_release, to_rust};
    let (mut path, mut out, mut debug, mut rust) = (None, None, false, false);
    // What `--pgo` runs the program with.
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let run_args: Vec<String> = args.iter().skip(end + 1).cloned().collect();
    let (mut release, mut only_release) = (Release::default(), None);
    let mut it = args[..end].iter();

    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => out = it.next().map(std::path::PathBuf::from),
            "--debug" => debug = true,
            "--rust" => rust = true,
            "--pgo" => release.pgo = Some(run_args.clone()),
            "--lto=thin" => release.lto = Some(Lto::Thin),
            "--lto=fat" => release.lto = Some(Lto::Fat),
            "--target-cpu=" | "--target-cpu" => {
                return refused("`--target-cpu=` needs the name of a processor, as in `--target-cpu=native`");
            }
            "--target" => match it.next().filter(|t| !t.starts_with('-')) {
                Some(t) => release.target = Some(t.clone()),
                None => return refused("`--target` needs a system, as in `--target x86_64-unknown-linux-musl`"),
            },
            "--target=" => return refused("`--target=` needs a system, as in `--target x86_64-unknown-linux-musl`"),
            "--check" => return refused("`--check` is for `--crate`: `nozomi check` looks for errors in a program"),
            "--depfile" => return refused("`--depfile` is for `--crate`"),
            a if a.starts_with("--depfile=") => return refused("`--depfile` is for `--crate`"),
            a if a == "--lto" || a.starts_with("--lto=") => {
                return refused("`--lto` can only be `--lto=thin` or `--lto=fat`");
            }
            a if a.starts_with("--target-cpu=") => release.cpu = a.split_once('=').map(|(_, cpu)| cpu.to_string()),
            a if a.starts_with("--target=") => release.target = a.split_once('=').map(|(_, t)| t.to_string()),
            a if a.starts_with('-') => return unknown_option("build", a, BUILD_OPTIONS),
            _ => path = Some(a),
        }

        if ["--pgo", "--lto", "--target-cpu", "--target"].iter().any(|flag| a.starts_with(flag)) {
            only_release = a.split('=').next();
        }
    }

    if let (true, Some(flag)) = (debug, only_release) {
        return refused(&format!("`{flag}` makes a program fast, and `--debug` doesn't: leave one of them out"));
    }

    if end < args.len() && release.pgo.is_none() {
        return refused("what follows `--` is for the run of `--pgo`: add that, or leave them out");
    }

    // Without a file, the program of the project, which goes in its `target`.
    let (path, project) = match path {
        Some(path) => (path.clone(), None),
        None => match project::main_file("build") {
            Ok(path) => (path, project::root()),
            Err(failure) => return failure,
        },
    };

    let path = &*path;

    let source = match read(path) {
        Ok(source) => source,
        Err(failure) => return failure,
    };

    let result = if rust {
        to_rust(path, &source).map(|o| write_out(&o.source))
    } else {
        let placed = project.filter(|_| out.is_none()).map(|root| project::program_path(&root, debug));

        if let Some(folder) = placed.as_deref().and_then(std::path::Path::parent) {
            if let Err(err) = std::fs::create_dir_all(folder) {
                eprintln!("cannot make `{}`: {err}", folder.display());
                return ExitCode::FAILURE;
            }
        }

        let out = out.or(placed.clone()).unwrap_or_else(|| std::path::Path::new(path).with_extension(""));

        if out == std::path::Path::new(path) {
            eprintln!("the program would overwrite {path}: name it with `-o`");
            return ExitCode::FAILURE;
        }

        let work = Work::new("build");
        let result = if debug {
            build_changes(path, &source, &work.folder, &out)
        } else {
            build_release(path, &source, &work.folder, &out, &release)
        };
        result.map(|mut built| {
            built.warnings.retain(|w| !PEDANTIC.contains(&w.code));
            report::warnings(&built.sources, &built.warnings);

            if let Some(program) = placed {
                println!("built {}", program.display());
            }
        })
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => build_failed(e),
    }
}

/// Prints a long text. `| head` closes the pipe early, and that is no mistake.
fn write_out(text: &str) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}
