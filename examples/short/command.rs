// Rust reads the options with the crate `clap`. It comes with more: short names such as `-l`,
// commands inside of a command, and help in colours.
use clap::Parser;

/// Shows the start of a file.
#[derive(Parser)]
struct Args {
    /// The file to show.
    path: String,
    /// How many lines, from the start.
    #[arg(long, default_value_t = 10)]
    lines: usize,
    /// Puts its number before each line.
    #[arg(long)]
    numbers: bool,
}

fn main() -> std::io::Result<()> {
    let args = Args::parse();

    for (i, line) in std::fs::read_to_string(&args.path)?.lines().enumerate().take(args.lines) {
        if args.numbers {
            println!("{}: {line}", i + 1);
        } else {
            println!("{line}");
        }
    }

    Ok(())
}
