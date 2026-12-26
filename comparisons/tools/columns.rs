//! Prints columns of a file, as `cut` does, or with `--total 5` adds up column 5 for each
//! name in the other one, as people do with `awk`.

use std::collections::HashMap;
use std::error::Error;
use std::io::{BufWriter, Write, stdout};
use std::{env, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [options @ .., columns, path] = &args[..] else {
        return Err("usage: columns [--separator TEXT] [--total N] COLUMNS FILE".into());
    };
    let option = |name| options.iter().position(|arg| arg == name).and_then(|i| options.get(i + 1));
    let separator = option("--separator").map_or(",", |text| text);
    let total: usize = option("--total").map_or(Ok(0), |n| n.parse())?;
    let wanted: Vec<usize> = columns.split(',').map(str::parse).collect::<Result<_, _>>()?;

    let text = fs::read_to_string(path)?;
    if text.is_empty() {
        return Ok(());
    }
    let text = text.strip_suffix('\n').unwrap_or(&text);
    if total > 0 { print_totals(text, separator, wanted[0], total) } else { print_columns(text, separator, &wanted) }
}

/// A line without a separator is printed as it is.
fn print_columns(text: &str, separator: &str, wanted: &[usize]) -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(stdout().lock());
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
    Ok(out.flush()?)
}

/// The totals are in the order in which their names came.
fn print_totals(text: &str, separator: &str, names: usize, amounts: usize) -> Result<(), Box<dyn Error>> {
    let mut places: HashMap<&str, usize> = HashMap::new();
    let mut totals: Vec<(&str, f64)> = Vec::new();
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
        let place = *places.entry(name).or_insert_with(|| {
            totals.push((name, 0.0));
            totals.len() - 1
        });
        totals[place].1 += amount;
    }
    for (name, total) in totals {
        println!("{name}{separator}{total:.2}");
    }
    Ok(())
}
