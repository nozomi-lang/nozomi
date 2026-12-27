//! The same as timed.nz, with `miniz_oxide`. It only knows DEFLATE, so `crc32fast` is there for
//! the checksum, and the start of the file is the one without a name that race.py makes.

use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input = std::fs::read(&args[1]).unwrap();
    let rounds: usize = args[2].parse().unwrap();
    assert_eq!(&input[..4], [0x1f, 0x8b, 8, 0], "a gzip file without a name");

    let mut times = Vec::new();
    let mut result = String::new();

    for _ in 0..rounds {
        let start = Instant::now();
        let end = input.len() - 8;
        let out = miniz_oxide::inflate::decompress_to_vec(&input[10..end]).unwrap();
        assert_eq!(crc32fast::hash(&out).to_le_bytes(), input[end..end + 4]);
        times.push(start.elapsed().as_nanos());
        result = format!("{} {}", out.len(), crc32fast::hash(&out));
    }

    println!("{result}");
    times.iter().for_each(|time| println!("{time}"));
}
