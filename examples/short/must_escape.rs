// The stable Rust has no `u8x32`: `std::simd` is only in the nightly one, and `std::arch` needs
// other code for each processor. But `rustc` can find out by itself that it may look at many
// bytes of a chunk at once. It does here, and doesn't with `||` in place of `|`: nothing tells you.
fn is_special(byte: &u8) -> bool {
    (*byte == b'"') | (*byte == b'\\') | (*byte < b' ')
}

fn must_escape(text: &[u8]) -> bool {
    let (chunks, rest) = text.as_chunks::<32>();
    let in_chunk = |chunk: &[u8; 32]| chunk.iter().fold(false, |any, byte| any | is_special(byte));
    chunks.iter().any(in_chunk) || rest.iter().any(is_special)
}

fn main() {
    let plain = "The next train to Kyoto leaves at 9:12. ".repeat(1000);
    let quoted = format!("{plain}\"Mind the gap!\"");
    println!("{} {}", must_escape(plain.as_bytes()), must_escape(quoted.as_bytes()));
}
