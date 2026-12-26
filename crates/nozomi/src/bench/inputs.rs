//! Flagship benchmark metadata and deterministic fixed-seed input generators.
//!
//! Large inputs are generated on demand into `target/bench/inputs/` from fixed
//! seeds so nothing large is committed or downloaded, and every rival reads the
//! exact same file.

use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Bump when any input generator changes so cached files are rebuilt.
const INPUT_VERSION: &str = "flagship-v2";

#[derive(Clone, Copy)]
pub struct Flagship {
    pub name: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub input_file: Option<&'static str>,
    pub caveats: &'static str,
}

pub const FLAGSHIP: &[Flagship] = &[
    Flagship {
        name: "log_search",
        title: "Log and pattern search",
        category: "Text search",
        input_file: Some("log_search.log"),
        caveats: "`ripgrep` is a full CLI tool with argument parsing and search heuristics compared against dedicated single-purpose programs; all rivals run single-threaded on the same file.",
    },
    Flagship {
        name: "json_filter",
        title: "JSON stream and filter (NDJSON)",
        category: "JSON",
        input_file: Some("json_filter.ndjson"),
        caveats: "`jq` is a full CLI tool with a filter compiler and VM. `serde_json` deserializes into a typed struct with borrowed strings; `simdjson` uses on-demand streaming; Nozomi uses `std/json` (`Json.parse`).",
    },
    Flagship {
        name: "word_freq",
        title: "Word frequency (top 20)",
        category: "Text & maps",
        input_file: Some("word_freq.txt"),
        caveats: "All implementations read the same UTF-8 file, lowercase, split whitespace, count frequencies, and print the top 20 with alphabetical tie-breaking.",
    },
    Flagship {
        name: "csv_stats",
        title: "CSV revenue aggregation",
        category: "Data crunching",
        input_file: Some("csv_stats.csv"),
        caveats: "All implementations parse the same CSV file with exact integer arithmetic and aggregate totals per `(region, category)`.",
    },
    Flagship {
        name: "binary_hash",
        title: "Binary compression and Adler-32 checksum",
        category: "Binary / check tax",
        input_file: Some("binary_hash.bin"),
        caveats: "Measures Nozomi with always-on overflow checks against hand-tuned wrapping `+%` (`check tax`), Rust release (wrapping `+`), and C++ `-O3`.",
    },
    Flagship {
        name: "http_echo",
        title: "Multi-core async HTTP/1.1 echo server",
        category: "Async networking",
        input_file: None,
        caveats: "`hyper` is a full RFC 9112 HTTP/1.1 server stack; Nozomi and `tokio` use minimal keep-alive HTTP/1.1 framing. All run across all CPU cores with identical connections and request counts.",
    },
    Flagship {
        name: "graph_arena",
        title: "Dependency graph arena (`Pool<T>` and `Texts`)",
        category: "Arenas & graphs",
        input_file: None,
        caveats: "All implementations build the same deterministic 300,000-node DAG in a flat arena with packed string storage and run identical traversal passes.",
    },
];

pub fn find(name: &str) -> Option<&'static Flagship> {
    FLAGSHIP.iter().find(|f| f.name == name)
}

/// Ensures the deterministic input file for `name` exists in `dir`.
pub fn ensure_input(name: &str, dir: &Path) -> Result<Option<PathBuf>, String> {
    let Some(spec) = find(name) else { return Ok(None) };
    let Some(file_name) = spec.input_file else { return Ok(None) };
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(file_name);
    let stamp = dir.join(format!("{file_name}.stamp"));

    if path.exists() && std::fs::read_to_string(&stamp).ok().as_deref() == Some(INPUT_VERSION) {
        return Ok(Some(path));
    }

    let tmp = dir.join(format!("{file_name}.tmp.{}", std::process::id()));
    let mut file = std::io::BufWriter::new(std::fs::File::create(&tmp).map_err(|e| e.to_string())?);

    match name {
        "log_search" => write_logs(&mut file).map_err(|e| e.to_string())?,
        "json_filter" => write_ndjson(&mut file).map_err(|e| e.to_string())?,
        "word_freq" => write_words(&mut file).map_err(|e| e.to_string())?,
        "csv_stats" => write_csv(&mut file).map_err(|e| e.to_string())?,
        "binary_hash" => write_binary(&mut file).map_err(|e| e.to_string())?,
        _ => return Ok(None),
    }

    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    std::fs::write(&stamp, INPUT_VERSION).map_err(|e| e.to_string())?;
    Ok(Some(path))
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        ((self.next() >> 16) as usize) % bound
    }
}

