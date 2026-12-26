fn main() {
    let mut sum = 0;
    for round in 0..100u64 {
        let mut items = Vec::new();
        for i in 0..1_000_000 {
            items.push(i ^ round);
        }
        sum += items[items.len() - 1];
    }
    println!("{sum}");
}
