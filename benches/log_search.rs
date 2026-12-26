use std::io::{self, BufWriter, Write};

fn main() {
    let path = std::env::args().nth(1).expect("expected input file path");
    let text = std::fs::read_to_string(&path).expect("failed to read input");
    let mut out = BufWriter::new(io::stdout().lock());
    for line in text.lines() {
        if line.contains("ERROR: upstream timeout") {
            writeln!(out, "{line}").unwrap();
        }
    }
}
