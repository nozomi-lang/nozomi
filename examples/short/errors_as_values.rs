// Rust has the same, with `?`. The `from` of Nozomi is an `impl` here. The crate `thiserror`
// writes that one for you.
use std::{fs, io};

enum BookingError {
    NoFile(io::Error),
    BadNumber(String),
}

impl From<io::Error> for BookingError {
    fn from(error: io::Error) -> Self {
        Self::NoFile(error)
    }
}

fn seats(path: &str) -> Result<u32, BookingError> {
    let text = fs::read_to_string(path)?;
    text.trim().parse().map_err(|_| BookingError::BadNumber(text.trim().to_string()))
}

fn main() -> io::Result<()> {
    fs::write("seats.txt", "four\n")?;

    for path in ["seats.txt", "no_such_file.txt"] {
        match seats(path) {
            Ok(count) => println!("{count} seats"),
            Err(BookingError::BadNumber(text)) => println!("`{text}` is not a number"),
            Err(BookingError::NoFile(error)) => println!("{path}: {error}"),
        }
    }

    fs::remove_file("seats.txt")
}
