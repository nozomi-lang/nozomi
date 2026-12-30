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
//! `nozomi fmt <file.nz>` — format a file in place. It has no options, and
//! formats broken code too.
//!
//! `nozomi run <file.nz> [args…]` — run a program with the interpreter
//! (`nozomi_compiler::eval`); the arguments after the file go to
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
//! `nozomi interface <file.nz>` — print a draft of the file's `.nzi`
//! (`nozomi_compiler::interface`).
//!
//! `nozomi build <file.nz> [-o <program>] [--debug]` — compile a program to a
//! native binary, next to the file unless `-o` names a place. It goes through
//! Rust, so it needs `rustc`. `--rust` prints the Rust instead.
//! `--crate <file.nz> -o <folder>` writes a crate that Rust code can use instead,
//! and `--check` compares the one that is there (`nozomi_compiler::export`).
//! `--target-cpu=<cpu>`, `--lto=fat` and `--pgo [-- args…]` are for release builds
//! (`nozomi_compiler::release`).
//!
//! `nozomi test [file or folder…] [name…]` — run the functions with `#[test]`
//! (`testing.rs`).
//!
//! `nozomi bench [name…] [--against <git revision>]` — time the programs in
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
use nozomi_compiler::build::{check_to_run, BuildError, ToRun};
use nozomi_compiler::check::Facts;
use nozomi_compiler::disk::Work;
use nozomi_compiler::link::Sources;
use nozomi_compiler::lint::PEDANTIC;
use nozomi_compiler::must_build::must_build;
use nozomi_compiler::release::Release;
use nozomi_compiler::report::stopped_at;
use nozomi_compiler::small_blocks::{keep_blocks, SmallBlocks};
use report::{build_failed, print_diagnostic};
use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
usage:
nozomi new <name>               start a project in a new folder
nozomi init                     make a project of this folder
nozomi add <crate>              add a Rust crate to `package.toml`, such as `regex`
                                or `regex@1.10`: --path <folder> adds a package
                                in a folder, and --git <address> one in a Git
                                repository, at a --tag, --branch or --rev
nozomi remove <name>            remove a package or a Rust crate from it
nozomi update [name]            get newer versions of all of them, or of one
nozomi run <file.nz> [args…]    run a program: --check-unsafe, before the
                                file, stops at a wrong use of memory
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
                                --lto=fat takes longer to join Rust crates, and
                                --pgo learns from a run: `--` and its arguments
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
nozomi fix [file.nz]            make the fixes that need no decision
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
                                the code doesn't say: --all, when it has one
nozomi fmt <file.nz>            format the file
nozomi lsp                      run the language server over stdio
nozomi toolchain                show the Rust that `build` uses: `install`
                                downloads one for Nozomi only, and `remove`
                                removes it
nozomi bench [name…]            time the benchmarks: --against <commit>
                                compares with an older version, --flagship
                                times only the ones that do a real job, and
                                --report[=<folder>] writes the results to files.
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

/// The options that each command takes, for suggesting a typo fix.
const BUILD_OPTIONS: &[&str] = &[
    "-o",
    "--debug",
    "--rust",
    "--pgo",
    "--lto=fat",
    "--target-cpu",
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
const FMT_OPTIONS: &[&str] = &["--help"];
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

fn main() -> ExitCode {
    keep_blocks();
    let args: Result<Vec<String>, _> = std::env::args_os().skip(1).map(|arg| arg.into_string()).collect();

    let mut args = match args {
        Ok(args) => args,
        Err(arg) => {
            // As a built program says it.
            eprintln!("error: the argument {arg:?} isn't valid UTF-8");
            return ExitCode::from(2);
        }
    };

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
        println!("nozomi {}", env!("CARGO_PKG_VERSION"));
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

    // A bare `<file.nz>` runs `check`; any other word that isn't a command says which one it may be.
    match args.as_slice() {
        [path] if path.ends_with(".nz") || Path::new(path).is_file() => checked(path, false, false, None),
        [word, ..]
            if !word.starts_with('-')
                && !word.ends_with(".nz")
                && !Path::new(word).is_file()
                && !COMMANDS.contains(&word.as_str()) =>
        {
            unknown_command(word)
        }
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
        } else if arg.starts_with('-') {
            return unknown_option(cmd, arg, options);
        } else {
            paths.push(arg.as_str());
        }
    }

    match (cmd, paths.as_slice()) {
        ("check", []) => match project::main_file("check") {
            Ok(path) => checked(&path, canonical, json, None),
            Err(failure) => failure,
        },
        ("lint" | "fmt", []) => {
            let Some(root) = project::root() else { return project::no_file(cmd) };
            all_files(cmd, &project::files(&root), canonical, json, pedantic)
        }
        ("check", [path]) => checked(path, canonical, json, None),
        ("lint", [path]) => checked(path, canonical, json, Some(pedantic)),
        ("fmt", [path]) => match read(path) {
            Ok(source) => exit_code(fmt(path, &source)),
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
        eprintln!("{path}: {err}");
        ExitCode::FAILURE
    })
}

