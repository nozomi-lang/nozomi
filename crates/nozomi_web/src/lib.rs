//! Nozomi's compiler and interpreter for a web page.
//!
//! ```sh
//! cargo build --profile web -p nozomi_web --target wasm32-unknown-unknown
//! ```
//!
//! makes `target/wasm32-unknown-unknown/web/nozomi_web.wasm`. `exports.rs` has
//! what a page calls and what it must supply. Text goes in as UTF-8, and JSON
//! comes out. Every place is `[start, end]` in UTF-16 units, as JavaScript counts:
//!
//! | Function | Gives |
//! | --- | --- |
//! | `tokens` | `{"kinds": ["keyword", …], "tokens": [[start, end, kind], …]}` |
//! | `check` | `{"diagnostics": […], "needs_build": null}` |
//! | `format` | `{"text": "…"}` or `{"diagnostics": […]}` |
//! | `run` | `{"exit": 0}`, `{"stopped": {…}}`, `{"diagnostics": […]}` or `{"needs_build": "async"}` |
//! | `test` | `{"tests": [{"name": "…", "ok": true, "output": "…", "stopped": null}]}`, or the last two of `run` |
//!
//! `needs_build` is `"crates"`, `"async"` or `"other"` for a program that only
//! `nozomi build` can run. `run` takes `{"source": "…", "args": […], "input": "…"}`.
//!
//! `library` isn't for the page itself, but for the website that is made with it:
//! `cargo run -q -p nozomi_web --example library` prints what the library has.

mod diagnostics;
#[cfg(target_family = "wasm")]
mod exports;
mod library;
mod program;
mod tokens;

pub use library::library;
pub use nozomi_compiler::world::Stream;
pub use program::{run, test, Page};
pub use tokens::tokens;

use diagnostics::{diagnostic, Places};
use nozomi_compiler::build::{check_main, BuildError, Checked};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::json::Json;
use nozomi_compiler::link::{syntax_error, Sources};
use nozomi_compiler::lint::PEDANTIC;
use nozomi_syntax::parser::parse_file;

/// The name that the program has in messages.
const MAIN: &str = "main.nz";

/// What `nozomi check` says.
pub fn check(source: &str) -> String {
    if tokens::uses_crates(source) {
        let errors = diagnostics(&Sources::of(MAIN, source), &syntax_errors(source), "error");
        return object([("diagnostics", errors), ("needs_build", text("crates"))]);
    }

    let (sources, problems, level, needs) = match check_main(MAIN, source) {
        Ok(Checked { file, sources, mut warnings, runs }) => {
            warnings.retain(|w| !PEDANTIC.contains(&w.code));
            let needs = (!runs).then(|| program::needs_build(&file));
            (sources, warnings, "warning", needs)
        }
        Err(e) => {
            let (errors, sources) = errors_of(e);
            (sources, errors, "error", None)
        }
    };

    let needs = needs.map_or(Json::Null, text);
    object([("diagnostics", diagnostics(&sources, &problems, level)), ("needs_build", needs)])
}

/// What `nozomi fmt` writes, if the program has no syntax errors.
pub fn format(source: &str) -> String {
    let errors = syntax_errors(source);

    if !errors.is_empty() {
        return object([("diagnostics", diagnostics(&Sources::of(MAIN, source), &errors, "error"))]);
    }

    let formatted = nozomi_syntax::format::format(source);
    // As `nozomi fmt`, which leaves the file alone if the formatter is wrong.
    let is_right = syntax_errors(&formatted).is_empty();
    object([("text", text(if is_right { &formatted } else { source }))])
}

fn syntax_errors(source: &str) -> Vec<CheckError> {
    parse_file(source).1.into_iter().map(syntax_error).collect()
}

fn errors_of(e: BuildError) -> (Vec<CheckError>, Sources) {
    match e {
        BuildError::Program(errors, sources) => (errors, sources),
        BuildError::Tool(why) | BuildError::Elsewhere(why) => {
            (vec![CheckError::new("unsupported", &(0..0), why)], Sources::of(MAIN, ""))
        }
    }
}

/// In the order of the program.
fn diagnostics(sources: &Sources, problems: &[CheckError], level: &str) -> Json {
    let places = Places::of(sources);
    let mut problems: Vec<&CheckError> = problems.iter().collect();
    problems.sort_by_key(|e| places.at(&e.span));
    Json::Array(problems.into_iter().map(|e| diagnostic(sources, &places, e, level)).collect())
}

fn text(text: &str) -> Json {
    Json::Str(text.to_string())
}

fn fields<const N: usize>(fields: [(&str, Json); N]) -> Json {
    Json::Object(fields.into_iter().map(|(name, value)| (name.to_string(), value)).collect())
}

fn object<const N: usize>(all: [(&str, Json); N]) -> String {
    fields(all).to_json_string()
}
