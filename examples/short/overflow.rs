// Rust stops here in a debug build only. In a release build it goes on with -2147483648, unless
// you set `overflow-checks = true`. Nozomi always looks, and that can cost some time in a loop.
fn one_more(views: i32) -> i32 {
    views + 1
}

fn main() {
    let views = 2147483647_i32;
    println!("may wrap around: {}", views.wrapping_add(1));
    println!("may not: {}", one_more(views));
}
