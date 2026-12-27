// The chains of Rust work the same way, also in a `let`: there, `collect` says that you want a
// list. In Nozomi, a chain that goes into a `let` is one.
fn is_leap(year: &u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn main() {
    let leap_years = (2026..1000000000000).filter(is_leap);
    let days: Vec<_> = leap_years.map(|year| format!("Feb 29, {year}")).take(3).collect();
    println!("{}", days.join("; "));
}
