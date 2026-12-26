//! Fuzz harness. Every input must survive the whole front end:
//! `lex` → `layout` → `parse` without panicking and reconstructing its bytes
//! byte-for-byte, and `format` must not panic and must be idempotent
//! (`format(format(x)) == format(x)` — the formatter formats broken code
//! too, so it gets fed everything the parser does).
//!
//! Sources come from two generators: byte-range mutations of the doc fixtures
//! (delete, duplicate, swap or insert a random range — the same four
//! mutations as `tests/mutations.rs`, seeded from the command-line seed), and
//! random token soup over the lexer's alphabet (keywords, identifiers and
//! punctuators, with random indentation).
//!
//! The harness runs the iterations, counts failures, prints progress, and
//! shows the first failure's source and reason. Failures do not stop the run:
//! a long run (24 hours without a crash) needs the count, and each crash found
//! is fixed on its own.
//!
//! ```sh
//! timeout 60 cargo run --release --example fuzz -- <seed> <iterations>
//! ```

use std::panic::catch_unwind;

/// xorshift64: deterministic, no dependencies (same as tests/mutations.rs).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// A random index in `0..n`.
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    /// A random `usize` in `lo..=hi`.
    fn in_range(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }
}

/// Byte offsets of every char boundary (including the end), so ranges never
/// split a multi-byte character.
fn boundaries(s: &str) -> Vec<usize> {
    let mut v = vec![0];
    v.extend(s.char_indices().map(|(i, ch)| i + ch.len_utf8()));
    v
}

/// Pick a random non-empty range `[lo, hi)` from the boundaries.
fn random_range(rng: &mut Rng, bounds: &[usize]) -> (usize, usize) {
    let lo = rng.below(bounds.len() - 1);
    let hi = lo + 1 + rng.below(bounds.len() - lo - 1);
    (bounds[lo], bounds[hi])
}

/// Pick two disjoint ranges with `b2 <= c` (the second may be empty), as
/// boundary indices `i1 < i2 <= i3 <= i4`.
fn random_pair(rng: &mut Rng, bounds: &[usize]) -> (usize, usize, usize, usize) {
    let n = bounds.len(); // always >= 2
    let i1 = rng.below(n - 1); // 0..n-2
    let i2 = i1 + 1 + rng.below(n - i1 - 1); // i1+1..n-1
    let i3 = i2 + rng.below(n - i2); // i2..n-1
    let i4 = i3 + rng.below(n - i3); // i3..n-1 (may equal i3: empty range)
    (bounds[i1], bounds[i2], bounds[i3], bounds[i4])
}

/// Insertion alphabet for mutations (same set as tests/mutations.rs).
const INSERT_CHARS: &[char] =
    &['(', ')', '[', ']', '{', '}', '<', '>', '|', '=', '-', ':', '.', '\'', '"', '#', '\n', ' '];

/// One mutation of `source`: delete, duplicate, swap or insert.
fn mutate(rng: &mut Rng, source: &str) -> String {
    let bounds = boundaries(source);

    if bounds.len() < 2 {
        // A chained mutation can delete the whole fixture, leaving "":
        // its boundaries are `[0]`, so the range mutations would index
        // `bounds[1]` and panic. Only the
        // insertion applies to an empty source.
        let ch = INSERT_CHARS[rng.below(INSERT_CHARS.len())];
        return ch.to_string();
    }

    match rng.below(4) {
        0 => {
            // Delete a random range.
            let (lo, hi) = random_range(rng, &bounds);
            let mut out = String::new();
            out.push_str(&source[..lo]);
            out.push_str(&source[hi..]);
            out
        }
        1 => {
            // Duplicate a random range (inserted right after it).
            let (lo, hi) = random_range(rng, &bounds);
            let mut out = String::new();
            out.push_str(&source[..hi]);
            out.push_str(&source[lo..hi]);
            out.push_str(&source[hi..]);
            out
        }
        2 => {
            // Swap two disjoint ranges (any lengths): with
            // `a <= b <= c < d`, `[..a] [a..b] [b..c] [c..d] [d..]`
            // becomes `[..a] [c..d] [b..c] [a..b] [d..]`. Every byte is
            // kept, so the swap is always lossless.
            let (a, b, c, d) = random_pair(rng, &bounds);
            let mut out = String::new();
            out.push_str(&source[..a]);
            out.push_str(&source[c..d]);
            out.push_str(&source[b..c]);
            out.push_str(&source[a..b]);
            out.push_str(&source[d..]);
            out
        }
        _ => {
            // Insert a random character at a random boundary.
            let at = bounds[rng.below(bounds.len())];
            let ch = INSERT_CHARS[rng.below(INSERT_CHARS.len())];
            let mut out = String::new();
            out.push_str(&source[..at]);
            out.push(ch);
            out.push_str(&source[at..]);
            out
        }
    }
}

