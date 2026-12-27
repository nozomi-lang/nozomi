//! Running a program and its tests in the interpreter.

use crate::diagnostics::Places;
use crate::{diagnostics, errors_of, fields, object, text, MAIN};
use nozomi_compiler::ast::File;
use nozomi_compiler::build::check_main;
use nozomi_compiler::check::{check_file_facts, Facts};
use nozomi_compiler::eval::{run_in, Output, RtError, Stream, World, USUAL_COST};
use nozomi_compiler::json::{parse, Json};
use nozomi_compiler::link::{link, link_tests, Linked, Sources};
use nozomi_compiler::must_build::{must_build, uses_tasks};
use nozomi_compiler::report;
use std::io::Cursor;

/// What the page supplies.
pub struct Page {
    pub write: fn(Stream, &str),
    /// Nanoseconds since any moment.
    pub clock: fn() -> i64,
    /// Milliseconds since 1970.
    pub unix_millis: fn() -> i64,
    /// How many calls can be inside each other.
    pub max_depth: usize,
}

impl Page {
    /// Three quarters of what the programs that need the most stack can take
    /// where it is 500 KB, as in a worker in Chrome. The main thread of a page
    /// and Node have twice as much. A worker in Safari has less that is of use
    /// until its engine has compiled the module, so a page should set 30 there.
    pub const MAX_DEPTH: usize = 130;

    fn world(&self, args: Vec<String>, input: String, out: Output) -> World {
        World {
            args,
            out,
            input: Some(Cursor::new(input)),
            clock: self.clock,
            unix_millis: self.unix_millis,
            has_system: false,
            max_calls: self.max_depth,
            max_nested: self.max_depth.saturating_mul(USUAL_COST),
        }
    }
}

struct Ready {
    file: File,
    sources: Sources,
    facts: Facts,
}

/// Why a program doesn't run.
enum Not {
    Right(Json),
    Interpreted(&'static str),
}

/// Runs the program of a request, which is `{"source": "…", "args": ["…"], "input": "…"}`.
pub fn run(request: &str, page: &Page) -> String {
    let request = parse(request).unwrap_or(Json::Null);
    let field = |name| request.get(name).and_then(Json::str).unwrap_or_default();
    let args = request.get("args").map(Json::items).unwrap_or_default();
    let args = args.iter().filter_map(Json::str).map(String::from).collect();

    let Ready { file, sources, facts } = match ready(field("source"), false) {
        Ok(ready) => ready,
        Err(not) => return refused(not),
    };

    let write = page.write;
    let world = page.world(args, field("input").to_string(), Output::Live(Box::new(write)));

    match run_in(world, &file, "main", facts).0 {
        Ok(code) => object([("exit", Json::Int(code.into()))]),
        Err(e) => object([("stopped", stopped(&sources, &e))]),
    }
}

/// Runs each test, and each example of the docs.
pub fn test(source: &str, page: &Page) -> String {
    let Ready { file, sources, facts } = match ready(source, true) {
        Ok(ready) => ready,
        Err(not) => return refused(not),
    };

    let tests = file.tests.iter().map(|test| {
        let world = page.world(vec![], String::new(), Output::Capture(String::new()));
        let (result, out) = run_in(world, &file, &test.name, facts.clone());
        let output = if let Output::Capture(output) = out { output } else { String::new() };
        fields([
            ("name", text(&test.name)),
            ("ok", Json::Bool(matches!(result, Ok(0)))),
            ("output", text(&output)),
            ("stopped", result.err().map_or(Json::Null, |e| stopped(&sources, &e))),
        ])
    });
    object([("tests", Json::Array(tests.collect()))])
}

fn stopped(sources: &Sources, e: &RtError) -> Json {
    fields([
        ("message", text(&e.msg)),
        ("at", Places::of(sources).json(&e.span).unwrap_or(Json::Null)),
        ("text", text(&report::stopped_at(sources, e))),
    ])
}

fn refused(not: Not) -> String {
    match not {
        Not::Right(diagnostics) => object([("diagnostics", diagnostics)]),
        Not::Interpreted(why) => object([("needs_build", text(why))]),
    }
}

/// Checks a program as `nozomi run` does.
fn ready(source: &str, with_examples: bool) -> Result<Ready, Not> {
    if uses_crates(source) {
        return Err(Not::Interpreted("crates"));
    }

    let wrong = |errors: &[_], sources: &Sources| Not::Right(diagnostics(sources, errors, "error"));

    let changes_copy = match check_main(MAIN, source, with_examples) {
        Ok((.., changes_copy)) => changes_copy,
        Err(e) => {
            let (mut errors, sources) = errors_of(e);
            // The interpreter runs some things that `nozomi build` can't yet.
            errors.retain(|e| e.code != "unsupported");

            if !errors.is_empty() {
                return Err(wrong(&errors, &sources));
            }

            false
        }
    };

    let link = if with_examples { link_tests } else { link };
    let Linked { file, sources, errors, .. } = link(MAIN, source);

    if !errors.is_empty() {
        return Err(wrong(&errors, &sources));
    }

    let (errors, facts) = check_file_facts(&file);

    if !errors.is_empty() {
        return Err(wrong(&errors, &sources));
    }

    match only_built(&file, changes_copy) {
        Some(why) => Err(Not::Interpreted(why)),
        None => Ok(Ready { file, sources, facts }),
    }
}

/// Without an answer for a program that has errors.
pub fn needs_build(source: &str, changes_copy: bool) -> Option<&'static str> {
    only_built(&link(MAIN, source).file, changes_copy)
}

/// Reading what a crate has needs `cargo`, so this only looks at the text.
pub fn uses_crates(source: &str) -> bool {
    source.lines().any(|line| line.starts_with("use Rust."))
}

/// A `par for` runs one item after another, so it needs no build.
fn only_built(file: &File, changes_copy: bool) -> Option<&'static str> {
    if uses_tasks(file) {
        Some("async")
    } else if changes_copy || must_build(file) {
        Some("other")
    } else {
        None
    }
}