fn checked(path: &str, canonical: bool, json: bool, lint: Option<bool>) -> ExitCode {
    match read(path) {
        Ok(source) => exit_code(check(path, &source, canonical, json, lint)),
        Err(failure) => failure,
    }
}

/// `lint` or `fmt` on every file of a project. A module is linted as a part of
/// its program.
fn all_files(cmd: &str, files: &[PathBuf], canonical: bool, json: bool, pedantic: bool) -> ExitCode {
    let files: BTreeSet<PathBuf> = match cmd {
        "lint" => files.iter().map(|f| nozomi_compiler::program::main_file(f).unwrap_or(f.clone())).collect(),
        _ => files.iter().cloned().collect(),
    };

    let mut all_ok = true;

    for path in &files {
        let path = &*path.to_string_lossy();
        all_ok &= match cmd {
            "lint" => read(path).is_ok_and(|source| check(path, &source, canonical, json, Some(pedantic))),
            _ => read(path).is_ok_and(|source| fmt(path, &source)),
        };
    }

    exit_code(all_ok)
}

fn exit_code(ok: bool) -> ExitCode {
    ExitCode::from(!ok as u8)
}

/// Print a draft of a module's `.nzi`. The one it has decides what is public,
/// so `--all` must ask for the rest.
fn interface_command(args: &[String]) -> ExitCode {
    let (flags, files): (Vec<&String>, Vec<&String>) = args.iter().partition(|a| a.starts_with("--"));
    let ([path], true) = (files.as_slice(), flags.iter().all(|f| *f == "--all")) else {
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

    if flags.is_empty() && own.exists() {
        eprintln!("`{}` is there already: `--all` shows a draft with everything in `{path}`", own.display());
        return ExitCode::FAILURE;
    }

    match nozomi_compiler::build::interface(path, &source) {
        Ok(draft) => {
            write_out(&draft);
            ExitCode::SUCCESS
        }
        Err(e) => build_failed(e),
    }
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

/// Format `source` canonically and write it back in place. The formatter
/// has no options and formats broken code too, so this succeeds whatever the
/// parse said.
fn fmt(path: &str, source: &str) -> bool {
    let formatted = nozomi_syntax::format::format(source);
    let parses = |text: &str| nozomi_syntax::parser::parse_file(text).1.is_empty();

    if parses(source) && !parses(&formatted) {
        eprintln!("{path}: not formatted: the result wouldn't parse, which is a bug in `nozomi fmt`");
        return false;
    }

    let written = std::fs::write(path, &formatted);
    written.inspect_err(|err| eprintln!("{path}: {err}")).is_ok()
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
        true => nozomi_compiler::check::printed_as(&linked.file),
        false => Err(linked.errors),
    };

    match checked {
        Ok(printed_as) => run(&format!("{EVAL}{printed_as}"), &source, &[]),
        Err(errors) => build_failed(BuildError::Program(errors, linked.sources)),
    }
}

/// Checks a program and runs it.
fn run(path: &str, source: &str, rest: &[String]) -> ExitCode {
    let (file, sources, facts) = match ready(path, source, false) {
        Ok(Ready::Interpret(file, sources, facts)) => (file, sources, facts),
        Ok(Ready::Build) => return run_built(path, source, rest),
        Err(failure) => return failure,
    };

    let program_args: Vec<String> = rest.to_vec();
    // Deep recursion in the program is deep recursion in the interpreter:
    // run it on a thread with a large stack.
    let handle = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || {
            keep_blocks();
            let (result, _) =
                nozomi_compiler::eval::run_checked(&file, program_args, nozomi_compiler::eval::Output::Stdout, facts);
            match result {
                Ok(code) => code,
                Err(e) => {
                    report::show(&stopped_at(&sources, &e));
                    1
                }
            }
        })
        .expect("cannot start the interpreter thread");
    match handle.join() {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => ExitCode::from(code.clamp(1, 255) as u8),
        Err(_) => ExitCode::FAILURE,
    }
}

