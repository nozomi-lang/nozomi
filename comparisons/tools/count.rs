//! Counts the lines, words and bytes of a file, as `wc` does.

use std::env;
use std::error::Error;
use std::fs::File;
use std::io::Read;

/// How much of the file it reads at a time.
const PART: usize = 1 << 17;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let (options, paths): (Vec<_>, Vec<_>) = args.iter().partition(|arg| arg.starts_with("--"));
    let path = paths.first().ok_or("usage: count [--lines] [--words] [--bytes] FILE")?;
    let wants = |name| options.is_empty() || options.iter().any(|option| *option == name);

    let mut file = File::open(path)?;
    let mut part = vec![0; PART];
    let (mut lines, mut words, mut bytes) = (0, 0, 0);
    let mut after_space = true;
    loop {
        let size = file.read(&mut part)?;
        if size == 0 {
            break;
        }
        let content = &part[..size];
        if wants("--lines") {
            lines += content.iter().filter(|&&byte| byte == b'\n').count();
        }
        if wants("--words") {
            words += count_words(content, &mut after_space);
        }
        bytes += size;
    }

    for (name, count) in [("--lines", lines), ("--words", words), ("--bytes", bytes)] {
        if wants(name) {
            print!(" {count:>7}");
        }
    }
    println!(" {path}");
    Ok(())
}

/// A word starts at each byte that isn't a space and comes after one that is, also if that was
/// the last one of the part before.
fn count_words(bytes: &[u8], after_space: &mut bool) -> usize {
    let mut count = 0;
    for byte in bytes {
        let is_space = matches!(byte, b' ' | b'\t'..=b'\r');
        if *after_space && !is_space {
            count += 1;
        }
        *after_space = is_space;
    }
    count
}
