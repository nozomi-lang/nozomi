// The interpreter and built programs share this file.

/// Is it UTF-8? As `std::str::from_utf8` says, but 64 bytes at a time.
pub fn is_utf8(bytes: &[u8]) -> bool {
    let plain = bytes.chunks_exact(64).take_while(|part| is_ascii(part)).count() * 64;

    // Each block starts with the three bytes before it. After the last byte come zeros, so
    // the last character has to be whole.
    (plain..=bytes.len()).step_by(64).all(|at| match bytes.get(at.wrapping_sub(3)..at + 64) {
        Some(block) => is_right(block.try_into().unwrap()),
        None => {
            let mut block = [0; 67];
            let before = at.min(3);
            let there = &bytes[at - before..bytes.len().min(at + 64)];
            block[3 - before..][..there.len()].copy_from_slice(there);
            is_right(&block)
        }
    })
}

fn is_ascii(bytes: &[u8]) -> bool {
    bytes.iter().fold(0, |all, b| all | b) < 128
}

/// Are the last 64 bytes of a block what may come after those before them?
fn is_right(block: &[u8; 67]) -> bool {
    if u32::from_ne_bytes([block[0], block[1], block[2], 0]) & 0x80_8080 == 0 && is_ascii(&block[3..]) {
        return true;
    }

    // It doesn't stop at a wrong one, so that the processor compares many at once.
    let mut is_wrong = false;

    for i in 3..67 {
        let (third, second, last, byte) = (block[i - 3], block[i - 2], block[i - 1], block[i]);
        let is_inside = (last >= 0xc0) | (second >= 0xe0) | (third >= 0xf0);
        // Not longer than it has to be, no half of a pair in UTF-16, and not too large.
        let from = match last {
            0xe0 => 0xa0,
            0xf0 => 0x90,
            _ => 0,
        };
        let to = match last {
            0xed => 0x9f,
            0xf4 => 0x8f,
            _ => 0xf4,
        };
        is_wrong |= is_inside != (byte & 0xc0 == 0x80);
        is_wrong |= (byte < from) | (byte > to) | (byte & 0xfe == 0xc0);
    }

    !is_wrong
}