/// 300,000 structured server log lines (~25 MB); ~1,500 match `ERROR: upstream timeout`.
fn write_logs(out: &mut impl Write) -> std::io::Result<()> {
    let services = ["gateway", "payments", "auth", "search", "billing", "orders", "cache", "mailer"];
    let paths = ["/api/v1/orders", "/api/v1/items", "/api/v1/users", "/health", "/api/v1/checkout", "/api/v1/search"];
    let mut rng = Rng(12601);
    let mut buf = String::with_capacity(1 << 16);

    for i in 0..300_000u32 {
        let svc = services[rng.below(services.len())];
        let path = paths[rng.below(paths.len())];
        let ms = rng.below(450) + 1;
        let pick = rng.below(200);
        let sec = i % 60;
        let min = (i / 60) % 60;
        let hour = (i / 3600) % 24;

        if pick == 0 {
            let _ = writeln!(
                buf,
                "2026-12-26T{hour:02}:{min:02}:{sec:02}Z {svc} req={i} path={path} status=504 ms={ms} ERROR: upstream timeout"
            );
        } else if pick < 12 {
            let _ = writeln!(
                buf,
                "2026-12-26T{hour:02}:{min:02}:{sec:02}Z {svc} req={i} path={path} status=429 ms={ms} WARN: rate limit hit"
            );
        } else {
            let _ = writeln!(
                buf,
                "2026-12-26T{hour:02}:{min:02}:{sec:02}Z {svc} req={i} path={path} status=200 ms={ms} INFO: request served"
            );
        }

        if buf.len() >= 1 << 15 {
            out.write_all(buf.as_bytes())?;
            buf.clear();
        }
    }

    out.write_all(buf.as_bytes())
}

/// 50,000 NDJSON event records (~5 MB).
fn write_ndjson(out: &mut impl Write) -> std::io::Result<()> {
    let services = ["gateway", "payments", "auth", "search", "billing", "orders"];
    let regions = ["eu-west", "eu-central", "us-east", "us-west", "ap-east"];
    let levels = ["info", "info", "info", "warn", "error"];
    let mut rng = Rng(12602);
    let mut buf = String::with_capacity(1 << 16);

    for i in 0..50_000u32 {
        let svc = services[rng.below(services.len())];
        let region = regions[rng.below(regions.len())];
        let level = levels[rng.below(levels.len())];
        let latency = rng.below(600) + 5;
        let ok = level != "error";
        let retries = rng.below(4);
        let _ = writeln!(
            buf,
            "{{\"id\":{i},\"service\":\"{svc}\",\"region\":\"{region}\",\"level\":\"{level}\",\"latency_ms\":{latency},\"retries\":{retries},\"ok\":{ok}}}"
        );

        if buf.len() >= 1 << 15 {
            out.write_all(buf.as_bytes())?;
            buf.clear();
        }
    }

    out.write_all(buf.as_bytes())
}

