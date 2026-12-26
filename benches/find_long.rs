fn main() {
    let mut text = "2026-12-24 10:15:03 request served in 12 ms, 200 OK\n".repeat(80_000);
    text.push_str("2026-12-24 10:15:04 disk full\n");
    let mut sum = 0;
    for _ in 0..100 {
        sum += text.find("disk full").unwrap_or(0);
        if text.contains("panicked") {
            sum += 1;
        }
    }
    println!("{sum}");
}