/// Apply 1..=4 mutations in a row.
fn mutate_fixture(rng: &mut Rng, source: &str) -> String {
    let mut out = source.to_string();
    let n = rng.in_range(1, 4);

    for _ in 0..n {
        out = mutate(rng, &out);
    }

    out
}

/// Token soup over the lexer's alphabet: keywords, identifiers and
/// punctuators, shuffled into lines with random indentation. Mirrors
/// `parser::tests::random_token_soup_never_panics`, plus the indentation the
/// layout rule sees.
fn token_soup(rng: &mut Rng) -> String {
    const WORDS: &[&str] = &[
        "let", "rec", "mut", "in", "and", "for", "while", "if", "then", "else", "match", "with", "when", "return",
        "next", "fun", "function", "struct", "enum", "impl", "val", "x", "y", "f", "g",
    ];
    const PUNCTS: &[&str] = &[
        "(", ")", "[", "]", "{", "}", ",", ".", "::", "->", "=", "+", "-", "*", "|", "|>", "&&", "||", "<", ">", ":",
        "~", "?", "try", "#", "@", "*", "%", "/* a */", "/*", "*/",
    ];
    let mut out = String::new();
    let lines = rng.in_range(1, 6);

    for _ in 0..lines {
        // Random indentation: 0..8 spaces (layout sees it as depth).
        let indent = rng.below(9);

        for _ in 0..indent {
            out.push(' ');
        }

        let tokens = rng.in_range(1, 8);

        for _ in 0..tokens {
            if rng.below(3) == 0 {
                out.push_str(WORDS[rng.below(WORDS.len())]);
            } else {
                out.push_str(PUNCTS[rng.below(PUNCTS.len())]);
            }

            out.push(' ');
        }

        out.push('\n');
    }

    out
}

/// Run one input through the whole front end. Returns Err with the reason on
/// panic, a non-lossless tree, or a non-idempotent format.
fn check(source: &str) -> Result<(), String> {
    let parsed = catch_unwind(|| nozomi_syntax::parse(source));

    let parsed = match parsed {
        Ok(p) => p,
        Err(_) => return Err("parse panicked".to_string()),
    };

    if parsed.tree.to_text() != source {
        return Err("tree is not lossless".to_string());
    }

    let formatted = catch_unwind(|| nozomi_syntax::format::format(source));

    let formatted = match formatted {
        Ok(f) => f,
        Err(_) => return Err("format panicked".to_string()),
    };

    let reformatted = catch_unwind(|| nozomi_syntax::format::format(&formatted));

    match reformatted {
        Ok(f2) if f2 == formatted => Ok(()),
        Ok(_) => Err("format is not idempotent".to_string()),
        Err(_) => Err("format panicked on formatted output".to_string()),
    }
}

