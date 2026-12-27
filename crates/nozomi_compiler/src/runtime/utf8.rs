// The interpreter and built programs share this file.

/// Is it UTF-8? As `std::str::from_utf8` says, but most text is ASCII, and that goes 64
/// bytes at a time.
pub fn is_utf8(mut bytes: &[u8]) -> bool {
    while !bytes.is_empty() {
        let is_ascii = |part: &&[u8]| part.iter().fold(0, |all, b| all | b) < 128;
        let plain = bytes.chunks_exact(64).take_while(is_ascii).count() * 64;
        bytes = &bytes[plain..];
        let mut end = bytes.len().min(64);

        // A character has at most three later bytes, and they stay with its first.
        while end > 60 && bytes.get(end).is_some_and(|b| b & 0xc0 == 0x80) {
            end -= 1;
        }

        if std::str::from_utf8(&bytes[..end]).is_err() {
            return false;
        }

        bytes = &bytes[end..];
    }

    true
}
