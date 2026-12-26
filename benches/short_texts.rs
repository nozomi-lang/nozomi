fn main() {
    let letters = ["ab", "cde", "fghi", "jklmn"];
    let mut state = 7u32;
    let mut texts = Vec::new();
    for _ in 0..1_500_000 {
        state = state.wrapping_mul(1103515245).wrapping_add(12345);
        let mut text = String::new();
        text.push_str(letters[((state >> 16) % 4) as usize]);
        text.push('-');
        text.push_str(letters[((state >> 20) % 4) as usize]);
        texts.push(text);
    }
    let copies = texts.clone();
    let (mut same, mut bytes) = (0, 0);
    for i in 1..copies.len() {
        if copies[i] == texts[i - 1] {
            same += 1;
        }
        bytes += copies[i].len();
    }
    println!("{same} {bytes}");
}