/// Shrink `source` while it still fails `check`: drop lines, then drop
/// tokens within the remaining lines, until nothing more can go. Gives
/// whoever fixes the crash a minimal reproducer instead of the raw soup.
fn shrink(source: &str) -> String {
    let mut cur = source.to_string();
    let mut changed = true;

    while changed {
        changed = false;
        // Owned lines, so `cur` can be rewritten while iterating them.
        let lines: Vec<String> = cur.lines().map(str::to_string).collect();

        // Line-level: try deleting each line.
        for i in 0..lines.len() {
            let mut trial = String::new();

            for (j, line) in lines.iter().enumerate() {
                if j == i {
                    continue;
                }

                trial.push_str(line);
                trial.push('\n');
            }

            if check(&trial).is_err() {
                cur = trial;
                changed = true;
                break; // the `while changed` loop restarts with fresh lines
            }
        }

        if changed {
            continue;
        }

        // Token-level: try deleting each whitespace-separated token.
        for line in lines.iter() {
            let tokens: Vec<&str> = line.split_whitespace().collect();

            for (ti, _) in tokens.iter().enumerate() {
                let kept: Vec<&str> = tokens.iter().enumerate().filter(|(j, _)| *j != ti).map(|(_, t)| *t).collect();
                let new_line = kept.join(" ");
                let trial = cur.replace(line.as_str(), &new_line);

                if trial != cur && check(&trial).is_err() {
                    cur = trial;
                    changed = true;
                    break; // the `while changed` loop restarts with fresh lines
                }
            }

            if changed {
                break;
            }
        }
    }

    cur
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.len() < 2 {
        eprintln!("usage: fuzz <seed> <iterations>");
        std::process::exit(2);
    }

    let seed: u64 = args[0].parse().expect("seed must be a u64");
    let iters: usize = args[1].parse().expect("iterations must be a usize");

    // Fixture sources for the mutation generator.
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut fixtures: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {dir}: {e}"))
        .filter_map(|entry| {
            let path = entry.expect("bad dir entry").path();
            path.extension().is_some_and(|ext| ext == "nz").then_some(path)
        })
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let source = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {name}: {e}"));
            (name, source)
        })
        .collect();
    fixtures.sort();
    assert!(!fixtures.is_empty(), "no .nz fixtures found in {dir}");

    let mut rng = Rng(seed);
    // Panics print through the default hook; keep it quiet per-failure by
    // swallowing the message into the harness's own report instead.
    std::panic::set_hook(Box::new(|info| {
        // Only print the panic location line, not the whole payload.
        if let Some(loc) = info.location() {
            eprintln!("panic at {}:{}", loc.file(), loc.line());
        }
    }));

    let mut failures = 0usize;
    let mut reasons: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut first_failure: Option<(String, String, String)> = None; // (which, reason, source)
                                                                    // A panic's reason is "…panicked…"; remember its source too, so the
                                                                    // person fixing it gets a reproducer even when a later iteration panics.
    let mut first_panic: Option<(String, String)> = None; // (which, source)
    let progress_step = iters.div_ceil(10).max(1);

    for i in 0..iters {
        // Half the iterations mutate a fixture, half are token soup.
        let (source, kind) = if rng.below(2) == 0 {
            let (_, src) = &fixtures[rng.below(fixtures.len())];
            (mutate_fixture(&mut rng, src), "fixture mutation")
        } else {
            (token_soup(&mut rng), "token soup")
        };

        if let Err(reason) = check(&source) {
            failures += 1;
            *reasons.entry(reason.clone()).or_default() += 1;

            if reason.contains("panicked") && first_panic.is_none() {
                first_panic = Some((format!("iteration {i} ({kind})"), source.clone()));
            }

            if first_failure.is_none() {
                first_failure = Some((format!("iteration {i} ({kind})"), reason, source));
            }
        }

        if (i + 1) % progress_step == 0 {
            println!("progress: {}/{} (failures: {failures})", i + 1, iters);
        }
    }

    println!("fuzz done: {iters} iterations, {failures} failures (seed {seed})");

    for (r, n) in reasons {
        println!("  {n} x {r}");
    }

    if let Some((which, reason, source)) = first_failure {
        println!("first failure — {which}: {reason}\n{source}");
        let shrunk = shrink(&source);

        if shrunk != source {
            println!("shrunk (still fails: {:?}):\n{shrunk}", check(&shrunk).err());
            let f1 = nozomi_syntax::format::format(&shrunk);
            let f2 = nozomi_syntax::format::format(&f1);

            if f1 != f2 {
                println!("format(shrunk):\n{f1}");
                println!("format(format(shrunk)):\n{f2}");
            }
        }

        // Show what the second format pass changed (for debugging the
        // non-idempotent passes).
        let f1 = nozomi_syntax::format::format(&source);
        let f2 = nozomi_syntax::format::format(&f1);

        if f1 != f2 {
            println!("format(source):\n{f1}");
            println!("format(format(source)):\n{f2}");
        }
    }

    if let Some((which, source)) = first_panic {
        println!("first panic — {which}:\n{source}");
        let shrunk = shrink(&source);
        println!("panic shrunk:\n{shrunk}");
    }

    if failures > 0 {
        std::process::exit(1);
    }
}