/// 1,500,000 words (~10 MB) with a Zipf-like distribution and mixed case.
fn write_words(out: &mut impl Write) -> std::io::Result<()> {
    let letters = b"etaoinshrdlucmfwypvbgkjqxz";
    let mut rng = Rng(12603);
    let mut vocab = Vec::with_capacity(20_000);

    for _ in 0..20_000 {
        let len = 3 + rng.below(7);
        let mut word = String::with_capacity(len);

        for _ in 0..len {
            word.push(letters[rng.below(12)] as char);
        }

        vocab.push(word);
    }

    let mut buf = String::with_capacity(1 << 16);

    for i in 0..1_500_000usize {
        let u = ((rng.next() >> 11) as f64) / ((1u64 << 53) as f64);
        let index = ((vocab.len() as f64) * u * u * u * u) as usize;
        let word = &vocab[index.min(vocab.len() - 1)];

        if i % 7 == 0 {
            let mut chars = word.chars();

            if let Some(first) = chars.next() {
                buf.push(first.to_ascii_uppercase());
                buf.push_str(chars.as_str());
            }
        } else {
            buf.push_str(word);
        }

        buf.push(if i % 12 == 11 { '\n' } else { ' ' });

        if buf.len() >= 1 << 15 {
            out.write_all(buf.as_bytes())?;
            buf.clear();
        }
    }

    out.write_all(buf.as_bytes())
}

/// 250,000 CSV order rows (~12 MB) with exact integer quantities and prices.
fn write_csv(out: &mut impl Write) -> std::io::Result<()> {
    let regions = ["eu-west", "eu-central", "us-east", "us-west", "ap-south"];
    let categories = ["books", "electronics", "clothing", "home", "sports", "tools"];
    let discounts = [0u32, 250, 500, 1000, 1500, 2000];
    let mut rng = Rng(12604);
    let mut buf = String::with_capacity(1 << 16);
    buf.push_str("timestamp,region,category,units,price_cents,discount_bps\n");

    for i in 0..250_000u64 {
        let ts = 1_700_000_000 + i * 3;
        let region = regions[rng.below(regions.len())];
        let category = categories[rng.below(categories.len())];
        let units = 1 + rng.below(25);
        let price_cents = 199 + rng.below(45_000);
        let discount_bps = discounts[rng.below(discounts.len())];
        let _ = writeln!(buf, "{ts},{region},{category},{units},{price_cents},{discount_bps}");

        if buf.len() >= 1 << 15 {
            out.write_all(buf.as_bytes())?;
            buf.clear();
        }
    }

    out.write_all(buf.as_bytes())
}

/// 16 MB deterministic binary payload mixing repeated runs, patterned records,
/// and pseudo-random bytes for checksum + compression benchmarking.
fn write_binary(out: &mut impl Write) -> std::io::Result<()> {
    let total = 16 * 1024 * 1024;
    let mut rng = Rng(12605);
    let mut buf = Vec::with_capacity(1 << 16);
    let mut written = 0usize;

    while written < total {
        let kind = rng.below(5);
        let remaining = total - written;

        match kind {
            0 | 1 => {
                // Repeated byte run (RLE-friendly).
                let byte = (rng.next() >> 24) as u8;
                let len = (4 + rng.below(48)).min(remaining);
                buf.resize(buf.len() + len, byte);
                written += len;
            }
            2 => {
                // Short patterned record (periodic bytes).
                let base = (rng.next() >> 16) as u8;
                let len = (16 + rng.below(64)).min(remaining);

                for k in 0..len {
                    buf.push(base.wrapping_add((k & 7) as u8));
                }

                written += len;
            }
            _ => {
                // Pseudo-random literal bytes.
                let len = (8 + rng.below(40)).min(remaining);

                for _ in 0..len {
                    buf.push((rng.next() >> 32) as u8);
                }

                written += len;
            }
        }

        if buf.len() >= 1 << 15 {
            out.write_all(&buf)?;
            buf.clear();
        }
    }

    out.write_all(&buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::sha256::sha256;

    #[test]
    fn generators_are_deterministic() {
        let mut a = Vec::new();
        let mut b = Vec::new();
        write_ndjson(&mut a).unwrap();
        write_ndjson(&mut b).unwrap();
        assert_eq!(sha256(&a), sha256(&b));
        assert!(a.len() > 500_000);
    }
}
