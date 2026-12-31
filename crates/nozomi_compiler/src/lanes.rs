//! The SIMD types: several numbers in one value, such as `f32x8`. A question
//! about each of them gives as many answers, such as a `boolx8`.

use crate::ast::BinOp;

const NUMBERS: &[(&str, usize)] = &[
    ("i8", 1),
    ("i16", 2),
    ("i32", 4),
    ("i64", 8),
    ("u8", 1),
    ("u16", 2),
    ("u32", 4),
    ("u64", 8),
    ("f32", 4),
    ("f64", 8),
];
const MOST_BYTES: usize = 64;

/// The type of one lane, and how many there are: `f32` and 8 for `f32x8`.
pub fn lanes(name: &str) -> Option<(&'static str, usize)> {
    let (of, count) = name.rsplit_once('x')?;
    let count = match count {
        "2" => 2,
        "4" => 4,
        "8" => 8,
        "16" => 16,
        "32" => 32,
        "64" => 64,
        _ => return None,
    };

    if of == "bool" {
        return Some(("bool", count));
    }

    let (of, size) = NUMBERS.iter().find(|n| n.0 == of)?;
    (size * count <= MOST_BYTES).then_some((of, count))
}

fn is_float(of: &str) -> bool {
    of.starts_with('f')
}

/// The type of `f32x8.all`, and of the others that have no `self`.
pub fn function(ty: &str, name: &str) -> Option<String> {
    let (of, _) = lanes(ty).filter(|l| l.0 != "bool")?;
    Some(match name {
        "all" => format!("{of} -> {ty}"),
        "load" => format!("Vector<{of}> -> usize -> {ty}"),
        "from" => format!("A -> {ty}"),
        _ => return None,
    })
}

/// The type of a method, where the first parameter is `self`.
pub fn method(ty: &str, name: &str) -> Option<String> {
    let (of, count) = lanes(ty)?;

    if of == "bool" {
        return Some(match name {
            "any" | "all" => format!("{ty} -> bool"),
            "count" => format!("{ty} -> usize"),
            "places" => format!("{ty} -> Vector<usize>"),
            "choose" => format!("{ty} -> T -> T -> T"),
            _ => return None,
        });
    }

    Some(match name {
        "store" => format!("{ty} -> Vector<{of}> -> usize -> ()"),
        "equal" | "less" | "greater" => format!("{ty} -> {ty} -> boolx{count}"),
        "min" | "max" => format!("{ty} -> {ty} -> {ty}"),
        "abs" if !of.starts_with('u') => format!("{ty} -> {ty}"),
        "sqrt" if is_float(of) => format!("{ty} -> {ty}"),
        "mul_add" if is_float(of) => format!("{ty} -> {ty} -> {ty} -> {ty}"),
        "sum" | "largest" | "smallest" => format!("{ty} -> {of}"),
        _ => return None,
    })
}

/// Does `op` work on lanes of this type?
pub fn has_operator(of: &str, op: BinOp) -> bool {
    use BinOp::*;

    match op {
        Add | Sub | Mul => of != "bool",
        Div => is_float(of),
        And | Or | Xor => !is_float(of),
        WrapAdd | WrapSub | WrapMul | Shl | WrapShl | Shr | Compose => of != "bool" && !is_float(of),
        _ => false,
    }
}
pub fn has_neg(of: &str) -> bool {
    of.starts_with('i') || is_float(of)
}
pub fn has_not(of: &str) -> bool {
    !is_float(of)
}

/// What a type must be where only the number of lanes is known: `8 numbers`
/// or `8 integers`.
pub fn needs(ty: &str, function: &str) -> Option<String> {
    let (of, count) = lanes(ty)?;

    match function {
        "choose" => Some(format!("{count} numbers")),
        // As with one number, a float can't become an integer.
        "from" => Some(format!("{count} {}", if is_float(of) { "numbers" } else { "integers" })),
        _ => None,
    }
}
/// Is this type what `needs` asks for? None if it asks for something else.
pub fn fits(ty: &str, need: &str) -> Option<bool> {
    let (count, what) = need.split_once(' ')?;
    let count: usize = count.parse().ok()?;
    Some(lanes(ty).is_some_and(|(of, n)| n == count && of != "bool" && (what == "numbers" || !is_float(of))))
}
