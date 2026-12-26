//! Speed bench for the front end (the target is 5 million lines
//! per second per core). Reads every `.nz` fixture, concatenates them into
//! one source and repeats it until the source is at least 1 million lines,
//! then times the lexer, the parse the compiler does and the one the formatter
//! does, each from the start. Run with:
//!
//! ```sh
//! timeout 120 cargo run --release --example bench
//! ```
//!
//! One big source measures the parser and not the start of each file.

use std::time::Instant;

const TARGET_LINES: usize = 1_000_000;

fn main() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {dir}: {e}"))
        .filter_map(|entry| {
            let path = entry.expect("bad dir entry").path();
            path.extension().is_some_and(|ext| ext == "nz").then_some(path)
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no .nz fixtures found in {dir}");

    // One pass over all fixtures. Each file is newline-separated, and a
    // file without a trailing newline gets one, so passes tile cleanly.
    let mut one_pass = String::new();

    for path in &paths {
        let source = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        one_pass.push_str(&source);

        if !source.ends_with('\n') {
            one_pass.push('\n');
        }
    }

    let pass_lines = one_pass.lines().count();

    let repeats = TARGET_LINES.div_ceil(pass_lines);
    let mut source = String::with_capacity(one_pass.len() * repeats);

    for _ in 0..repeats {
        source.push_str(&one_pass);
    }

    let lines = source.lines().count();

    let time = |what: &str, run: &dyn Fn() -> usize| {
        let start = Instant::now();
        let errors = run();
        let took = start.elapsed();
        println!("  {what:<10} {took:>9.1?}  {:>9.0} lines/sec  ({errors} errors)", lines as f64 / took.as_secs_f64());
    };
    println!("{} fixtures, {repeats}x each -> {lines} lines", paths.len());
    time("lex", &|| nozomi_syntax::lexer::lex(&source).errors.len());
    time("program", &|| nozomi_syntax::parser::parse_file(&source).1.len());
    time("tree", &|| nozomi_syntax::parse(&source).errors.len());
}
