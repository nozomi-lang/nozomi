// Why a program stops: the texts that are the same in every program.

pub fn overflow(op: &str, ty: &str) -> String {
    match op {
        "-" if ty.starts_with('u') => {
            format!("the result of `-` is below 0, and `{ty}` has no such numbers (`-%` goes on at the largest one)")
        }
        "+" | "-" | "*" => {
            format!("the result of `{op}` doesn't fit in `{ty}` (`{op}%` goes on at the other end of its numbers)")
        }
        "<<" => format!("the result of `<<` doesn't fit in `{ty}` (`<<%` lets bits fall out)"),
        "<<%" | ">>" => format!("`{op}` can't move the bits of `{ty}` this far"),
        "%" => format!("`%` can't divide the lowest `{ty}` by -1"),
        _ => format!("the result of `{op}` doesn't fit in `{ty}`"),
    }
}
pub fn no_fit(number: &str, name: &str) -> String {
    format!("{number} doesn't fit in {name}")
}
pub fn misfit(number: &str, name: &str) -> String {
    format!("{number} doesn't fit in {name}: use `{name}.try_from`")
}
pub fn wrong_size(name: &str, size: usize, order: &str, found: usize) -> String {
    let s = if size == 1 { "" } else { "s" };
    format!("`{name}.from_{order}_bytes` needs {size} byte{s}, found {found}")
}
pub fn out_of_bounds(i: usize, len: usize) -> String {
    format!("index {i} is out of bounds for length {len}")
}
pub fn not_inside(start: usize, end: usize, len: usize) -> String {
    format!("the range {start}..{end} is out of bounds for length {len}")
}
pub fn not_true(what: &str, sides: Option<[&str; 2]>) -> String {
    let sides = sides.map_or(String::new(), |[left, right]| both_sides(left, right));
    format!("this isn't true: `{what}`{sides}")
}
/// A whole number as text.
pub fn digits(n: i128) -> String {
    n.to_string()
}
