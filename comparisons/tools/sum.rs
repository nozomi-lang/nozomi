//! Prints the SHA-256 of a file, as `sha256sum` does.

use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{self, Read};

const BLOCK: usize = 64;
/// How much of the file it reads at a time, in whole blocks.
const PART: usize = 1 << 20;

/// The first 32 bits after the point of the cube roots of the first 64 primes.
#[rustfmt::skip]
const ROUNDS: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn main() -> Result<(), Box<dyn Error>> {
    let path = env::args().nth(1).ok_or("usage: sum FILE")?;
    let words = sha256(File::open(&path)?)?;
    let sum: String = words.iter().map(|word| format!("{word:08x}")).collect();
    println!("{sum}  {path}");
    Ok(())
}

fn sha256(mut file: File) -> io::Result<[u32; 8]> {
    // The same for the square roots of the first 8 primes.
    let mut state = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut part = Vec::with_capacity(PART);
    let mut len = 0;
    loop {
        part.clear();
        len += file.by_ref().take(PART as u64).read_to_end(&mut part)?;
        let (whole, left) = part.split_at(part.len() / BLOCK * BLOCK);
        mix(&mut state, whole);
        if part.len() < PART {
            mix(&mut state, &ending(left, len));
            return Ok(state);
        }
    }
}

/// What is left after the last whole block, a 1 bit, zeros, and the length in bits.
fn ending(left: &[u8], len: usize) -> Vec<u8> {
    let mut end = left.to_vec();
    end.push(0x80);
    while end.len() % BLOCK != BLOCK - 8 {
        end.push(0);
    }
    end.extend((len as u64 * 8).to_be_bytes());
    end
}

/// Mixes whole blocks into the state.
fn mix(state: &mut [u32; 8], blocks: &[u8]) {
    let mut words = [0; 64];
    for block in blocks.chunks_exact(BLOCK) {
        for (word, bytes) in words.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_be_bytes(bytes.try_into().unwrap());
        }
        for i in 16..64 {
            let (x, y): (u32, u32) = (words[i - 15], words[i - 2]);
            let near = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let far = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            words[i] = words[i - 16].wrapping_add(near).wrapping_add(words[i - 7]).wrapping_add(far);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for (round, word) in ROUNDS.iter().zip(words) {
            let choice = (e & f) ^ (!e & g);
            let turned = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let first = h.wrapping_add(turned).wrapping_add(choice).wrapping_add(*round).wrapping_add(word);
            let most = (a & b) ^ (a & c) ^ (b & c);
            let second = (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22)).wrapping_add(most);
            (h, g, f, e) = (g, f, e, d.wrapping_add(first));
            (d, c, b, a) = (c, b, a, first.wrapping_add(second));
        }
        for (old, new) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *old = old.wrapping_add(new);
        }
    }
}
