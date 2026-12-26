use std::collections::HashMap;
use std::io::{self, BufWriter, Write};

#[derive(Default)]
struct Stats {
    rows: u64,
    units: u64,
    net_cents: u64,
    max_net: u64,
}

fn main() {
    let path = std::env::args().nth(1).expect("expected input file path");
    let text = std::fs::read_to_string(&path).expect("failed to read input");
    let mut groups: HashMap<(&str, &str), Stats> = HashMap::new();
    for line in text.lines().skip(1) {
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split(',');
        let Some(_) = parts.next() else { continue };
        let (Some(region), Some(category)) = (parts.next(), parts.next()) else { continue };
        let (Some(u), Some(p), Some(d)) = (parts.next(), parts.next(), parts.next()) else { continue };
        if parts.next().is_some() {
            continue;
        }
        let (Ok(units), Ok(price), Ok(discount)) = (u.parse::<u64>(), p.parse::<u64>(), d.parse::<u64>()) else {
            continue;
        };
        let net = units * price * (10000 - discount) / 10000;
        let entry = groups.entry((region, category)).or_default();
        entry.rows += 1;
        entry.units += units;
        entry.net_cents += net;
        if net > entry.max_net {
            entry.max_net = net;
        }
    }
    let mut rows: Vec<(String, Stats)> = groups.into_iter().map(|((r, c), s)| (format!("{r},{c}"), s)).collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = BufWriter::new(io::stdout().lock());
    for (key, s) in rows {
        writeln!(out, "{key} {} {} {} {}", s.rows, s.units, s.net_cents, s.max_net).unwrap();
    }
}
