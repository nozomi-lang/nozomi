fn main() {
    let line = |i: u32| {
        if i % 3 == 0 {
            format!("{i} error: disk full")
        } else {
            format!("{i} request served in {} ms", i % 97)
        }
    };
    let lines: Vec<String> = (0..100_000).map(line).collect();
    let mut sum = 0;
    for _ in 0..20 {
        for line in &lines {
            if line.contains("error") {
                sum += 1;
            }
            sum += line.find(" ms").unwrap_or(0);
        }
    }
    println!("{sum}");
}
