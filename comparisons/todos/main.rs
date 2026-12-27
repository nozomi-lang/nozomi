//! Finds every TODO in the files under a folder.

use clap::Parser;
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Parser)]
struct Args {
    /// Where to look, in the folders inside it too.
    folder: PathBuf,
    /// What to look for, with a `:` after it.
    #[arg(long, default_value = "TODO")]
    word: String,
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    let count = search(&args.folder, &format!("{}: ", args.word))?;
    println!("{count} found");
    Ok(())
}

fn search(folder: &Path, mark: &str) -> io::Result<u32> {
    let mut paths: Vec<_> = fs::read_dir(folder)?.map(|entry| entry.map(|e| e.path())).collect::<Result<_, _>>()?;
    paths.sort();
    let mut count = 0;
    for path in paths.iter().filter(|p| !p.is_symlink()) {
        count += if path.is_dir() { search(path, mark)? } else { show(path, mark) };
    }
    Ok(count)
}

fn show(path: &Path, mark: &str) -> u32 {
    // A picture isn't text, so it has none.
    let Ok(text) = fs::read_to_string(path) else { return 0 };
    let mut count = 0;
    for (i, line) in text.lines().enumerate() {
        if let Some((_, todo)) = line.split_once(mark) {
            println!("{}:{}: {todo}", path.display(), i + 1);
            count += 1;
        }
    }
    count
}
