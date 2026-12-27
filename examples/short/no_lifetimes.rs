// Rust finds the same mistake, and wants `'a` in the signature for it. What you get for that: a
// change inside of `longer` can't break the code that calls it. In Nozomi it can.
fn longer<'a>(x: &'a str, y: &'a str) -> &'a str {
    if x.len() >= y.len() { x } else { y }
}

fn main() {
    let name = String::from("Shinkansen");
    let other = String::from("Tokaido");
    let best = longer(&name, &other);
    drop(name);
    println!("{best}");
}
