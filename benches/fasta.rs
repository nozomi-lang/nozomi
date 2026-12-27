use std::io::{self, BufWriter, Write};

const WIDTH: usize = 60;
const ALU: &[u8] = b"GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGGGAGGCCGAGGCGGGCGGATCACCTGAGGTCAGGAGTTCGAGACCAGCCTGGCCAACATGGTGAAACCCCGTCTCTACTAAAAATACAAAAATTAGCCGGGCGTGGTGGCGCGCGCCTGTAATCCCAGCTACTCGGGAGGCTGAGGCAGGAGAATCGCTTGAACCCGGGAGGCGGAGGTTGCAGTGAGCCGAGATCGCGCCACTGCACTCCAGCCTGGGCGACAGAGCGAGACTCCGTCTCAAAAA";
const CODES: [(u8, f64); 15] = [
    (b'a', 0.27),
    (b'c', 0.12),
    (b'g', 0.12),
    (b't', 0.27),
    (b'B', 0.02),
    (b'D', 0.02),
    (b'H', 0.02),
    (b'K', 0.02),
    (b'M', 0.02),
    (b'N', 0.02),
    (b'R', 0.02),
    (b'S', 0.02),
    (b'V', 0.02),
    (b'W', 0.02),
    (b'Y', 0.02),
];
const HUMAN: [(u8, f64); 4] =
    [(b'a', 0.302954942668), (b'c', 0.1979883004921), (b'g', 0.1975473066391), (b't', 0.3015094502008)];

/// A letter, and how likely it or one before it is.
struct Letter {
    letter: u8,
    limit: f64,
}

fn letters(all: &[(u8, f64)]) -> Vec<Letter> {
    let mut limit = 0.0;
    let one = |&(letter, chance): &(u8, f64)| {
        limit += chance;
        Letter { letter, limit }
    };
    all.iter().map(one).collect()
}

fn random(seed: &mut u32) -> f64 {
    *seed = (*seed * 3877 + 29573) % 139968;
    *seed as f64 / 139968.0
}

fn pick(letters: &[Letter], at: f64) -> u8 {
    letters.iter().find(|one| at < one.limit).unwrap_or(&letters[letters.len() - 1]).letter
}

/// Writes a text again and again.
fn write_repeated(out: &mut impl Write, text: &[u8], count: usize) -> io::Result<()> {
    let twice = text.repeat(2);
    let (mut at, mut left) = (0, count);

    while left > 0 {
        let size = left.min(WIDTH);
        out.write_all(&twice[at..at + size])?;
        out.write_all(b"\n")?;
        at = (at + size) % text.len();
        left -= size;
    }

    Ok(())
}

fn write_random(out: &mut impl Write, letters: &[Letter], count: usize, seed: &mut u32) -> io::Result<()> {
    let mut line = [b'\n'; WIDTH + 1];
    let mut left = count;

    while left > 0 {
        let size = left.min(WIDTH);

        for place in &mut line[..size] {
            *place = pick(letters, random(seed));
        }

        line[size] = b'\n';
        out.write_all(&line[..=size])?;
        left -= size;
    }

    Ok(())
}

/// The whole file. `nozomi bench` also makes the inputs of two other benchmarks with it.
pub fn write(out: &mut impl Write, n: usize) -> io::Result<()> {
    let mut seed = 42;
    out.write_all(b">ONE Homo sapiens alu\n")?;
    write_repeated(out, ALU, n * 2)?;
    out.write_all(b">TWO IUB ambiguity codes\n")?;
    write_random(out, &letters(&CODES), n * 3, &mut seed)?;
    out.write_all(b">THREE Homo sapiens frequency\n")?;
    write_random(out, &letters(&HUMAN), n * 5, &mut seed)
}

fn main() -> io::Result<()> {
    let mut out = BufWriter::with_capacity(1 << 16, io::stdout().lock());
    write(&mut out, 1_000_000)?;
    out.flush()
}
