//! Running a program and its tests.

use crate::diagnostics::Places;
use crate::{diagnostics, errors_of, fields, object, text, tokens, MAIN};
use nozomi_compiler::ast::File;
use nozomi_compiler::build::{check_to_run, ToRun};
use nozomi_compiler::engine;
use nozomi_compiler::eval::{Output, RtError, Stream, World, USUAL_COST};
use nozomi_compiler::json::{parse, Json};
use nozomi_compiler::link::Sources;
use nozomi_compiler::must_build::uses_tasks;
use nozomi_compiler::report;
use std::io::Cursor;
use std::sync::Arc;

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
            program: "main".into(),
            args,
            out,
            kept_bytes: 0,
            input: Some(Cursor::new(input)),
            clock: self.clock,
            unix_millis: self.unix_millis,
            has_system: false,
            max_calls: self.max_depth,
            max_nested: self.max_depth.saturating_mul(USUAL_COST),
            max_stack: usize::MAX,
        }
    }
}

struct Ready {
    engine: Arc<engine::Ready>,
    sources: Sources,
    /// The name of each test.
    tests: Vec<String>,
}

/// Why a program doesn't run.
enum Not {
    Right(Json),
    Built(&'static str),
}

/// Runs the program of a request, which is `{"source": "…", "args": ["…"], "input": "…"}`.
pub fn run(request: &str, page: &Page) -> String {
    let request = parse(request).unwrap_or(Json::Null);
    let field = |name| request.get(name).and_then(Json::str).unwrap_or_default();
    let args = request.get("args").map(Json::items).unwrap_or_default();
    let args = args.iter().filter_map(Json::str).map(String::from).collect();

    let Ready { engine, sources, .. } = match ready(field("source"), false) {
        Ok(ready) => ready,
        Err(not) => return refused(not),
    };

    let write = page.write;
    let world = page.world(args, field("input").to_string(), Output::Live(Box::new(write)));

    match engine.run(world).0 {
        Ok(code) => object([("exit", Json::Int(code.into()))]),
        Err(e) => object([("stopped", stopped(&sources, &e))]),
    }
}

/// Runs each test, and each example of the docs.
pub fn test(source: &str, page: &Page) -> String {
    let Ready { engine, sources, tests } = match ready(source, true) {
        Ok(ready) => ready,
        Err(not) => return refused(not),
    };

    let tests = tests.iter().enumerate().map(|(number, name)| {
        let world = page.world(vec![], String::new(), Output::Capture(String::new()));
        let (result, output) = engine.run_test(number, world);
        fields([
            ("name", text(name)),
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
        Not::Built(why) => object([("needs_build", text(why))]),
    }
}

/// Checks a program as `nozomi run` does.
fn ready(source: &str, with_examples: bool) -> Result<Ready, Not> {
    if tokens::uses_crates(source) {
        return Err(Not::Built("crates"));
    }

    let ToRun { file, sources, engine, .. } = check_to_run(MAIN, source, with_examples).map_err(|e| {
        let (errors, sources) = errors_of(e);
        Not::Right(diagnostics(&sources, &errors, "error"))
    })?;

    match engine {
        Ok(engine) => {
            let tests = file.tests.into_iter().map(|test| test.name).collect();
            Ok(Ready { engine, sources, tests })
        }
        Err(_) => Err(Not::Built(needs_build(&file))),
    }
}

/// Why a program that the engine can't run needs a build.
pub fn needs_build(file: &File) -> &'static str {
    if uses_tasks(file) {
        "async"
    } else {
        "other"
    }
}
