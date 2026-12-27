//! The same as timed.nz, with `miniz_oxide`. It only knows DEFLATE, so `crc32fast` is there for
//! the checksum, and the start of the file is the one without a name that race.py makes.

use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input = std::fs::read(&args[1]).unwrap();
    let rounds: usize = args[2].parse().unwrap();
    let level: u8 = args[3].parse().unwrap();

    let mut times = Vec::new();
    let mut result = Vec::new();

    for _ in 0..rounds {
        // The next round can have the memory of the last one.
        result = Vec::new();
        let start = Instant::now();
        result = if level > 0 { compress(&input, level) } else { decompress(&input) };
        times.push(start.elapsed().as_nanos());
    }

    if level > 0 {
        std::fs::write(&args[4], &result).unwrap();
    }

    println!("{} {}", result.len(), crc32fast::hash(&result));
    times.iter().for_each(|time| println!("{time}"));
}

fn decompress(input: &[u8]) -> Vec<u8> {
    assert_eq!(&input[..4], [0x1f, 0x8b, 8, 0], "a gzip file without a name");
    let end = input.len() - 8;
    let out = miniz_oxide::inflate::decompress_to_vec(&input[10..end]).unwrap();
    assert_eq!(crc32fast::hash(&out).to_le_bytes(), input[end..end + 4]);
    out
}

fn compress(input: &[u8], level: u8) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    out.extend(miniz_oxide::deflate::compress_to_vec(input, level));
    out.extend(crc32fast::hash(input).to_le_bytes());
    out.extend((input.len() as u32).to_le_bytes());
    out
}
