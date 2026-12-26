//! Mutations: broken input never hangs, crashes or loses text.
//!
//! A small xorshift generator with a fixed seed takes each fixture and makes
//! 2,000 broken versions (delete, duplicate or swap random byte ranges, or
//! insert random characters from `()[]{}<>|=-:.'"#\n `). For every version,
//! `parse` must not panic and `tree.to_text()` must equal the broken input.
//! The seed and the input of the first failure are printed.

use nozomi_syntax::parse;

/// xorshift64: deterministic, no dependencies.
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

/// One mutation of `source`: delete, duplicate, swap or insert.
fn mutate(rng: &mut Rng, source: &str) -> String {
    let bounds = boundaries(source);
    let chars: Vec<char> = "()[]{}<>|=-:.'\"#\n ".chars().collect();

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
            let ch = chars[rng.below(chars.len())];
            let mut out = String::new();
            out.push_str(&source[..at]);
            out.push(ch);
            out.push_str(&source[at..]);
            out
        }
    }
}

/// Parse the mutated source; returns Err on panic (caught) or a non-lossless
/// tree. Errors in the parse itself are fine — only panics and lost bytes
/// matter here.
fn check(mutated: &str) -> Result<(), String> {
    let parsed = std::panic::catch_unwind(|| parse(mutated));

    let parsed = match parsed {
        Ok(p) => p,
        Err(_) => return Err("parse panicked".to_string()),
    };

    if parsed.tree.to_text() != mutated {
        return Err("tree is not lossless".to_string());
    }

    Ok(())
}

const SEED: u64 = 0x1234_5678_9abcdef0;
const VERSIONS: usize = 2000;

#[test]
fn mutations_never_panic_or_lose_text() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir))
        .filter_map(|entry| {
            let path = entry.expect("bad dir entry").path();
            path.extension().is_some_and(|ext| ext == "nz").then_some(path)
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no .nz fixtures found in {}", dir);

    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|info| eprintln!("parse panicked: {info}")));

    // The versions of a file depend only on that file, so files can share the work.
    let first_failure = |path: &std::path::PathBuf| -> Option<(String, usize, String, String)> {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let source = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {name}: {e}"));
        let mut rng = Rng(SEED ^ name.len() as u64);
        let mut failure = None;

        for i in 0..VERSIONS {
            let mutated = mutate(&mut rng, &source);

            if let (Err(why), None) = (check(&mutated), &failure) {
                failure = Some((name.clone(), i, why, mutated));
            }
        }

        failure
    };
    let failures = std::thread::scope(|s| {
        let threads: Vec<_> = paths.iter().map(|path| s.spawn(|| first_failure(path))).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect::<Vec<_>>()
    });
    let first_failure = failures.into_iter().flatten().next();
    std::panic::set_hook(prev_hook);

    if let Some((name, i, why, input)) = first_failure {
        println!("first failure: seed {SEED:#x}, {name} version {i}: {why}");
        panic!("mutated input:\n{input}");
    }
}
