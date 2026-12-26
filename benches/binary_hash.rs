fn adler32(bytes: &[u8]) -> u32 {
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for chunk in bytes.chunks(5552) {
        for &b in chunk {
            s1 += b as u32;
            s2 += s1;
        }
        s1 %= 65521;
        s2 %= 65521;
    }
    (s2 << 16) | s1
}

fn poly_hash(bytes: &[u8]) -> u64 {
    let mut h1: u64 = 17;
    let mut h2: u64 = 31;
    let modulus: u64 = 2_147_483_647;
    for _ in 0..3 {
        for &b in bytes {
            let x = b as u64;
            h1 = (h1 * 131 + x + 1) % modulus;
            h2 = (h2 * 257 + h1 + x) % modulus;
        }
    }
    h1 ^ (h2 << 32)
}

fn compress(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        let mut run = 1;
        while i + run < len && run < 130 && bytes[i + run] == b {
            run += 1;
        }
        if run >= 4 {
            out.push((128 + (run - 3)) as u8);
            out.push(b);
            i += run;
        } else {
            let start = i;
            let mut lit = 0;
            while i < len && lit < 127 {
                if i + 3 < len && bytes[i] == bytes[i + 1] && bytes[i] == bytes[i + 2] && bytes[i] == bytes[i + 3] {
                    break;
                }
                i += 1;
                lit += 1;
            }
            out.push((lit - 1) as u8);
            out.extend_from_slice(&bytes[start..start + lit]);
        }
    }
    out
}

fn main() {
    let path = std::env::args().nth(1).expect("expected input file path");
    let bytes = std::fs::read(&path).expect("failed to read input");
    let raw_sum = adler32(&bytes);
    let rolled = poly_hash(&bytes);
    let compressed = compress(&bytes);
    let comp_sum = adler32(&compressed);
    println!("{} {raw_sum:08x} {rolled:016x} {} {comp_sum:08x}", bytes.len(), compressed.len());
}
