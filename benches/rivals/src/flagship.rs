//! Flagship benchmark rivals in Rust (`memchr`, `regex`, `serde_json`,
//! `hashbrown`) and C++ (`simdjson`, compression, flat arena).

use crate::ArgRace;
use memchr::memmem;
use regex::bytes::Regex;
use serde::Deserialize;
use std::ffi::{CString, c_char};
use std::io::{self, BufWriter, Write};

unsafe extern "C" {
    fn flagship_json_filter_simdjson(path: *const c_char);
    fn flagship_binary_hash_cpp(path: *const c_char);
    safe fn flagship_graph_arena_cpp();
}

pub fn races() -> Vec<ArgRace> {
    vec![
        ("log_search", "memchr", log_search_memchr),
        ("log_search", "regex", log_search_regex),
        ("json_filter", "serde_json", json_filter_serde),
        ("json_filter", "simdjson", json_filter_simdjson),
        ("word_freq", "hashbrown", word_freq_hashbrown),
        ("csv_stats", "hashbrown", csv_stats_hashbrown),
        ("binary_hash", "C++", binary_hash_cpp),
        ("graph_arena", "C++-arena", |_| flagship_graph_arena_cpp()),
    ]
}

fn write_matching_lines(data: &[u8], mut match_at: impl FnMut(usize) -> Option<usize>) {
    let mut out = BufWriter::new(io::stdout().lock());
    let mut pos = 0;
    while let Some(hit) = match_at(pos) {
        let line_start = memchr::memrchr(b'\n', &data[..hit]).map_or(0, |i| i + 1);
        let line_end = memchr::memchr(b'\n', &data[hit..]).map_or(data.len(), |i| hit + i);
        out.write_all(&data[line_start..line_end]).unwrap();
        out.write_all(b"\n").unwrap();
        pos = (line_end + 1).min(data.len());
    }
}

fn log_search_memchr(args: &[String]) {
    let data = std::fs::read(&args[0]).expect("failed to read log input");
    let finder = memmem::Finder::new(b"ERROR: upstream timeout");
    write_matching_lines(&data, |pos| finder.find(&data[pos..]).map(|off| pos + off));
}

fn log_search_regex(args: &[String]) {
    let data = std::fs::read(&args[0]).expect("failed to read log input");
    let re = Regex::new("ERROR: upstream timeout").unwrap();
    write_matching_lines(&data, |pos| re.find(&data[pos..]).map(|m| pos + m.start()));
}

#[derive(Deserialize)]
struct Event<'a> {
    id: u64,
    service: &'a str,
    level: &'a str,
    latency_ms: u64,
}

fn json_filter_serde(args: &[String]) {
    let text = std::fs::read_to_string(&args[0]).expect("failed to read ndjson input");
    let mut out = BufWriter::new(io::stdout().lock());
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let ev: Event<'_> = serde_json::from_str(line).expect("invalid json");
        if ev.level == "error" && ev.latency_ms >= 250 {
            writeln!(out, "{} {} {}", ev.id, ev.service, ev.latency_ms).unwrap();
        }
    }
}

fn json_filter_simdjson(args: &[String]) {
    let c_path = CString::new(args[0].as_str()).expect("path has NUL byte");
    // SAFETY: `c_path` is a valid NUL-terminated string for the duration of the call.
    unsafe { flagship_json_filter_simdjson(c_path.as_ptr()) };
}

fn word_freq_hashbrown(args: &[String]) {
    let text = std::fs::read_to_string(&args[0]).expect("failed to read input").to_lowercase();
    let mut counts: hashbrown::HashMap<&str, u32> = hashbrown::HashMap::new();
    for word in text.split_whitespace() {
        *counts.entry(word).or_insert(0) += 1;
    }
    let mut pairs: Vec<(&str, u32)> = counts.into_iter().collect();
    pairs.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let mut out = BufWriter::new(io::stdout().lock());
    for (word, n) in pairs.into_iter().take(20) {
        writeln!(out, "{n:>7}  {word}").unwrap();
    }
}

#[derive(Default)]
struct Stats {
    rows: u64,
    units: u64,
    net_cents: u64,
    max_net: u64,
}

fn csv_stats_hashbrown(args: &[String]) {
    let text = std::fs::read_to_string(&args[0]).expect("failed to read csv input");
    let mut groups: hashbrown::HashMap<(&str, &str), Stats> = hashbrown::HashMap::new();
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

fn binary_hash_cpp(args: &[String]) {
    let c_path = CString::new(args[0].as_str()).expect("path has NUL byte");
    // SAFETY: `c_path` is a valid NUL-terminated string for the duration of the call.
    unsafe { flagship_binary_hash_cpp(c_path.as_ptr()) };
}
