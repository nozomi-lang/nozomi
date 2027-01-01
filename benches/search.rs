fn main() {
    let line = "2026-12-24 10:15:03 request served in 12 ms, 200 OK\n";
    let mut text = line.repeat(80_000);
    text.push_str("2026-12-24 10:15:04 disk full\n");
    let mut sum = 0;
    for _ in 0..12 {
        sum += text.find("disk full").unwrap_or(0);
        sum += text.lines().count();
        sum += text.replace("served", "done").len();
        if text.contains("panicked") {
            sum += 1;
        }
    }
    println!("{sum} {}", text.split(' ').count());
}
