//! `nozomi repl`: try Nozomi line by line.
//!
//! Keeps the lines that worked, and runs them with each new line as a program of its own,
//! showing only what the new line printed or gave.

use crate::report::{build_failed, show};
use crate::{ready, refused, unknown_option, write_out, Ready, I64_HERE};
use nozomi_compiler::build::BuildError;
use nozomi_compiler::check::printed_as;
use nozomi_compiler::eval::run_in;
use nozomi_compiler::link::{link, EVAL};
use nozomi_compiler::report::stopped_at;
use nozomi_compiler::world::{self, Output, RtError, World};
use std::io::{self, BufRead, IsTerminal, Write};
use std::process::ExitCode;

const OPTIONS: &[&str] = &["--help"];

pub fn command(args: &[String]) -> ExitCode {
    if let Some(arg) = args.first() {
        if arg.starts_with('-') {
            return unknown_option("repl", arg, OPTIONS);
        }
        return refused(&format!("`nozomi repl` takes no `{arg}`"));
    }

    let interactive = io::stdin().is_terminal();
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut kept: Vec<String> = Vec::new();
    // What the kept lines printed when they ran. Only what comes after it is new.
    let mut shown = String::new();
    let mut line = String::new();
    let mut has_said_i64 = false;

    loop {
        if interactive {
            print!("> ");
            let _ = io::stdout().flush();
        }

        line.clear();
        match input.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => return refused(&format!("can't read a line: {e}")),
        }

        let text = line.trim_end_matches(['\r', '\n']);

        if text.trim().is_empty() {
            continue;
        }

        if let Some(done) = try_line(&kept, &shown, text) {
            write_out(&done.new);
            kept.push(done.line);
            shown = done.shown;

            if done.took_i64 && interactive && !has_said_i64 {
                eprintln!("{I64_HERE}");
                has_said_i64 = true;
            }
        }
    }

    ExitCode::SUCCESS
}

/// How a program ended, and what it printed.
type Ran = (Result<i32, RtError>, Output);

/// A line that worked.
struct Done {
    /// What the lines so far printed, and what of it is new.
    shown: String,
    new: String,
    /// The line to keep.
    line: String,
    /// Is a whole number in them an `i64` because nothing says its type?
    took_i64: bool,
}

/// Runs the lines so far with `text`. It shows the error itself if that didn't work.
fn try_line(kept: &[String], shown: &str, text: &str) -> Option<Done> {
    let mut lines = kept.to_vec();
    lines.push(text.to_string());
    let source = lines.join("\n");

    let linked = link(EVAL, &source);
    let (spec, took_i64) = if linked.errors.is_empty() {
        match printed_as(&linked.file, &linked.sources) {
            Ok(found) => found,
            Err(errors) => {
                let _ = build_failed(BuildError::Program(errors, linked.sources));
                return None;
            }
        }
    } else {
        let _ = build_failed(BuildError::Program(linked.errors, linked.sources));
        return None;
    };

    let (code, out) = run_source(&format!("{EVAL}{spec}"), &source)?;
    let new = out.strip_prefix(shown).unwrap_or(&out).to_string();

    // One that failed has said why. If it stayed, no line after it would run.
    if code != 0 {
        show(&new);
        return None;
    }

    // A line that gives a value is kept as a print, so it lends the value rather
    // than moving it, and the diff hides what it printed before.
    let line = match spec {
        "" => text.to_string(),
        ":?" => format!("print \"#{{{text}:?}}\""),
        _ => format!("print \"#{{{text}}}\""),
    };
    Some(Done { shown: out, new, line, took_i64 })
}

/// Runs `source` as `path`, giving its exit code and what it printed if no error stopped it.
fn run_source(path: &str, source: &str) -> Option<(i32, String)> {
    // The input has the lines to come, so the program finds nothing there.
    let world = World { input: Some(Default::default()), ..World::new(Vec::new(), Output::Capture(String::new())) };

    let (sources, ended) = match ready(path, source, false).ok()? {
        Ready::Run(engine, _, sources) => (sources, capture(move || engine.run(world))),
        Ready::Interpret(file, sources, facts) => (sources, capture(move || run_in(world, &file, "main", facts))),
        Ready::Build => {
            show("error: `nozomi repl` can't run a line that needs `nozomi build`\n");
            return None;
        }
    };

    match ended {
        Ok(ended) => Some(ended),
        Err(Some(e)) => {
            show(&stopped_at(&sources, &e));
            None
        }
        Err(None) => {
            show("error: the interpreter stopped\n");
            None
        }
    }
}

/// Runs a program on a big stack, as `nozomi run` does, and gives its exit code and what it printed.
fn capture(run: impl FnOnce() -> Ran + Send + 'static) -> Result<(i32, String), Option<RtError>> {
    let handle = std::thread::Builder::new()
        .stack_size(world::STACK)
        .spawn(move || {
            nozomi_compiler::small_blocks::keep_blocks();
            let (result, out) = run();
            let text = match out {
                Output::Capture(text) => text,
                _ => String::new(),
            };
            (result, text)
        })
        .expect("cannot start the interpreter thread");

    match handle.join() {
        Ok((Ok(code), text)) => Ok((code, text)),
        Ok((Err(e), _)) => Err(Some(e)),
        Err(_) => Err(None),
    }
}
