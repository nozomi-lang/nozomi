//! Borrows of lists and texts that are inside of a list, a tuple or an `Option`.

pub fn joined(all: &[&[String]]) -> String {
    let rows: Vec<String> = all.iter().map(|row| row.join(" ")).collect();
    rows.join("/")
}
pub fn joined_lent(all: &[&[&str]]) -> String {
    let rows: Vec<String> = all.iter().map(|row| row.join(" ")).collect();
    rows.join("/")
}
pub fn total(all: &[&[u32]]) -> u32 {
    all.iter().map(|row| row.iter().sum::<u32>()).sum()
}
pub fn named(all: Vec<(&str, &[String])>) -> String {
    let rows: Vec<String> = all.iter().map(|(name, row)| format!("{name}: {}", row.join(" "))).collect();
    rows.join("/")
}
pub fn maybe(all: &[Option<&[String]>]) -> usize {
    all.iter().flatten().map(|row| row.len()).sum()
}
pub fn both(a: (&[String], u8), b: &(&[String], u8)) -> usize {
    a.0.len() * a.1 as usize + b.0.len() * b.1 as usize
}
pub fn arrays(all: [&[String]; 2]) -> usize {
    all[0].len() * 10 + all[1].len()
}
pub fn shown<T: std::fmt::Debug>(x: T) -> String {
    format!("{x:?}")
}
/// The row belongs to `all`, or to what it was made from.
pub fn longest<'a>(all: &[&'a [String]]) -> &'a [String] {
    all.iter().max_by_key(|row| row.len()).unwrap()
}
pub fn too_deep(all: &[&[&[String]]]) -> usize {
    all.len()
}
