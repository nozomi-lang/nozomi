//! The lowest, mean and highest temperature of each weather station, from lines such as
//! `Hamburg;12.0`: https://github.com/gunnarmorling/1brc
use std::collections::HashMap;
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader};

/// In tenths of a degree, so that a sum is exact.
struct Station {
    lowest: i64,
    highest: i64,
    sum: i64,
    count: i64,
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args().nth(1).ok_or("which file?")?;
    let mut stations: HashMap<String, Station> = HashMap::new();
    let mut file = BufReader::new(File::open(path)?);
    let mut line = String::new();

    while file.read_line(&mut line)? > 0 {
        let (name, number) = line.trim_end().split_once(';').ok_or_else(|| format!("no `;` in {line:?}"))?;
        let degrees: f64 = number.parse()?;
        let tenths = (degrees * 10.0).round() as i64;

        if let Some(station) = stations.get_mut(name) {
            station.lowest = station.lowest.min(tenths);
            station.highest = station.highest.max(tenths);
            station.sum += tenths;
            station.count += 1;
        } else {
            let first = Station { lowest: tenths, highest: tenths, sum: tenths, count: 1 };
            stations.insert(name.to_string(), first);
        }

        line.clear();
    }

    let mut rows: Vec<_> = stations.iter().collect();
    rows.sort_by_key(|row| row.0);
    let shown: Vec<String> = rows.iter().map(|(name, station)| show(name, station)).collect();
    println!("{{{}}}", shown.join(", "));
    Ok(())
}

fn show(name: &str, station: &Station) -> String {
    // The contest rounds a half up.
    let mean = (station.sum as f64 / station.count as f64 + 0.5).floor();
    format!("{name}={:.1}/{:.1}/{:.1}", station.lowest as f64 / 10.0, mean / 10.0, station.highest as f64 / 10.0)
}
