//! Prints columns of a file, as `cut` does, or with `--total 5` adds up column 5 for each
//! name in the other one, as people do with `awk`.

use std::collections::HashMap;
use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write, stdout};

/// How much of the file it reads at a time.
const PART: usize = 1 << 17;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [options @ .., columns, path] = &args[..] else {
        return Err("usage: columns [--separator TEXT] [--total N] COLUMNS FILE".into());
    };
    let option = |name| options.iter().position(|arg| arg == name).and_then(|i| options.get(i + 1));
    let separator = option("--separator").map_or(",", |text| text);
    let total: usize = option("--total").map_or(Ok(0), |n| n.parse())?;
    let wanted: Vec<usize> = columns.split(',').map(str::parse).collect::<Result<_, _>>()?;

    let file = BufReader::new(File::open(path)?);
    if total > 0 { print_totals(file, separator, wanted[0], total) } else { print_columns(file, separator, &wanted) }
}

/// The next lines: as many as a part has, and the rest of the last one. `None` at the end.
fn next_lines<'a>(file: &mut BufReader<File>, part: &'a mut Vec<u8>) -> Result<Option<&'a str>, Box<dyn Error>> {
    part.clear();
    file.by_ref().take(PART as u64).read_to_end(part)?;
    file.read_until(b'\n', part)?;
    let text = str::from_utf8(part)?;
    Ok(if text.is_empty() { None } else { Some(text.strip_suffix('\n').unwrap_or(text)) })
}

/// A line without a separator is printed as it is.
fn print_columns(mut file: BufReader<File>, separator: &str, wanted: &[usize]) -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(stdout().lock());
    let mut part = Vec::new();
    while let Some(text) = next_lines(&mut file, &mut part)? {
        for line in text.split('\n') {
            if !line.contains(separator) {
                writeln!(out, "{line}")?;
                continue;
            }
            let mut is_first = true;
            for (i, field) in line.split(separator).enumerate() {
                if wanted.contains(&(i + 1)) {
                    if !is_first {
                        out.write_all(separator.as_bytes())?;
                    }
                    out.write_all(field.as_bytes())?;
                    is_first = false;
                }
            }
            out.write_all(b"\n")?;
        }
    }
    Ok(out.flush()?)
}

/// The totals are in the order in which their names came.
fn print_totals(
    mut file: BufReader<File>,
    separator: &str,
    names: usize,
    amounts: usize,
) -> Result<(), Box<dyn Error>> {
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut totals: Vec<(String, f64)> = Vec::new();
    let mut part = Vec::new();
    while let Some(text) = next_lines(&mut file, &mut part)? {
        for line in text.split('\n') {
            let (mut name, mut amount) = ("", 0.0);
            for (i, field) in line.split(separator).enumerate() {
                if i + 1 == names {
                    name = field;
                }
                if i + 1 == amounts {
                    amount = field.trim().parse().unwrap_or(0.0);
                }
            }
            if let Some(&place) = places.get(name) {
                totals[place].1 += amount;
            } else {
                places.insert(name.into(), totals.len());
                totals.push((name.into(), amount));
            }
        }
    }
    for (name, total) in totals {
        println!("{name}{separator}{total:.2}");
    }
    Ok(())
}
