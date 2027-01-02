// Whole numbers that a type has no room for. `nozomi run` uses this file too.

/// Why `text` isn't read as a number of the type `of`, if it is one of another type: `65536` for a
/// `u16`. One with a point always fits, as `1e999` is `inf`.
pub fn unfit(text: &str, base: u32, of: &str) -> Option<String> {
    let digits = text.trim();
    let digits = digits.strip_prefix(['+', '-']).unwrap_or(digits);
    let is_whole = of.starts_with(['i', 'u']) && !digits.is_empty() && digits.chars().all(|c| c.is_digit(base));
    let a = if of.starts_with('i') { "an" } else { "a" };
    is_whole.then(|| format!("`{text}` doesn't fit in {a} `{of}`"))
}
