//! Counts the lines, words and bytes of a file, as `wc` does.

use std::error::Error;
use std::{env, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let (options, paths): (Vec<_>, Vec<_>) = args.iter().partition(|arg| arg.starts_with("--"));
    let path = paths.first().ok_or("usage: count [--lines] [--words] [--bytes] FILE")?;
    let content = fs::read(path)?;
    let wants = |name| options.is_empty() || options.iter().any(|option| *option == name);

    if wants("--lines") {
        print!(" {:>7}", content.iter().filter(|&&byte| byte == b'\n').count());
    }
    if wants("--words") {
        print!(" {:>7}", count_words(&content));
    }
    if wants("--bytes") {
        print!(" {:>7}", content.len());
    }
    println!(" {path}");
    Ok(())
}

/// A word starts at each byte that isn't a space and comes after one that is.
fn count_words(bytes: &[u8]) -> usize {
    let mut count = 0;
    let mut after_space = true;
    for byte in bytes {
        let is_space = matches!(byte, b' ' | b'\t'..=b'\r');
        if after_space && !is_space {
            count += 1;
        }
        after_space = is_space;
    }
    count
}
