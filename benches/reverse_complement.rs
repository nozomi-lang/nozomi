use std::io::Write;

const WIDTH: usize = 60;

/// The letter on the other strand, for every byte. All others stay as they are.
fn complements() -> [u8; 256] {
    let mut out = std::array::from_fn(|byte| byte as u8);

    for (from, to) in b"ACGTUMRWSYKVHDBN".iter().zip(b"TGCAAKYWSRMBDHVN") {
        out[*from as usize] = *to;
        out[*from as usize + 32] = *to;
    }

    out
}

fn write_turned(out: &mut Vec<u8>, sequence: &[u8], complements: &[u8; 256]) {
    for line in sequence.rchunks(WIDTH) {
        out.extend(line.iter().rev().map(|letter| complements[*letter as usize]));
        out.push(b'\n');
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("expected input file path");
    let text = std::fs::read_to_string(&path).expect("failed to read input");
    let complements = complements();
    let mut out = Vec::new();
    let mut sequence = Vec::new();

    for line in text.lines() {
        if line.starts_with('>') {
            write_turned(&mut out, &sequence, &complements);
            sequence.clear();
            out.extend_from_slice(line.as_bytes());
            out.push(b'\n');
        } else {
            sequence.extend_from_slice(line.as_bytes());
        }
    }

    write_turned(&mut out, &sequence, &complements);
    std::io::stdout().write_all(&out).expect("failed to write");
}