/// How to run a program.
enum Ready {
    Interpret(Box<File>, Sources, Facts),
    Build,
}

/// Check a program before it runs.
fn ready(path: &str, source: &str, with_examples: bool) -> Result<Ready, ExitCode> {
    // Reading what a crate has takes a while, so not twice.
    if source.lines().any(|line| line.starts_with("use Rust.")) {
        return Ok(Ready::Build);
    }

    let ToRun { file, sources, facts, uses_rust, changes_copy } =
        check_to_run(path, source, with_examples).map_err(build_failed)?;

    if uses_rust || facts.is_parallel || facts.is_async || changes_copy || must_build(&file) {
        return Ok(Ready::Build);
    }

    Ok(Ready::Interpret(Box::new(file), sources, facts))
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
    let ended = command.args(args).spawn().and_then(|mut program| wait_for(&mut program));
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
use stopping::wait_for;
#[cfg(not(unix))]
fn wait_for(program: &mut std::process::Child) -> std::io::Result<std::process::ExitStatus> {
    program.wait()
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
    matches!(flag, "--debug" | "--rust" | "--pgo" | "--lto" | "--target-cpu")
        || flag.starts_with("--lto=")
        || flag.starts_with("--target-cpu=")
}

/// A word that is not a command, and not a file: say which command it may be.
fn unknown_command(word: &str) -> ExitCode {
    let help = match nozomi_compiler::check::nearest(word, COMMANDS.iter().copied()) {
        Some(near) => format!("did you mean `{near}`?"),
        None => "`nozomi --help` lists them".into(),
    };
    eprintln!("error: there is no command `{word}`\n  = help: {help}");
    ExitCode::FAILURE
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
    let made = nozomi_compiler::export::to_crate(path, &source, out, &work.folder);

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

    match made.first_difference(out) {
        None => ExitCode::SUCCESS,
        Some(file) => refused(&format!(
            "`{}` isn't what `{path}` makes now\n  = help: run `nozomi build --crate {path} -o {folder}`",
            file.display()
        )),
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
            "--lto=fat" => release.fat_lto = true,
            "--target-cpu=" | "--target-cpu" => {
                return refused("`--target-cpu=` needs the name of a processor, as in `--target-cpu=native`");
            }
            "--check" => return refused("`--check` is for `--crate`: `nozomi check` looks for errors in a program"),
            "--depfile" => return refused("`--depfile` is for `--crate`"),
            a if a.starts_with("--depfile=") => return refused("`--depfile` is for `--crate`"),
            a if a == "--lto" || a.starts_with("--lto=") => return refused("`--lto` can only be `--lto=fat`"),
            a if a.starts_with("--target-cpu=") => release.cpu = a.split_once('=').map(|(_, cpu)| cpu.to_string()),
            a if a.starts_with('-') => return unknown_option("build", a, BUILD_OPTIONS),
            _ => path = Some(a),
        }

        if ["--pgo", "--lto", "--target-cpu"].iter().any(|flag| a.starts_with(flag)) {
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
