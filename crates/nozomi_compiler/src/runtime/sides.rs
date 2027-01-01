/// What a failed `assert` shows of a comparison. Of long sides only where they differ first, with a
/// little around it.
pub fn both_sides(left: &str, right: &str) -> std::string::String {
    const LONG: usize = 200;
    const BEFORE: usize = 40;
    const AFTER: usize = 100;
    let is_long = |side: &str| side.chars().nth(LONG).is_some();

    let (from, to) = if is_long(left) || is_long(right) {
        let same = left.chars().zip(right.chars()).take_while(|(l, r)| l == r).count();
        let first = if left == right { 0 } else { same };
        (first.saturating_sub(BEFORE), first + AFTER)
    } else {
        (0, LONG)
    };
    let shown = |side: &str| {
        let before = if from > 0 { "…" } else { "" };
        let after = if side.chars().nth(to).is_some() { "…" } else { "" };
        let text: std::string::String = side.chars().skip(from).take(to - from).collect();
        format!("{before}{text}{after}")
    };
    format!("\n  left:  {}\n  right: {}", shown(left), shown(right))
}
