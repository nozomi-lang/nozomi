//! What the interpreter provides in Rust: operators, formatting, and
//! stand-ins for the part of the standard library that is in `std/core`, whose
//! code works with pointers. `STAND_INS` lists them.

use crate::ast::BinOp;
use crate::check::{by_int_type, int_range, INTS};
use crate::eval::{err, refuse, Interp, R};
use crate::lanes::lanes;
use crate::link::Collection;
use crate::value::*;
use crate::Whole;
use nozomi_syntax::parser::SELECT;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::io::{BufRead, Read};
use std::ops::{Add, Div, Mul, Rem, Sub};
use std::rc::Rc;
use steps::Steps;

pub mod lanes;
pub mod steps;
mod tools;

pub type Span = std::ops::Range<usize>;

/// Every stand-in.
pub const STAND_INS: &[&str] = &[
    "print x", "eprint x", "drop x", "replace &mut x y",
    "String: len is_empty lower upper trim trim_start trim_end lines words chars bytes parse clone share push_str push insert remove clear contains starts_with ends_with split replace repeat find find_from parse_base get",
    "Vector: len is_empty pop first last last_mut clone share sum count max min reverse reversed sort enumerate push get contains insert remove swap split_off map filter fold any all find join zip sort_by sort_with par_sort par_sort_by par_sort_with extend take skip",
    "Map: len is_empty keys values clone get get_mut insert remove contains_key",
    "integers: abs pow isqrt min max clamp div_ceil is_power_of_two next_power_of_two; floats: sqrt abs floor ceil round trunc fract ieee_eq min max clamp mul_add total_cmp; char: is_digit is_alphabetic is_alphanumeric is_whitespace is_uppercase is_lowercase is_punctuation to_digit lower upper",
    "Option: is_some is_none unwrap expect unwrap_or unwrap_or_else map; Result: is_ok is_err unwrap expect unwrap_or map map_err",
    "Vector.new Vector.from Vector.filled Map.new String.new String.from String.with_capacity, <int>.from <int>.try_from f64.from, <int>.MAX <int>.MIN f64.PI",
    "Io.read_line Io.read_all Io.write_bytes",
    "Atomic.new; Atomic: load store swap fetch_add fetch_sub",
    "f32x8.all f32x8.load f32x8.from; f32x8: store equal less greater min max abs sqrt mul_add sum largest smallest; boolx8: any all count places choose",
];

/// What `Time.now` counts, from the first time it is asked.
pub fn nanos_since_start() -> i64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as i64
}

/// Minus zero is the smaller of the two zeros, on every processor. Which zero Rust
/// gives is left open, so it is settled here. If one is NaN, Rust gives the other one.
fn float_min(x: f64, y: f64) -> f64 {
    let z = x.min(y);
    if x == y && x == 0.0 && (x.is_sign_negative() || y.is_sign_negative()) {
        -0.0
    } else {
        z
    }
}
fn float_max(x: f64, y: f64) -> f64 {
    let z = x.max(y);
    if x == y && x == 0.0 && (!x.is_sign_negative() || !y.is_sign_negative()) {
        0.0
    } else {
        z
    }
}

/// Below zero for a clock that is before 1970.
pub fn unix_millis() -> i64 {
    match std::time::UNIX_EPOCH.elapsed() {
        Ok(time) => time.as_millis() as i64,
        Err(before) => -(before.duration().as_millis() as i64),
    }
}

/// The functions that need no module, and what they take.
pub const PRELUDE: &[(&str, &str)] = &[
    ("print", "T -> ()"),
    ("eprint", "T -> ()"),
    ("drop", "T -> ()"),
    ("replace", "T -> T -> T"),
    ("assert", "bool -> ()"),
    ("within", "Time.Duration -> async T -> async T"),
    ("join", "async A -> async B -> async (A, B)"),
    ("join_all", "Vector<async T> -> async Vector<T>"),
    ("try_join", "async Result<A, E> -> async Result<B, E> -> async Result<(A, B), E>"),
    ("race", "async T -> async T -> async T"),
];

pub fn is_prelude_fn(n: &str) -> bool {
    PRELUDE.iter().any(|p| p.0 == n)
}

/// Those that a program can name, without the lanes.
#[rustfmt::skip]
pub const BUILT_IN_TYPES: [&str; 24] = [
    "Vector", "Map", "String", "Atomic", "Ptr", "Task", "Option", "Result", "bool", "char", "f32", "f64",
    "i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32", "u64", "u128", "usize", "isize",
];

pub fn is_builtin_type(n: &str) -> bool {
    lanes(n).is_some() || BUILT_IN_TYPES.contains(&n) || matches!(n, "Io" | "Intrinsics" | SELECT)
}

/// `a op b` on numbers of this type, unless it overflows.
pub fn int_op(op: BinOp, a: Whole, b: Whole, ty: &str) -> Option<Whole> {
    use BinOp::*;
    by_int_type!(ty, T => {
        let shift = u32::try_from(b).ok();
        let (a, b) = (T::try_from(a).ok()?, T::try_from(b).ok()?);

        match op {
            Add => a.checked_add(b),
            Sub => a.checked_sub(b),
            Mul => a.checked_mul(b),
            Div => a.checked_div(b),
            Rem => a.checked_rem(b),
            WrapAdd => Some(a.wrapping_add(b)),
            WrapSub => Some(a.wrapping_sub(b)),
            WrapMul => Some(a.wrapping_mul(b)),
            // A bit shifted out is an overflow.
            Shl => shift.and_then(|n| a.checked_shl(n).filter(|r| r >> n == a)),
            WrapShl => shift.and_then(|n| a.checked_shl(n)),
            Shr | Compose => shift.and_then(|n| a.checked_shr(n)),
            Xor => Some(a ^ b),
            And => Some(a & b),
            Or => Some(a | b),
            _ => unreachable!(),
        }
        .map(Whole::from)
    })
}
/// What is wrong with the result of `op` on two numbers of this type. `reasons.rs` has the same.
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
/// `-a` on a number of this type.
pub fn int_neg(a: Whole, ty: &str) -> Option<Whole> {
    let (lo, hi) = int_range(ty);
    Some(-a).filter(|n| lo <= *n && *n <= hi)
}
/// `!a` on a number of this type.
pub fn int_not(a: Whole, ty: &str) -> Option<Whole> {
    by_int_type!(ty, T => T::try_from(a).ok().map(|a| (!a).into()))
}
/// A type that holds these numbers, where the checker found none: in a function
/// for any type.
pub fn some_int_type(of: &[Whole]) -> &'static str {
    if of.iter().all(|n| i64::try_from(*n).is_ok()) {
        "i64"
    } else if of.iter().any(|n| n.is_negative()) {
        "i128"
    } else {
        "u128"
    }
}

// ------------------------------------------------------------- formatting

/// A built program does this with `runtime/decimals.rs`.
fn fmt_float(is_whole: bool, f: impl std::fmt::Display) -> String {
    if is_whole {
        format!("{f:.1}")
    } else {
        f.to_string()
    }
}

pub fn display(v: &Value) -> String {
    match v {
        Value::Str(s) => s.borrow().to_string(),
        Value::Char(c) => c.to_string(),
        _ => debug(v),
    }
}

/// After an error of the type `name` that ends the program, which has no text of its own.
pub fn no_display(name: &str) -> String {
    format!("\n  = help: an `impl Display for {name}` says it in your words")
}

pub fn debug(v: &Value) -> String {
    match v {
        Value::Unit => "()".into(),
        Value::Bool(b) => b.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Large(n) => n.to_string(),
        Value::Float(f) => fmt_float(f.fract() == 0.0 && f.abs() < 1e15, f),
        Value::Single(f) => fmt_float(f.fract() == 0.0 && f.abs() < 1e15, f),
        Value::Char(c) => format!("{c:?}"),
        Value::Str(s) => format!("{:?}", s.borrow()),
        Value::Tuple(t) => format!("({})", t.borrow().iter().map(debug).collect::<Vec<_>>().join(", ")),
        Value::List(l) => format!("[{}]", l.borrow().iter().map(debug).collect::<Vec<_>>().join(", ")),
        Value::Map(m) => format!(
            "{{{}}}",
            m.borrow()
                .entries
                .iter()
                .map(|(k, v)| format!("{}: {}", debug(k), debug(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Range(r) => format!("{}..{}", r.0, r.1),
        Value::Steps(_) => "a chain".into(),
        Value::Atomic(a) => match debug(&a.borrow()) {
            n if n.starts_with('-') => format!("Atomic ({n})"),
            n => format!("Atomic {n}"),
        },
        Value::Ptr(..) | Value::Opened(_) => "*mut".into(),
        Value::Lanes(l) => format!("[{}]", l.items.iter().map(debug).collect::<Vec<_>>().join(", ")),
        Value::Lent(at) => debug(&at.get()),
        Value::Struct(o) => {
            let TypeKind::Struct { fields } = &o.ty.kind else { return o.ty.name.clone() };
            let vals = o.fields.borrow();

            if let (true, Some(nanos)) = (crate::link::is_duration(&o.ty.name), vals.first().and_then(Value::as_whole))
            {
                return duration(u64::try_from(nanos).unwrap_or(0));
            }

            if let Some(shown) = o.ty.collection.and_then(|of| collection(of, fields, &vals)) {
                return shown;
            }

            let inner: Vec<String> =
                fields.iter().zip(vals.iter()).map(|(n, v)| format!("{n}: {}", debug(v))).collect();
            format!("{} {{ {} }}", crate::link::short_name(&o.ty.name), inner.join(", "))
        }
        Value::Variant(var) => {
            let vals = var.fields.borrow();

            if let Some(names) = &var.field_names {
                let inner: Vec<String> =
                    names.iter().zip(vals.iter()).map(|(n, v)| format!("{n}: {}", debug(v))).collect();
                return format!("{} {{ {} }}", var.name, inner.join(", "));
            }

            let mut s = var.name.clone();

            for f in vals.iter().map(Value::read) {
                let d = debug(&f);
                let needs_parens = matches!(f, Value::Atomic(_))
                    || matches!(&f, Value::Variant(v) if !v.fields.borrow().is_empty() && v.field_names.is_none())
                    || f.as_whole().is_some_and(|n| n.is_negative())
                    || f.as_float().is_some_and(|x| x < 0.0);
                s.push(' ');

                if needs_parens {
                    s.push_str(&format!("({d})"));
                } else {
                    s.push_str(&d);
                }
            }

            s
        }
        Value::Func(_) => "<function>".into(),
        Value::Type(t) => format!("<type {}>", t.name),
    }
}

/// What `{:?}` shows of a collection of the library: what is in it, as `shown_collection` in
/// `rust.rs` does.
fn collection(of: Collection, names: &[String], values: &[Value]) -> Option<String> {
    let field = |name: &str| names.iter().position(|n| n == name).map(|i| values[i].read());
    let list = |name: &str| match field(name) {
        Some(Value::List(items)) => items.borrow().clone(),
        _ => vec![],
    };
    let joined = |items: Vec<String>| items.join(", ");

    match of {
        Collection::Set => {
            let Some(Value::Map(items)) = field("items") else { return None };
            Some(format!("{{{}}}", joined(items.borrow().entries.iter().map(|(k, _)| debug(k)).collect())))
        }
        Collection::SortedMap => Some(format!("{{{}}}", debug(&field("root")?))),
        Collection::SortedNode => {
            let (keys, values, nodes) = (list("keys"), list("values"), list("nodes"));
            let mut out = Vec::new();

            for i in 0..keys.len().max(nodes.len()) {
                out.extend(nodes.get(i).map(debug));
                out.extend(keys.get(i).zip(values.get(i)).map(|(k, v)| format!("{}: {}", debug(k), debug(v))));
            }

            Some(joined(out))
        }
        Collection::Deque => {
            let all = list("front").into_iter().rev().chain(list("back"));
            Some(format!("[{}]", joined(all.map(|v| debug(&v)).collect())))
        }
        Collection::Heap => Some(debug(&field("items")?)),
        Collection::List => {
            let nodes = list("nodes");
            let mut at = field("first_place")?;
            let mut out = Vec::new();

            // The place after the last one is no place.
            while let Some(Value::Struct(node)) =
                at.as_whole().and_then(|at| nodes.get(u64::try_from(at).ok()? as usize))
            {
                // Its item, and the places before and after it.
                let node = node.fields.borrow();
                let Value::Variant(item) = node[0].read() else { break };
                out.extend(item.fields.borrow().iter().map(debug));
                at = node[2].read();
            }

            Some(format!("[{}]", joined(out)))
        }
    }
}

/// The text of the `Display` of a Duration, as in `runtime.rs`.
pub fn duration(nanos: u64) -> String {
    let units = [(1_000_000_000, "s"), (1_000_000, "ms"), (1000, "us"), (1, "ns")];
    let (size, unit) = units.into_iter().find(|unit| nanos >= unit.0).unwrap_or((1, "ns"));

    match nanos % size {
        0 => format!("{}{unit}", nanos / size),
        _ => format!("{:.2}{unit}", nanos as f64 / size as f64),
    }
}

/// `#{value:spec}`
pub fn format_spec<'a>(v: &Value<'a>, spec: Option<&str>, ty: Option<&str>, span: &Span) -> R<'a, String> {
    let Some(text) = spec else { return Ok(display(v)) };
    let Some(spec) = crate::lower::parse_spec(text) else {
        return err(span, format!("`{text}` is not a format spec"));
    };

    let body = match (spec.kind, v, spec.precision) {
        (Some('?'), ..) => debug(v),
        (Some(kind), Value::Int(_) | Value::Large(_), _) => {
            let digits = hex(v.as_whole().expect("a whole number"), ty, span)?;
            if kind == 'X' {
                digits.to_uppercase()
            } else {
                digits
            }
        }
        (Some(kind), ..) => return err(span, format!("`{kind}` needs an integer, found {}", v.type_name())),
        (None, Value::Float(f), Some(p)) => format!("{f:.p$}"),
        (None, Value::Single(f), Some(p)) => format!("{f:.p$}"),
        (None, _, Some(_)) => return err(span, format!("a precision needs a float, found {}", v.type_name())),
        _ => display(v),
    };

    let gap = spec.width.saturating_sub(body.chars().count());
    let is_number = matches!(v, Value::Int(_) | Value::Large(_) | Value::Float(_) | Value::Single(_));
    Ok(match spec.align.unwrap_or(if is_number { '>' } else { '<' }) {
        '0' => {
            let (sign, digits) = body.split_at(body.starts_with('-') as usize);
            format!("{sign}{}{digits}", "0".repeat(gap))
        }
        '<' => format!("{body}{}", " ".repeat(gap)),
        '>' => format!("{}{body}", " ".repeat(gap)),
        _ => format!("{}{body}{}", " ".repeat(gap / 2), " ".repeat(gap - gap / 2)),
    })
}

/// The digits of a number as the computer stores it in its type.
fn hex<'a>(n: Whole, ty: Option<&str>, span: &Span) -> R<'a, String> {
    match ty {
        _ if !n.is_negative() => Ok(format!("{:x}", n.bits())),
        Some(ty) => Ok(by_int_type!(ty, T => format!("{:x}", n.bits() as T))),
        None => err(span, "`nozomi run` doesn't know the type of this number: build the program"),
    }
}

// ------------------------------------------------------------- operators

/// As a place or a length here, where memory may not have as many.
fn size(n: i64) -> usize {
    usize::try_from(n as u64).unwrap_or(usize::MAX)
}

pub fn index_of<'a>(i: &Value<'a>, len: usize, span: &Span) -> R<'a, usize> {
    match i {
        Value::Int(n) if *n >= 0 && size(*n) < len => Ok(size(*n)),
        Value::Int(n) => err(span, format!("index {n} is out of bounds for length {len}")),
        Value::Large(n) => err(span, format!("index {n} is out of bounds for length {len}")),
        other => err(span, format!("an index must be an integer, found {}", other.type_name())),
    }
}

/// The default a missing map entry starts from under `m[k] op= v`.
pub fn zero_like<'a>(v: &Value<'a>) -> Value<'a> {
    match v {
        Value::Float(_) => Value::Float(0.0),
        Value::Single(_) => Value::Single(0.0),
        Value::Str(_) => Value::str(""),
        Value::List(_) => Value::list(vec![]),
        _ => Value::Int(0),
    }
}

/// `==` with the `eq` or the `cmp` that the program wrote for a type.
#[cold]
fn own_eq<'a>(it: &mut Interp<'a>, method: &str, a: &Value<'a>, b: &Value<'a>, span: &Span) -> R<'a, bool> {
    match it.call_with(a, method, b, span)? {
        Value::Bool(is_equal) => Ok(is_equal),
        order => Ok(compare(it, &order, &Value::Int(0), span)?.is_eq()),
    }
}

/// The order that the program wrote for a type.
#[cold]
fn own_order<'a>(it: &mut Interp<'a>, a: &Value<'a>, b: &Value<'a>, span: &Span) -> R<'a, Ordering> {
    let order = it.call_with(a, "cmp", b, span)?;
    compare(it, &order, &Value::Int(0), span)
}

pub fn values_eq<'a>(it: &mut Interp<'a>, a: &Value<'a>, b: &Value<'a>, span: &Span) -> R<'a, bool> {
    Ok(match (a, b) {
        (Value::Unit, Value::Unit) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Int(_) | Value::Large(_), Value::Int(_) | Value::Large(_)) => a.as_whole() == b.as_whole(),
        (Value::Char(x), Value::Char(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => *x.borrow() == *y.borrow(),
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::Single(x), Value::Single(y)) => x == y,
        (Value::Tuple(x), Value::Tuple(y)) => {
            let (x, y) = (x.borrow(), y.borrow());

            if x.len() != y.len() {
                return Ok(false);
            }

            for (p, q) in x.iter().zip(y.iter()) {
                if !values_eq(it, p, q, span)? {
                    return Ok(false);
                }
            }

            true
        }
        (Value::List(x), Value::List(y)) => {
            let (x, y) = (x.borrow(), y.borrow());

            if x.len() != y.len() {
                return Ok(false);
            }

            for (p, q) in x.iter().zip(y.iter()) {
                if !values_eq(it, p, q, span)? {
                    return Ok(false);
                }
            }

            true
        }
        (Value::Map(x), Value::Map(y)) => {
            let (x, y) = (x.borrow(), y.borrow());

            if x.entries.len() != y.entries.len() {
                return Ok(false);
            }

            for (key, place) in &x.index {
                let Some(other) = y.get(key) else { return Ok(false) };

                if !values_eq(it, &x.entries[*place].1, other, span)? {
                    return Ok(false);
                }
            }

            true
        }
        (Value::Variant(x), Value::Variant(y)) => {
            if let Some(method) = x.ty.as_ref().and_then(|ty| ty.by_hand.get().eq) {
                return own_eq(it, method, a, b, span);
            }

            if x.name != y.name {
                return Ok(false);
            }

            let (fx, fy) = (x.fields.borrow(), y.fields.borrow());

            for (p, q) in fx.iter().zip(fy.iter()) {
                if !values_eq(it, p, q, span)? {
                    return Ok(false);
                }
            }

            true
        }
        (Value::Struct(x), Value::Struct(y)) => {
            if !Rc::ptr_eq(&x.ty, &y.ty) {
                return err(span, format!("`==` needs the same type on both sides: {} and {}", x.ty.name, y.ty.name));
            }

            if let Some(method) = x.ty.by_hand.get().eq {
                return own_eq(it, method, a, b, span);
            }

            let (fx, fy) = (x.fields.borrow(), y.fields.borrow());

            for (p, q) in fx.iter().zip(fy.iter()) {
                if !values_eq(it, p, q, span)? {
                    return Ok(false);
                }
            }

            true
        }
        (Value::Range(a), Value::Range(b)) => a == b,
        (Value::Lent(_), _) | (_, Value::Lent(_)) => values_eq(it, &a.read(), &b.read(), span)?,
        (x, y) if x.type_name() != y.type_name() => {
            return err(
                span,
                format!("`==` needs the same type on both sides: {} and {}", x.type_name(), y.type_name()),
            )
        }
        (x, _) => return err(span, format!("a {} can't be compared with `==`", x.type_name())),
    })
}

fn compare_in_order<'a>(it: &mut Interp<'a>, a: &[Value<'a>], b: &[Value<'a>], span: &Span) -> R<'a, Ordering> {
    for (x, y) in a.iter().zip(b) {
        let order = compare(it, x, y, span)?;

        if order != Ordering::Equal {
            return Ok(order);
        }
    }

    Ok(a.len().cmp(&b.len()))
}

/// Where a variant stands in its enum.
fn variant_place(v: &VariantVal) -> Option<usize> {
    match v.ty.as_ref().map(|t| &t.kind) {
        Some(TypeKind::Enum { variants }) => variants.iter().position(|other| other.name == v.name),
        _ => ["None", "Some", "Ok", "Err"].iter().position(|name| *name == v.name),
    }
}

/// Moves an item of a Heap up to where it belongs, as `rise` in `std/core/vector.nz`.
fn rise<'a>(it: &mut Interp<'a>, items: &mut [Value<'a>], mut i: usize, span: &Span) -> R<'a, ()> {
    while i > 0 {
        let parent = (i - 1) / 2;

        if compare(it, &items[i], &items[parent], span)? != Ordering::Greater {
            break;
        }

        items.swap(i, parent);
        i = parent;
    }

    Ok(())
}

/// Moves the first item of a Heap down to where it belongs, as `sink` there does.
fn sink<'a>(it: &mut Interp<'a>, items: &mut [Value<'a>], span: &Span) -> R<'a, ()> {
    let mut i = 0;
    let mut child = 1;

    while child < items.len() {
        let other = child + 1;

        if other < items.len() && compare(it, &items[other], &items[child], span)? == Ordering::Greater {
            child = other;
        }

        items.swap(i, child);
        i = child;
        child = 2 * i + 1;
    }

    rise(it, items, i, span)
}

/// A merge sort, because the comparison can stop the program.
pub fn sorted<T, E>(mut left: Vec<T>, compare: &mut impl FnMut(&T, &T) -> Result<Ordering, E>) -> Result<Vec<T>, E> {
    if left.len() < 2 {
        return Ok(left);
    }

    let right = left.split_off(left.len() / 2);
    let mut all = Vec::with_capacity(left.len() + right.len());
    let mut left = sorted(left, compare)?.into_iter().peekable();
    let mut right = sorted(right, compare)?.into_iter().peekable();

    while let (Some(x), Some(y)) = (left.peek(), right.peek()) {
        let is_right_first = compare(x, y)? == Ordering::Greater;
        all.extend(if is_right_first { right.next() } else { left.next() });
    }

    all.extend(left.chain(right));
    Ok(all)
}

/// Most values are numbers, and a call for each of them takes time.
#[inline]
pub fn compare<'a>(it: &mut Interp<'a>, a: &Value<'a>, b: &Value<'a>, span: &Span) -> R<'a, Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Ok(x.cmp(y)),
        _ => compare_others(it, a, b, span),
    }
}

fn compare_others<'a>(it: &mut Interp<'a>, a: &Value<'a>, b: &Value<'a>, span: &Span) -> R<'a, Ordering> {
    Ok(match (a, b) {
        (Value::Int(_) | Value::Large(_), Value::Int(_) | Value::Large(_)) => a.as_whole().cmp(&b.as_whole()),
        (Value::Float(_), Value::Float(_)) | (Value::Single(_), Value::Single(_)) => {
            match a.as_float().partial_cmp(&b.as_float()) {
                Some(o) => o,
                None => return err(span, "a NaN can't be ordered: use `total_cmp`"),
            }
        }
        (Value::Char(x), Value::Char(y)) => x.cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Str(x), Value::Str(y)) => x.borrow().cmp(&y.borrow()),
        (Value::Tuple(x), Value::Tuple(y)) => compare_in_order(it, &x.borrow(), &y.borrow(), span)?,
        (Value::List(x), Value::List(y)) => compare_in_order(it, &x.borrow(), &y.borrow(), span)?,
        (Value::Struct(x), Value::Struct(y)) => {
            if x.ty.by_hand.get().ord {
                return own_order(it, a, b, span);
            }

            compare_in_order(it, &x.fields.borrow(), &y.fields.borrow(), span)?
        }
        (Value::Variant(x), Value::Variant(y)) => {
            if x.ty.as_ref().is_some_and(|ty| ty.by_hand.get().ord) {
                return own_order(it, a, b, span);
            }

            match variant_place(x).cmp(&variant_place(y)) {
                Ordering::Equal => compare_in_order(it, &x.fields.borrow(), &y.fields.borrow(), span)?,
                order => order,
            }
        }
        (Value::Lent(_), _) | (_, Value::Lent(_)) => compare(it, &a.read(), &b.read(), span)?,
        (x, y) => return err(span, format!("can't order a {} and a {}", x.type_name(), y.type_name())),
    })
}

pub fn binop<'a>(it: &mut Interp<'a>, op: BinOp, a: Value<'a>, b: Value<'a>, span: &Span) -> R<'a, Value<'a>> {
    use BinOp::*;

    match op {
        Eq => return Ok(Value::Bool(values_eq(it, &a, &b, span)?)),
        Ne => return Ok(Value::Bool(!values_eq(it, &a, &b, span)?)),
        Lt | Le | Gt | Ge => {
            let o = compare(it, &a, &b, span)?;
            return Ok(Value::Bool(match op {
                Lt => o == Ordering::Less,
                Le => o != Ordering::Greater,
                Gt => o == Ordering::Greater,
                _ => o != Ordering::Less,
            }));
        }
        Pipe => return it.apply(&b, vec![(None, a)], span),
        _ => {}
    }

    if op == Shr || op == Compose {
        if let (Value::Func(_), Value::Func(_)) = (&a, &b) {
            return Ok(Value::Func(Rc::new(Func::Compose(a, b))));
        }
    }

    match (&a, &b) {
        (Value::Lanes(a), Value::Lanes(b)) => lanes::operator(it, op, a, b, span),
        (Value::Int(_) | Value::Large(_), Value::Int(_) | Value::Large(_)) => {
            // The checker's type for this operation, if it found one.
            let of = it.int_ops.get(span).copied();

            if matches!(b, Value::Int(0)) && matches!(op, Div | Rem) {
                return err(span, if op == Div { "division by zero" } else { "remainder by zero" });
            }

            // Most numbers are small, and so are their results.
            if let (Value::Int(x), Value::Int(y)) = (&a, &b) {
                let r = match op {
                    Add => x.checked_add(*y),
                    Sub => x.checked_sub(*y),
                    Mul => x.checked_mul(*y),
                    Div => x.checked_div(*y),
                    // `MIN % -1` overflows in the number's own type.
                    Rem if *y != -1 => x.checked_rem(*y),
                    _ => None,
                };

                let (lo, hi) = of.map_or((i64::MIN, i64::MAX), |t| t.small);

                if let Some(r) = r.filter(|r| lo <= *r && *r <= hi) {
                    return Ok(Value::Int(r));
                }
            }

            let (x, y) = a.as_whole().zip(b.as_whole()).expect("two whole numbers");

            match int_op(op, x, y, of.map_or_else(|| some_int_type(&[x, y]), |t| t.name)) {
                Some(n) => Ok(Value::whole(n)),
                None => {
                    let ty = of.map_or_else(|| some_int_type(&[x, y]), |t| t.name);
                    err(span, overflow(op.text(), ty))
                }
            }
        }
        (Value::Float(x), Value::Float(y)) => float_op(op, *x, *y, span).map(Value::Float),
        (Value::Single(x), Value::Single(y)) => float_op(op, *x, *y, span).map(Value::Single),
        (Value::Struct(x), Value::Struct(_)) if x.ty.name == crate::link::INSTANT && op == Sub => {
            let since = it.member(&a, "since", span)?;
            it.apply(&since, vec![(None, b)], span)
        }
        (Value::Struct(x), Value::Struct(y)) if crate::link::is_duration(&x.ty.name) && matches!(op, Add | Sub) => {
            let nanos = |of: &Obj<'a>| of.fields.borrow()[0].as_whole().and_then(|n| u64::try_from(n).ok());
            let (a, b) = nanos(x).zip(nanos(y)).expect("two Durations");

            let sum = match op {
                Add => a.checked_add(b).ok_or("a Duration can't be longer than 584 years"),
                _ => a.checked_sub(b).ok_or("a Duration can't be below zero"),
            };

            let sum = sum.or_else(|why| err(span, why))?;
            let fields = RefCell::new(vec![Value::whole(Whole::from(sum))]);
            Ok(Value::Struct(Rc::new(Obj { ty: x.ty.clone(), fields })))
        }
        (Value::Struct(time), n) | (n, Value::Struct(time))
            if crate::link::is_duration(&time.ty.name) && matches!(op, Mul | Div) && n.as_whole().is_some() =>
        {
            let nanos = time.fields.borrow()[0].as_whole().and_then(|n| u128::try_from(n).ok()).expect("a Duration");
            let by = u128::try_from(n.as_whole().expect("just seen"));
            let by = by.or_else(|()| err(span, "a Duration can't be below zero"))?;

            let nanos = match op {
                Mul => nanos.checked_mul(by).and_then(|n| u64::try_from(n).ok()),
                _ if by == 0 => return err(span, "division by zero"),
                _ => u64::try_from(nanos / by).ok(),
            };

            let Some(nanos) = nanos else { return err(span, "a Duration can't be longer than 584 years") };
            let fields = RefCell::new(vec![Value::whole(Whole::from(nanos))]);
            Ok(Value::Struct(Rc::new(Obj { ty: time.ty.clone(), fields })))
        }
        (Value::Bool(x), Value::Bool(y)) if op == Xor => Ok(Value::Bool(x ^ y)),
        (Value::Str(_), Value::Str(_)) if op == Add => err(span, "String has no `+`: write \"#{a}#{b}\""),
        (x, y)
            if x.as_whole().is_some() && y.as_float().is_some() || x.as_float().is_some() && y.as_whole().is_some() =>
        {
            err(
                span,
                format!(
                    "`{}` needs the same type on both sides: integer and float (convert with `f64.from`)",
                    op.text()
                ),
            )
        }
        (x, y) => err(span, format!("`{}` doesn't apply to a {} and a {}", op.text(), x.type_name(), y.type_name())),
    }
}

fn float_op<'a, T>(op: BinOp, x: T, y: T, span: &Span) -> R<'a, T>
where
    T: Add<Output = T> + Sub<Output = T> + Mul<Output = T> + Div<Output = T> + Rem<Output = T>,
{
    Ok(match op {
        BinOp::Add => x + y,
        BinOp::Sub => x - y,
        BinOp::Mul => x * y,
        BinOp::Div => x / y,
        BinOp::Rem => x % y,
        _ => return err(span, format!("`{}` doesn't apply to floats", op.text())),
    })
}

// ------------------------------------------------------------- methods

const ZERO_ARG: &[&str] = &[
    "str.len",
    "str.is_empty",
    "str.lower",
    "str.upper",
    "str.pop",
    "str.clear",
    "str.trim",
    "str.trim_start",
    "str.trim_end",
    "str.lines",
    "str.words",
    "str.chars",
    "str.bytes",
    "str.parse",
    "str.clone",
    "str.share",
    "list.len",
    "list.is_empty",
    "list.pop",
    "list.last_mut",
    "list.first",
    "list.last",
    "list.clone",
    "list.share",
    "list.sum",
    "list.product",
    "list.count",
    "list.max",
    "list.min",
    "list.reverse",
    "list.sort",
    "list.par_sort",
    "list.enumerate",
    "list.reversed",
    "list.collect",
    "list.iter",
    "list.flatten",
    "list.unzip",
    "map.len",
    "map.is_empty",
    "map.keys",
    "map.values",
    "map.clone",
    "map.share",
    "int.abs",
    "int.is_power_of_two",
    "int.next_power_of_two",
    "int.isqrt",
    "int.count_ones",
    "int.leading_zeros",
    "int.trailing_zeros",
    "int.to_le_bytes",
    "int.to_be_bytes",
    "float.sin",
    "float.cos",
    "float.tan",
    "float.asin",
    "float.acos",
    "float.atan",
    "float.exp",
    "float.ln",
    "float.log2",
    "float.log10",
    "float.is_nan",
    "float.is_infinite",
    "float.is_finite",
    "float.sqrt",
    "float.abs",
    "float.floor",
    "float.ceil",
    "float.round",
    "float.trunc",
    "float.fract",
    "char.is_digit",
    "char.is_alphabetic",
    "char.is_alphanumeric",
    "char.is_whitespace",
    "char.is_uppercase",
    "char.is_lowercase",
    "char.is_punctuation",
    "char.to_digit",
    "char.lower",
    "char.upper",
    "opt.is_some",
    "opt.is_none",
    "opt.unwrap",
    "res.is_ok",
    "res.is_err",
    "res.unwrap",
    "range.start",
    "range.is_empty",
    "range.last",
    "range.end",
    "range.len",
    "range.collect",
    "range.iter",
    "range.sum",
    "range.product",
    "range.enumerate",
    "range.reversed",
    "range.count",
    "any.clone",
    "any.share",
    "ptr.read",
    "ptr.drop_in_place",
    "ptr.is_null",
    "ptr.as_const",
];

fn kind_prefix(v: &Value) -> &'static str {
    match v {
        Value::Str(_) => "str",
        Value::List(_) | Value::Steps(_) => "list",
        Value::Map(_) => "map",
        Value::Int(_) | Value::Large(_) => "int",
        Value::Float(_) | Value::Single(_) => "float",
        Value::Char(_) => "char",
        Value::Range(_) => "range",
        Value::Atomic(_) => "atomic",
        Value::Ptr(..) => "ptr",
        Value::Variant(var) if matches!(var.name.as_str(), "Some" | "None") && var.ty.is_none() => "opt",
        Value::Variant(var) if matches!(var.name.as_str(), "Ok" | "Err") && var.ty.is_none() => "res",
        _ => "any",
    }
}

fn pointer<'a>(v: &Value<'a>, span: &Span) -> R<'a, (Slots<'a>, usize)> {
    match v {
        Value::Ptr(Some(slots), at) => Ok((slots.clone(), *at)),
        Value::Ptr(None, _) => err(span, "this pointer is null"),
        other => err(span, format!("expected a raw pointer, found a {}", other.type_name())),
    }
}
const OUTSIDE: &str = "this pointer is outside its memory, or the memory was freed";
pub fn read_slot<'a>(p: &Value<'a>, span: &Span) -> R<'a, Value<'a>> {
    let (slots, at) = pointer(p, span)?;
    let slot = slots.borrow().get(at).cloned();

    match slot {
        Some(Some(v)) => Ok(v),
        Some(None) => err(span, "nothing was written here yet"),
        None => err(span, OUTSIDE),
    }
}
pub fn write_slot<'a>(p: &Value<'a>, v: Value<'a>, span: &Span) -> R<'a, ()> {
    let (slots, at) = pointer(p, span)?;

    match slots.borrow_mut().get_mut(at) {
        Some(slot) => *slot = Some(v),
        None => return err(span, OUTSIDE),
    }

    Ok(())
}

/// `v.name` for a built-in value.
pub fn method<'a>(it: &mut Interp<'a>, v: &Value<'a>, name: &str, span: &Span) -> R<'a, Value<'a>> {
    if let Value::Lanes(l) = v {
        return match name {
            "clone" | "share" => Ok(v.clone()),
            _ if lanes::is_alone(name) => lanes::method(it, l, name, vec![], span),
            _ => Ok(Value::Func(Rc::new(Func::Builtin { name: format!("lanes.{name}"), recv: Some(v.clone()) }))),
        };
    }

    let mut full = format!("{}.{name}", kind_prefix(v));

    if matches!(name, "clone" | "share") && !matches!(kind_prefix(v), "str" | "list" | "map") {
        full = format!("any.{name}");
    }

    if name == "cmp" {
        full = "any.cmp".into();
    }

    let known = ZERO_ARG.contains(&full.as_str()) || WITH_ARGS.contains(&full.as_str());

    if !known {
        return err(span, format!("a {} has no field or method `{name}`", v.type_name()));
    }

    if ZERO_ARG.contains(&full.as_str()) {
        return it.builtin(&full, Some(v.clone()), vec![], span);
    }

    Ok(Value::Func(Rc::new(Func::Builtin { name: full, recv: Some(v.clone()) })))
}

/// `ß` in upper case is two characters, which isn't a `char`.
fn only(mut chars: impl Iterator<Item = char>) -> Option<char> {
    chars.next().filter(|_| chars.next().is_none())
}

pub fn is_range_method(name: &str) -> bool {
    let full = format!("range.{name}");
    ZERO_ARG.contains(&full.as_str()) || WITH_ARGS.contains(&full.as_str())
}

const WITH_ARGS: &[&str] = &[
    "any.cmp",
    "str.get",
    "str.push_str",
    "str.push",
    "str.insert",
    "str.remove",
    "str.contains",
    "str.starts_with",
    "str.ends_with",
    "str.split",
    "str.replace",
    "str.repeat",
    "str.find",
    "str.find_from",
    "str.parse_base",
    "list.push",
    "list.get",
    "list.contains",
    "list.insert",
    "list.remove",
    "list.map",
    "list.filter",
    "list.filter_map",
    "list.flat_map",
    "list.fold",
    "list.reduce",
    "list.any",
    "list.all",
    "list.find",
    "list.join",
    "list.zip",
    "list.sort_by",
    "list.sort_with",
    "list.par_sort_by",
    "list.par_sort_with",
    "list.extend",
    "list.swap",
    "list.split_off",
    "list.take",
    "list.skip",
    "list.take_while",
    "list.skip_while",
    "list.chunks",
    "list.windows",
    "list.chunk_by",
    "list.step_by",
    "list.inspect",
    "list.scan",
    "list.chain",
    "map.get",
    "map.get_mut",
    "map.insert",
    "map.remove",
    "map.contains_key",
    "map.entry_from",
    "map.change",
    "int.pow",
    "int.min",
    "int.max",
    "int.clamp",
    "int.checked_add",
    "int.checked_sub",
    "int.checked_mul",
    "int.saturating_add",
    "int.saturating_sub",
    "int.saturating_mul",
    "int.div_ceil",
    "int.rotate_left",
    "int.rotate_right",
    "float.atan2",
    "float.pow",
    "float.ieee_eq",
    "float.min",
    "float.max",
    "float.clamp",
    "float.mul_add",
    "float.total_cmp",
    "opt.expect",
    "opt.unwrap_or",
    "opt.unwrap_or_else",
    "opt.map",
    "res.expect",
    "res.unwrap_or",
    "res.unwrap_or_else",
    "res.map",
    "res.map_err",
    "range.contains",
    "range.map",
    "range.filter",
    "range.fold",
    "atomic.load",
    "atomic.store",
    "atomic.swap",
    "atomic.fetch_add",
    "atomic.fetch_sub",
    "ptr.write",
    "ptr.add",
    "ptr.copy_from",
];

/// 32 bits nobody can predict, for seeding `Random`. Where Rust has no random
/// numbers, such as in a browser, they come from the clock.
pub fn entropy(clock: i64) -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_i64(clock);
    hasher.finish() as u32
}

/// `Type.name` for a built-in type, unless it is a method.
pub fn associated<'a>(it: &mut Interp<'a>, ty: &str, name: &str, span: &Span) -> R<'a, Option<Value<'a>>> {
    if INTS.contains(&ty) && matches!(name, "MIN" | "MAX") {
        let (lo, hi) = int_range(ty);
        return Ok(Some(Value::whole(if name == "MIN" { lo } else { hi })));
    }

    let is_f32 = ty == "f32";
    let limit = match name {
        "PI" => Some(std::f64::consts::PI),
        "INFINITY" => Some(f64::INFINITY),
        "MAX" => Some(if is_f32 { f32::MAX.into() } else { f64::MAX }),
        "MIN" => Some(if is_f32 { f32::MIN.into() } else { f64::MIN }),
        _ => None,
    };

    if let Some(limit) = limit.filter(|_| is_f32 || ty == "f64") {
        return Ok(Some(Value::float(limit, is_f32)));
    }

    let full = match (ty, name) {
        (_, "all" | "load" | "from") if lanes(ty).is_some() => format!("{ty}.{name}"),
        ("Vector", "new" | "default") => return Ok(Some(Value::list(vec![]))),
        ("Option", "default") => return Ok(Some(Value::none())),
        ("bool", "default") => return Ok(Some(Value::Bool(false))),
        ("char", "default") => return Ok(Some(Value::Char('\0'))),
        ("f32" | "f64", "default") => return Ok(Some(Value::float(0.0, ty == "f32"))),
        (_, "default") if INTS.contains(&ty) => return Ok(Some(Value::whole(0))),
        ("Map", "new" | "default") => return Ok(Some(Value::Map(Rc::new(RefCell::new(MapData::default()))))),
        ("String", "new" | "default") => return Ok(Some(Value::str(""))),
        ("Ptr", "null" | "null_mut") => return Ok(Some(Value::Ptr(None, 0))),
        ("Ptr", "from_mut" | "from_ref") => format!("Ptr.{name}"),
        (
            "Intrinsics",
            "alloc" | "free" | "resize" | "cast" | "fit" | "hash" | "debug_check" | "eight_bytes" | "part_of"
            | "trailing_zeros" | "nearest" | "room_for" | "refuse" | "limit_of" | "below_limit" | "rise" | "sink",
        ) => {
            format!("Intrinsics.{name}")
        }
        ("Intrinsics", "replace") => "replace".to_string(),
        ("Intrinsics", "now") => return Ok(Some(Value::Int((it.world.clock)()))),
        ("Intrinsics", "unix_millis") => return Ok(Some(Value::Int((it.world.unix_millis)()))),
        ("Intrinsics", "rare") => return Ok(Some(Value::Unit)),
        ("Intrinsics", "entropy") => return Ok(Some(Value::Int(entropy((it.world.clock)()) as i64))),
        ("Io", "read_line" | "read_all") => return call(it, &format!("Io.{name}"), None, vec![], span).map(Some),
        ("Io", "write_bytes") => "Io.write_bytes".to_string(),
        ("Vector", "from" | "filled" | "with_capacity") => format!("Vector.{name}"),
        ("String", "from" | "from_utf8" | "with_capacity") => format!("String.{name}"),
        ("Atomic", "new") => "Atomic.new".to_string(),
        ("Intrinsics", _) if tools::NO_ARGUMENTS.contains(&name) => return tools::call(it, name, &[], span).map(Some),
        ("Intrinsics", _) if tools::NAMES.contains(&name) => format!("Intrinsics.{name}"),
        (t, "from" | "try_from") if INTS.contains(&t) || matches!(t, "f32" | "f64" | "char") => {
            format!("{t}.{name}")
        }
        (t, "truncate_from" | "from_le_bytes" | "from_be_bytes") if INTS.contains(&t) => format!("{t}.{name}"),
        _ => return Ok(None),
    };

    Ok(Some(Value::Func(Rc::new(Func::Builtin { name: full, recv: None }))))
}

fn arg<'a>(args: &[(Option<String>, Value<'a>)], i: usize, name: &str, span: &Span) -> R<'a, Value<'a>> {
    match args.get(i) {
        Some((_, v)) => Ok(v.read()),
        None => err(span, format!("`{name}` needs more arguments")),
    }
}

fn bytes_of<'a>(v: &Value<'a>, span: &Span) -> R<'a, Vec<u8>> {
    items_of(v, span)?.iter().map(|b| as_int(b, span).map(|b| b as u8)).collect()
}

fn as_str<'a>(v: &Value<'a>, span: &Span) -> R<'a, String> {
    match v {
        Value::Str(s) => Ok(s.borrow().to_string()),
        // `text.contains c`: the checker lets nothing else through.
        Value::Char(c) => Ok(c.to_string()),
        other => err(span, format!("expected a String, found {}", other.type_name())),
    }
}

fn as_int<'a>(v: &Value<'a>, span: &Span) -> R<'a, i64> {
    match v {
        Value::Int(n) => Ok(*n),
        Value::Large(n) => err(span, format!("{n} is too large here")),
        other => err(span, format!("expected an integer, found {}", other.type_name())),
    }
}

/// The number of an item, or a count of items. One that is too large for an
/// `i64` is past the end of everything.
fn as_place<'a>(v: &Value<'a>, span: &Span) -> R<'a, i64> {
    if let Value::Large(_) = v {
        return Ok(i64::MAX);
    }

    as_int(v, span)
}

/// The number that a parameter of type `usize` gets.
fn as_count<'a>(v: &Value<'a>, span: &Span) -> R<'a, usize> {
    Ok(usize::try_from(as_whole(v, span)?).unwrap_or(0))
}

/// Memory for so many items, if the system has as much.
fn room_for<'a, T>(count: usize, span: &Span) -> R<'a, Vec<T>> {
    let mut items = Vec::new();

    match items.try_reserve_exact(count) {
        Ok(()) => Ok(items),
        Err(_) => err(span, "this is too much memory".to_string()),
    }
}

fn as_whole<'a>(v: &Value<'a>, span: &Span) -> R<'a, Whole> {
    v.as_whole().ok_or(()).or_else(|_| err(span, format!("expected an integer, found {}", v.type_name())))
}

fn items_of<'a>(v: &Value<'a>, span: &Span) -> R<'a, Vec<Value<'a>>> {
    match v {
        Value::List(l) => Ok(l.borrow().iter().map(Value::copied).collect()),
        Value::Range(r) => Ok((r.0..r.1).map(Value::number).collect()),
        Value::Str(s) => Ok(s.borrow().chars().map(Value::Char).collect()),
        other => err(span, format!("expected a Vector, found {}", other.type_name())),
    }
}

/// Call the built-in `name`. A method gets its receiver in `recv`; called
/// as a function value (`String.trim`), the receiver is the first argument.
pub fn call<'a>(
    it: &mut Interp<'a>,
    name: &str,
    recv: Option<Value<'a>>,
    args: Vec<(Option<String>, Value<'a>)>,
    span: &Span,
) -> R<'a, Value<'a>> {
    let r = recv.clone().unwrap_or(Value::Unit);

    if let (Value::Lanes(l), Some(name)) = (&r, name.strip_prefix("lanes.")) {
        return lanes::method(it, l, name, args, span);
    }

    if let Some((ty, name)) = name.split_once('.').filter(|(ty, _)| lanes(ty).is_some()) {
        return lanes::function(it, ty, name, args, span);
    }

    let a = |i: usize| arg(&args, i, name, span);

    match name {
        // ---- prelude
        "print" => {
            let v = it.displayed(a(0)?, span)?;
            let s = format!("{}\n", display(&v));
            it.write_out(&s);
            Ok(Value::Unit)
        }
        "eprint" => {
            let v = it.displayed(a(0)?, span)?;
            let s = format!("{}\n", display(&v));
            it.write_err(&s);
            Ok(Value::Unit)
        }
        "drop" => Ok(Value::Unit),
        "assert" => match a(0)? {
            Value::Bool(true) => Ok(Value::Unit),
            _ => err(span, "this isn't true"),
        },

        // ---- any
        "any.clone" | "str.clone" | "list.clone" | "map.clone" => it.cloned(&r, span),
        "any.cmp" => Ok(Value::Int(compare(it, &r, &a(0)?, span)? as i64)),
        "str.share" if matches!(&r, Value::Str(s) if matches!(&**s, Text::Part(..))) => Ok(r.deep_clone()),
        "any.share" | "str.share" | "list.share" | "map.share" => Ok(r),

        // ---- strings
        "str.len" | "str.is_empty" => {
            let Value::Str(s) = &r else { return err(span, "expected a String") };
            let len = s.borrow().len();
            Ok(if name == "str.len" { Value::Int(len as i64) } else { Value::Bool(len == 0) })
        }
        "str.lower" => Ok(Value::str(as_str(&r, span)?.to_lowercase())),
        "str.upper" => Ok(Value::str(as_str(&r, span)?.to_uppercase())),
        "str.trim" => Ok(Value::str(as_str(&r, span)?.trim())),
        "str.trim_start" => Ok(Value::str(as_str(&r, span)?.trim_start())),
        "str.trim_end" => Ok(Value::str(as_str(&r, span)?.trim_end())),
        "str.lines" => Ok(Value::list(as_str(&r, span)?.lines().map(Value::str).collect())),
        "str.words" => Ok(Value::list(as_str(&r, span)?.split_whitespace().map(Value::str).collect())),
        "str.chars" => Ok(Value::list(as_str(&r, span)?.chars().map(Value::Char).collect())),
        "str.bytes" => {
            let Value::Str(s) = &r else { return err(span, "expected a String") };
            Ok(s.bytes())
        }
        "str.parse" => {
            let s = as_str(&r, span)?;
            let t = s.trim();
            let of = it.int_ops.get(span).map(|t| t.name);
            let is_single = it.singles.contains(span);

            if is_single || it.doubles.contains(span) {
                let n = match is_single {
                    true => t.parse().map(Value::Single),
                    false => t.parse().map(Value::Float),
                };

                return Ok(n.map_or_else(|_| Value::err(Value::str(format!("`{s}` is not a number"))), Value::ok));
            }

            let whole = by_int_type!(of.unwrap_or("i64"), T => t.parse::<T>().ok().map(Whole::from));
            Ok(if let Some(n) = whole {
                Value::ok(Value::whole(n))
            } else if let Some(of) = of {
                let why = crate::unfit(&s, 10, of);
                Value::err(Value::str(why.unwrap_or_else(|| format!("`{s}` is not a number"))))
            } else if let Ok(f) = t.parse::<f64>() {
                Value::ok(Value::Float(f))
            } else {
                Value::err(Value::str(format!("`{s}` is not a number")))
            })
        }
        "str.push_str" => {
            let s = as_str(&a(0)?, span)?;

            if let Value::Str(rs) = &r {
                rs.borrow_mut().push_str(&s);
            }

            Ok(Value::Unit)
        }
        "str.push" => {
            let Value::Char(c) = a(0)? else { return err(span, "`push` on a String takes a char") };

            if let Value::Str(rs) = &r {
                rs.borrow_mut().push(c);
            }

            Ok(Value::Unit)
        }
        "str.insert" | "str.remove" => {
            let Value::Str(rs) = &r else { return err(span, "expected a String") };
            let at = size(as_int(&a(0)?, span)?);
            let mut s = rs.borrow_mut();
            if name == "str.insert" {
                let Value::Char(c) = a(1)? else { return err(span, "`insert` on a String takes a char") };
                if at > s.len() {
                    return err(span, format!("insert index {at} is out of bounds for length {}", s.len()));
                }
                if !s.is_char_boundary(at) {
                    return err(span, format!("index {at} is inside a character"));
                }
                s.insert(at, c);
                Ok(Value::Unit)
            } else {
                if at >= s.len() {
                    return err(span, format!("index {at} is out of bounds for length {}", s.len()));
                }
                if !s.is_char_boundary(at) {
                    return err(span, format!("index {at} is inside a character"));
                }
                Ok(Value::Char(s.remove(at)))
            }
        }
        "str.pop" => {
            let Value::Str(rs) = &r else { return err(span, "expected a String") };
            Ok(Value::option(rs.borrow_mut().pop().map(Value::Char)))
        }
        "str.clear" => {
            if let Value::Str(rs) = &r {
                rs.borrow_mut().clear();
            }

            Ok(Value::Unit)
        }
        "str.contains" => Ok(Value::Bool(as_str(&r, span)?.contains(as_str(&a(0)?, span)?.as_str()))),
        "str.starts_with" => Ok(Value::Bool(as_str(&r, span)?.starts_with(as_str(&a(0)?, span)?.as_str()))),
        "str.ends_with" => Ok(Value::Bool(as_str(&r, span)?.ends_with(as_str(&a(0)?, span)?.as_str()))),
        "str.split" => {
            let s = as_str(&r, span)?;
            let sep = as_str(&a(0)?, span)?;
            Ok(Value::list(s.split(sep.as_str()).map(Value::str).collect()))
        }
        "str.replace" => {
            Ok(Value::str(as_str(&r, span)?.replace(as_str(&a(0)?, span)?.as_str(), as_str(&a(1)?, span)?.as_str())))
        }
        "str.repeat" => {
            let (text, count) = (as_str(&r, span)?, as_count(&a(0)?, span)?);
            let Some(size) = text.len().checked_mul(count) else {
                return err(span, overflow("*", "usize"));
            };
            room_for::<u8>(size, span)?;
            Ok(Value::str(text.repeat(if text.is_empty() { 0 } else { count })))
        }
        "str.find" => {
            Ok(Value::option(as_str(&r, span)?.find(as_str(&a(0)?, span)?.as_str()).map(|i| Value::Int(i as i64))))
        }
        "str.find_from" => {
            let (text, word) = (as_str(&r, span)?, as_str(&a(1)?, span)?);
            let start = a(0)?.as_whole().and_then(|n| usize::try_from(n).ok()).unwrap_or(usize::MAX);
            // The place can be inside a character, so this looks at bytes.
            let places = start..(text.len() + 1).saturating_sub(word.len());
            let place = places.into_iter().find(|&at| text.as_bytes()[at..].starts_with(word.as_bytes()));
            Ok(Value::option(place.map(|at| Value::Int(at as i64))))
        }
        "str.parse_base" => {
            let (text, base) = (as_str(&r, span)?, as_int(&a(0)?, span)?);
            let base = u32::try_from(base).ok().filter(|base| (2..=36).contains(base));
            let Some(base) = base else { return err(span, "a base is a number from 2 to 36") };
            let of = it.int_ops.get(span).map_or("i64", |t| t.name);
            let whole = by_int_type!(of, T => T::from_str_radix(text.trim(), base).ok().map(Whole::from));
            let wrong = || {
                let why = crate::unfit(&text, base, of);
                Value::err(Value::str(why.unwrap_or_else(|| format!("`{text}` is not a number with base {base}"))))
            };
            Ok(whole.map_or_else(wrong, |n| Value::ok(Value::whole(n))))
        }
        "str.get" => {
            let (Value::Str(s), Value::Range(range)) = (&r, a(0)?) else {
                return err(span, "`get` on a String takes a range");
            };
            let (start, end) = (usize::try_from(range.0), usize::try_from(range.1));
            // The text can be long, so only the part is copied.
            let part = start.ok().zip(end.ok()).and_then(|(start, end)| s.borrow().get(start..end).map(Value::str));
            Ok(Value::option(part))
        }
        "String.from" => {
            let v = it.displayed(a(0)?, span)?;
            Ok(Value::str(display(&v)))
        }

        // ---- vectors
        "Vector.from" => Ok(Value::list(items_of(&a(0)?, span)?)),
        "Vector.filled" => {
            let n = as_count(&a(0)?, span)?;
            let x = a(1)?;
            let mut all = room_for(n, span)?;

            for _ in 0..n {
                all.push(it.cloned(&x, span)?);
            }

            Ok(Value::list(all))
        }
        "String.from_utf8" => {
            let bytes = bytes_of(&a(0)?, span)?;
            Ok(Value::option(String::from_utf8(bytes).ok().map(Value::str)))
        }
        "Atomic.new" => Ok(Value::Atomic(Rc::new(RefCell::new(a(0)?)))),
        "atomic.load" | "atomic.store" | "atomic.swap" | "atomic.fetch_add" | "atomic.fetch_sub" => {
            let Value::Atomic(cell) = &r else { return err(span, "expected an Atomic") };
            let old = cell.borrow().clone();

            let new = match name {
                "atomic.load" => return Ok(old),
                "atomic.fetch_add" => binop(it, BinOp::Add, old.clone(), a(0)?, span)?,
                "atomic.fetch_sub" => binop(it, BinOp::Sub, old.clone(), a(0)?, span)?,
                _ => a(0)?,
            };

            *cell.borrow_mut() = new;
            Ok(if name == "atomic.store" { Value::Unit } else { old })
        }
        "Intrinsics.alloc" => {
            Ok(Value::Ptr(Some(Rc::new(RefCell::new(vec![None; size(as_int(&a(0)?, span)?.max(0))]))), 0))
        }
        // `Vec` and `MapData` see to their room themselves.
        "Intrinsics.fit" | "Intrinsics.room_for" => Ok(Value::Unit),
        "Intrinsics.rise" => {
            let Value::List(items) = a(0)? else { unreachable!() };
            rise(it, &mut items.borrow_mut(), size(as_int(&a(1)?, span)?), span)?;
            Ok(Value::Unit)
        }
        "Intrinsics.sink" => {
            let Value::List(items) = a(0)? else { unreachable!() };
            sink(it, &mut items.borrow_mut(), span)?;
            Ok(Value::Unit)
        }
        "Intrinsics.eight_bytes" => {
            let (Value::List(bytes), at) = (a(0)?, size(as_int(&a(1)?, span)?)) else { unreachable!() };
            let mut eight = 0u64;

            for byte in bytes.borrow()[at..at + 8].iter().rev() {
                eight = eight << 8 | as_int(byte, span)? as u64;
            }

            Ok(Value::whole(Whole::from(eight)))
        }
        // The library then reads the text of the number.
        "Intrinsics.nearest" => Ok(Value::none()),
        "Intrinsics.debug_check" => match a(0)? {
            Value::Bool(true) => Ok(Value::Unit),
            _ => err(span, "an unsafe operation was used outside its rules"),
        },
        "Intrinsics.limit_of" => Ok(Value::whole(as_whole(&a(0)?, span)?.max(0.into()))),
        "Intrinsics.below_limit" => a(0),
        "Intrinsics.refuse" => refuse(span, as_str(&a(0)?, span)?),
        "Intrinsics.free" => {
            let (slots, _) = pointer(&a(0)?, span)?;
            slots.borrow_mut().clear();
            Ok(Value::Unit)
        }
        "Intrinsics.resize" => {
            let (slots, _) = pointer(&a(0)?, span)?;
            let mut moved = std::mem::take(&mut *slots.borrow_mut());
            moved.resize(size(as_int(&a(2)?, span)?.max(0)), None);
            Ok(Value::Ptr(Some(Rc::new(RefCell::new(moved))), 0))
        }
        "Ptr.from_mut" | "Ptr.from_ref" | "Intrinsics.cast" | "Intrinsics.hash" | "Intrinsics.trailing_zeros" => {
            err(span, format!("`nozomi run` doesn't have `{name}` yet; `nozomi build` does"))
        }
        "ptr.is_null" => Ok(Value::Bool(matches!(r, Value::Ptr(None, _)))),
        "ptr.as_const" => Ok(r),
        "ptr.add" => {
            let (slots, at) = pointer(&r, span)?;
            Ok(Value::Ptr(Some(slots), at.saturating_add(size(as_int(&a(0)?, span)?))))
        }
        "ptr.read" => read_slot(&r, span),
        "ptr.drop_in_place" => {
            read_slot(&r, span)?;
            let (slots, at) = pointer(&r, span)?;
            slots.borrow_mut()[at] = None;
            Ok(Value::Unit)
        }
        "ptr.write" => {
            write_slot(&r, a(0)?, span)?;
            Ok(Value::Unit)
        }
        "ptr.copy_from" => {
            let ((to, at), (from, start)) = (pointer(&r, span)?, pointer(&a(0)?, span)?);
            let count = size(as_int(&a(1)?, span)?);
            let moved: Vec<_> =
                from.borrow().iter().skip(start).take(count).map(|v| v.as_ref().map(Value::copied)).collect();
            if moved.len() < count || at + count > to.borrow().len() {
                return err(span, "this copies memory outside what was allocated");
            }

            to.borrow_mut()[at..at + count].clone_from_slice(&moved);
            Ok(Value::Unit)
        }
        // Nothing needs the room here, but a built program stops if there isn't as much.
        "String.with_capacity" => room_for::<u8>(as_count(&a(0)?, span)?, span).map(|_| Value::str("")),
        "Vector.with_capacity" => room_for::<Value>(as_count(&a(0)?, span)?, span).map(|_| Value::list(vec![])),
        "list.collect" | "list.iter" => Ok(r),
        "range.start" | "range.end" => {
            let Value::Range(range) = r else { return err(span, "expected a range") };
            Ok(Value::number(if name == "range.start" { range.0 } else { range.1 }))
        }
        "range.collect" | "range.iter" => Ok(Value::Steps(Steps::of(&r, span)?)),
        "list.len" => match &r {
            Value::List(l) => Ok(Value::Int(l.borrow().len() as i64)),
            _ => Ok(Value::Int(Steps::of(&r, span)?.collect(it)?.len() as i64)),
        },
        "range.is_empty" | "range.last" | "range.contains" => {
            let Value::Range(range) = r else { return err(span, "expected a range") };
            let (start, end) = *range;
            Ok(match name {
                "range.is_empty" => Value::Bool(start >= end),
                "range.last" => Value::option((start < end).then(|| Value::number(end - 1))),
                _ => {
                    let x = a(0)?.as_whole();
                    Value::Bool(x.is_some_and(|x| x >= start.into() && x < end.into()))
                }
            })
        }
        "range.len" | "range.count" => {
            let Value::Range(range) = r else { return err(span, "expected a range") };
            let (start, end) = *range;
            let count = if start < end { end.checked_sub(start) } else { Some(0) };

            match count.and_then(|n| u64::try_from(n).ok()) {
                Some(n) => Ok(Value::whole(n)),
                None => err(span, "this range has too many numbers to count"),
            }
        }
        "list.count" => Ok(Value::whole(Steps::of(&r, span)?.count(it)?)),
        "list.is_empty" => Ok(Value::Bool(match &r {
            Value::List(l) => l.borrow().is_empty(),
            _ => Steps::of(&r, span)?.next(it)?.is_none(),
        })),
        "list.push" => {
            let Value::List(l) = &r else { unreachable!() };
            l.borrow_mut().push(a(0)?.copied());
            Ok(Value::Unit)
        }
        "list.pop" => {
            let Value::List(l) = &r else { unreachable!() };
            let v = l.borrow_mut().pop();
            Ok(Value::option(v))
        }
        "list.last_mut" => {
            let Value::List(l) = &r else { unreachable!() };
            let last = l.borrow().len().checked_sub(1);
            Ok(Value::option(last.map(|i| Value::Lent(Rc::new(Slot::Place(Container::List(l.clone()), i))))))
        }
        "list.first" => Ok(Value::option(match &r {
            Value::List(l) => l.borrow().first().cloned(),
            _ => Steps::of(&r, span)?.next(it)?,
        })),
        "list.last" => Ok(Value::option(match &r {
            Value::List(l) => l.borrow().last().cloned(),
            _ => Steps::of(&r, span)?.collect(it)?.pop(),
        })),
        "list.get" => {
            let i = as_place(&a(0)?, span)?;

            if let Value::List(l) = &r {
                return Ok(Value::option(l.borrow().get(size(i)).cloned()));
            }

            let items = Steps::of(&r, span)?;

            for _ in 0..i {
                if items.next(it)?.is_none() {
                    return Ok(Value::none());
                }
            }

            Ok(Value::option(items.next(it)?))
        }
        "list.contains" => {
            let x = a(0)?;
            let items = Steps::of(&r, span)?;

            while let Some(item) = items.next(it)? {
                if values_eq(it, &item, &x, span)? {
                    return Ok(Value::Bool(true));
                }
            }

            Ok(Value::Bool(false))
        }
        "list.insert" => {
            let Value::List(l) = &r else { unreachable!() };
            let (at, len) = (a(0)?, l.borrow().len());
            let i = as_place(&at, span)?;

            if i < 0 || size(i) > len {
                let i = display(&at);
                return err(span, format!("insert index {i} is out of bounds for length {len}"));
            }

            l.borrow_mut().insert(size(i), a(1)?);
            Ok(Value::Unit)
        }
        "list.remove" => {
            let Value::List(l) = &r else { unreachable!() };
            let len = l.borrow().len();
            let i = index_of(&a(0)?, len, span)?;
            Ok(l.borrow_mut().remove(i))
        }
        "list.swap" => {
            let Value::List(l) = &r else { unreachable!() };
            let len = l.borrow().len();
            let (i, j) = (index_of(&a(0)?, len, span)?, index_of(&a(1)?, len, span)?);
            l.borrow_mut().swap(i, j);
            Ok(Value::Unit)
        }
        "list.split_off" => {
            let Value::List(l) = &r else { unreachable!() };
            let (at, len) = (a(0)?, l.borrow().len());
            let i = as_place(&at, span)?;

            if size(i) > len {
                let i = display(&at);
                return err(span, format!("index {i} is out of bounds for length {len}"));
            }

            let end = l.borrow_mut().split_off(size(i));
            Ok(Value::list(end))
        }
        "list.reverse" => {
            let Value::List(l) = &r else { unreachable!() };
            l.borrow_mut().reverse();
            Ok(Value::Unit)
        }
        // A program that sorts on all cores is built before it runs. This is for the others that run it.
        "list.sort" | "list.par_sort" => {
            let Value::List(l) = &r else { unreachable!() };
            let items = l.borrow().clone();
            *l.borrow_mut() = sorted(items, &mut |x, y| compare(it, x, y, span))?;
            Ok(Value::Unit)
        }
        "list.sort_by" | "list.par_sort_by" => {
            let Value::List(l) = &r else { unreachable!() };
            let f = a(0)?;
            let items = l.borrow().clone();
            let mut keyed = Vec::with_capacity(items.len());

            for item in items {
                let k = it.apply(&f, vec![(None, item.clone())], span)?;
                keyed.push((k, item));
            }

            let keyed = sorted(keyed, &mut |x, y| compare(it, &x.0, &y.0, span))?;
            *l.borrow_mut() = keyed.into_iter().map(|p| p.1).collect();
            Ok(Value::Unit)
        }
        "list.sort_with" | "list.par_sort_with" => {
            let Value::List(l) = &r else { unreachable!() };
            let f = a(0)?;
            let items = l.borrow().clone();
            let items = sorted(items, &mut |x, y| {
                let order = it.apply(&f, vec![(None, x.clone()), (None, y.clone())], span)?;
                compare(it, &order, &Value::Int(0), span)
            })?;
            *l.borrow_mut() = items;
            Ok(Value::Unit)
        }
        "list.map" | "range.map" | "list.filter" | "range.filter" | "list.enumerate" | "range.enumerate"
        | "list.zip" | "list.take" | "list.skip" | "list.filter_map" | "list.flat_map" | "list.take_while"
        | "list.skip_while" | "list.chunks" | "list.windows" | "list.chunk_by" | "list.step_by" | "list.inspect"
        | "list.flatten" | "list.chain" => {
            let step = name.split_once('.').expect("the type stands before the dot").1;
            Steps::add(Steps::of(&r, span)?, step, || a(0), span)
        }
        "list.scan" => {
            let state = a(0)?;
            let f = a(1)?;
            Ok(Steps::scan(Steps::of(&r, span)?, state, f, span))
        }
        "list.reduce" => {
            let f = a(0)?;
            let items = Steps::of(&r, span)?;
            let Some(mut acc) = items.next(it)? else { return Ok(Value::none()) };

            while let Some(x) = items.next(it)? {
                acc = it.apply(&f, vec![(None, acc), (None, x)], span)?;
            }

            Ok(Value::some(acc))
        }
        "list.unzip" => {
            let mut first = Vec::new();
            let mut second = Vec::new();
            let items = Steps::of(&r, span)?;

            while let Some(pair) = items.next(it)? {
                let (a, b) = pair.pair().expect("the checker knows that it is a pair");
                first.push(a);
                second.push(b);
            }

            Ok(Value::tuple(vec![Value::list(first), Value::list(second)]))
        }
        "list.reversed" | "range.reversed" => Steps::of(&r, span)?.reversed(it),
        "list.sum" | "range.sum" | "list.product" | "range.product" => {
            let items = Steps::of(&r, span)?;
            let is_product = name.ends_with(".product");
            let op = if is_product { BinOp::Mul } else { BinOp::Add };

            let mut acc = match it.int_ops.contains_key(span) {
                true => Value::Int(i64::from(is_product)),
                false => Value::float(if is_product { 1.0 } else { 0.0 }, it.singles.contains(span)),
            };

            while let Some(x) = items.next(it)? {
                acc = binop(it, op, acc, x, span)?;
            }

            Ok(acc)
        }
        "list.max" | "list.min" => {
            let items = Steps::of(&r, span)?;
            let mut best: Option<Value> = None;

            while let Some(x) = items.next(it)? {
                best = Some(match best {
                    None => x,
                    Some(b) => {
                        let o = compare(it, &x, &b, span)?;

                        if (name == "list.max" && o == Ordering::Greater) || (name == "list.min" && o == Ordering::Less)
                        {
                            x
                        } else {
                            b
                        }
                    }
                });
            }

            Ok(Value::option(best))
        }
        "list.fold" | "range.fold" => {
            let mut acc = a(0)?;
            let f = a(1)?;
            let items = Steps::of(&r, span)?;

            while let Some(x) = items.next(it)? {
                acc = it.apply(&f, vec![(None, acc), (None, x)], span)?;
            }

            Ok(acc)
        }
        "list.any" | "list.all" => {
            let f = a(0)?;
            let want_any = name == "list.any";
            let items = Steps::of(&r, span)?;

            while let Some(x) = items.next(it)? {
                let Value::Bool(b) = it.apply(&f, vec![(None, x)], span)? else {
                    return err(span, "the function must return a bool");
                };

                if b == want_any {
                    return Ok(Value::Bool(want_any));
                }
            }

            Ok(Value::Bool(!want_any))
        }
        "list.find" => {
            let f = a(0)?;
            let items = Steps::of(&r, span)?;

            while let Some(x) = items.next(it)? {
                if let Value::Bool(true) = it.apply(&f, vec![(None, x.clone())], span)? {
                    return Ok(Value::some(x));
                }
            }

            Ok(Value::none())
        }
        "list.join" => {
            let sep = as_str(&a(0)?, span)?;
            let mut texts = Vec::new();
            let items = Steps::of(&r, span)?;

            while let Some(item) = items.next(it)? {
                texts.push(display(&it.displayed(item, span)?));
            }

            Ok(Value::str(texts.join(&sep)))
        }
        "list.extend" => {
            let Value::List(l) = &r else { unreachable!() };
            let more = Steps::of(&a(0)?, span)?.collect(it)?;
            l.borrow_mut().extend(more);
            Ok(Value::Unit)
        }

        // ---- maps
        "map.len" | "map.is_empty" | "map.keys" | "map.values" | "map.get" | "map.get_mut" | "map.insert"
        | "map.remove" | "map.contains_key" | "map.entry_from" | "map.change" => {
            let Value::Map(m) = &r else { unreachable!() };
            let key = |v: &Value<'a>| {
                v.key().ok_or(()).or_else(|_| err(span, format!("a {} can't be a map key", v.type_name())))
            };

            match name {
                "map.len" => Ok(Value::Int(m.borrow().entries.len() as i64)),
                "map.is_empty" => Ok(Value::Bool(m.borrow().entries.is_empty())),
                "map.keys" => Ok(Value::list(m.borrow().entries.iter().map(|e| e.0.copied()).collect())),
                "map.values" => Ok(Value::list(m.borrow().entries.iter().map(|e| e.1.copied()).collect())),
                "map.get" => {
                    let k = key(&a(0)?)?;
                    Ok(Value::option(m.borrow().get(&k).cloned()))
                }
                "map.get_mut" => {
                    let k = key(&a(0)?)?;
                    let at = m.borrow().index.get(&k).copied();
                    Ok(Value::option(at.map(|i| Value::Lent(Rc::new(Slot::Place(Container::Map(m.clone()), i))))))
                }
                "map.entry_from" => {
                    let place = as_int(&a(0)?, span)?;
                    let entry = m.borrow().entries.get(size(place)).cloned();
                    Ok(Value::option(entry.map(|(k, v)| Value::tuple(vec![Value::Int(place), k, v]))))
                }
                "map.change" => {
                    let (kv, f) = (a(0)?, a(1)?);
                    let k = key(&kv)?;
                    let at = m.borrow().index.get(&k).copied();
                    // The value goes to the function itself, and not a second one.
                    let old = at.map(|i| std::mem::replace(&mut m.borrow_mut().entries[i].1, Value::Unit));
                    let new = it.apply(&f, vec![(None, Value::option(old))], span)?.copied();

                    match at {
                        Some(i) => m.borrow_mut().entries[i].1 = new,
                        None => _ = m.borrow_mut().insert(k, kv, new),
                    }

                    Ok(Value::Unit)
                }
                "map.contains_key" => {
                    let k = key(&a(0)?)?;
                    Ok(Value::Bool(m.borrow().get(&k).is_some()))
                }
                "map.insert" => {
                    let kv = a(0)?;
                    let k = key(&kv)?;
                    let old = m.borrow_mut().insert(k, kv, a(1)?.copied());
                    Ok(Value::option(old))
                }
                _ => {
                    let k = key(&a(0)?)?;
                    let old = m.borrow_mut().remove(&k);
                    Ok(Value::option(old))
                }
            }
        }

        // ---- numbers and chars
        "int.abs" | "int.pow" => {
            let n = as_whole(&r, span)?;
            let ty = it.int_ops.get(span).map_or_else(|| some_int_type(&[n]), |t| t.name);

            let of = if name == "int.abs" {
                if n.is_negative() {
                    int_neg(n, ty)
                } else {
                    Some(n)
                }
            } else {
                let times = u32::try_from(as_int(&a(0)?, span)?).ok();
                by_int_type!(ty, T => T::try_from(n).ok().zip(times).and_then(|(n, e)| n.checked_pow(e)).map(Whole::from))
            };

            let what = || match name {
                "int.abs" => overflow("-", ty),
                _ => overflow("pow", ty),
            };
            of.map(Value::whole).ok_or(()).or_else(|_| err(span, what()))
        }
        "int.count_ones"
        | "int.leading_zeros"
        | "int.trailing_zeros"
        | "int.rotate_left"
        | "int.rotate_right"
        | "int.to_le_bytes"
        | "int.to_be_bytes"
        | "int.div_ceil"
        | "int.is_power_of_two"
        | "int.next_power_of_two"
        | "int.isqrt" => {
            let n = as_whole(&r, span)?;
            let ty = it.int_ops.get(span).map_or_else(|| some_int_type(&[n]), |t| t.name);
            let times = || a(0).and_then(|n| as_int(&n, span)).map(|n| n as u32);
            let count = |n: u32| Ok(Value::Int(n.into()));
            let list = |bytes: &[u8]| Ok(Value::list(bytes.iter().map(|b| Value::Int((*b).into())).collect()));

            by_int_type!(ty, T => {
                let x = n.bits() as T;

                match name {
                    "int.count_ones" => count(x.count_ones()),
                    "int.leading_zeros" => count(x.leading_zeros()),
                    "int.trailing_zeros" => count(x.trailing_zeros()),
                    "int.div_ceil" => {
                        let y = as_whole(&a(0)?, span)?.bits() as T;
                        let one: T = 1;

                        if y == 0 {
                            err(span, "division by zero")
                        } else if x % y != 0 && (x % y > 0) == (y > 0) {
                            Ok(Value::whole(Whole::from(x / y + one)))
                        } else {
                            Ok(Value::whole(Whole::from(x / y)))
                        }
                    }
                    "int.isqrt" if n.is_negative() => err(span, "`isqrt` of a negative number"),
                    "int.isqrt" => Ok(Value::whole(Whole::from(x.isqrt()))),
                    "int.is_power_of_two" => Ok(Value::Bool(x > 0 && x.count_ones() == 1)),
                    "int.next_power_of_two" => {
                        let one: T = 1;
                        let made = if x <= one {
                            Some(one)
                        } else {
                            one.checked_shl(T::BITS - (x - one).leading_zeros())
                        };

                        match made {
                            Some(n) => Ok(Value::whole(Whole::from(n))),
                            None => err(span, overflow("next_power_of_two", ty)),
                        }
                    }
                    "int.rotate_left" => Ok(Value::whole(Whole::from(x.rotate_left(times()?)))),
                    "int.rotate_right" => Ok(Value::whole(Whole::from(x.rotate_right(times()?)))),
                    "int.to_le_bytes" => list(&x.to_le_bytes()),
                    _ => list(&x.to_be_bytes()),
                }
            })
        }
        n if n.ends_with(".from_le_bytes") || n.ends_with(".from_be_bytes") => {
            let ty = n.split('.').next().unwrap();
            let bytes = bytes_of(&a(0)?, span)?;
            let is_little = n.ends_with(".from_le_bytes");

            let (whole, size) = by_int_type!(ty, T => {
                let given = bytes.as_slice().try_into().ok();
                let whole = given.map(|b| Whole::from(if is_little { T::from_le_bytes(b) } else { T::from_be_bytes(b) }));
                (whole, size_of::<T>())
            });

            whole.map(Value::whole).ok_or(()).or_else(|_| {
                let s = if size == 1 { "" } else { "s" };
                err(span, format!("`{n}` needs {size} byte{s}, found {}", bytes.len()))
            })
        }
        "int.checked_add" | "int.checked_sub" | "int.checked_mul" | "int.saturating_add" | "int.saturating_sub"
        | "int.saturating_mul" => {
            let (l, r) = (as_whole(&r, span)?, as_whole(&a(0)?, span)?);
            let ty = it.int_ops.get(span).map_or_else(|| some_int_type(&[l, r]), |t| t.name);
            by_int_type!(ty, T => {
                let (x, y) = (l.bits() as T, r.bits() as T);
                let opt = |n: Option<T>| n.map_or_else(Value::none, |v| Value::some(Value::whole(Whole::from(v))));
                Ok(match name {
                    "int.checked_add" => opt(x.checked_add(y)),
                    "int.checked_sub" => opt(x.checked_sub(y)),
                    "int.checked_mul" => opt(x.checked_mul(y)),
                    "int.saturating_add" => Value::whole(Whole::from(x.saturating_add(y))),
                    "int.saturating_sub" => Value::whole(Whole::from(x.saturating_sub(y))),
                    _ => Value::whole(Whole::from(x.saturating_mul(y))),
                })
            })
        }
        "int.min" => Ok(Value::whole(as_whole(&r, span)?.min(as_whole(&a(0)?, span)?))),
        "int.max" => Ok(Value::whole(as_whole(&r, span)?.max(as_whole(&a(0)?, span)?))),
        "int.clamp" => {
            let (x, lo, hi) = (as_whole(&r, span)?, as_whole(&a(0)?, span)?, as_whole(&a(1)?, span)?);

            if lo > hi {
                err(span, format!("`clamp` needs its lower end at or below its upper end, found {lo} and {hi}"))
            } else {
                Ok(Value::whole(x.max(lo).min(hi)))
            }
        }
        "float.mul_add" => {
            let number = |v: &Value<'a>| {
                v.as_float().map_or_else(|| err(span, format!("expected a float, found {}", v.type_name())), Ok)
            };
            let (x, y, z) = (number(&r)?, number(&a(0)?)?, number(&a(1)?)?);

            Ok(match r {
                // One rounding: a `f64` in between would be a second one.
                Value::Single(_) => Value::float((x as f32).mul_add(y as f32, z as f32).into(), true),
                _ => Value::float(x.mul_add(y, z), false),
            })
        }
        "float.clamp" => {
            let (lo, hi) = (a(0)?, a(1)?);
            let (Some(x), Some(low), Some(high)) = (r.as_float(), lo.as_float(), hi.as_float()) else {
                return err(span, "`clamp` needs three floats");
            };

            // An end that is NaN isn't in order either.
            if !(low <= high) {
                let (lo, hi) = (debug(&lo), debug(&hi));
                return err(
                    span,
                    format!("`clamp` needs its lower end at or below its upper end, found {lo} and {hi}"),
                );
            }

            let kept = if x.is_nan() { x } else { float_max(float_min(x, high), low) };
            Ok(Value::float(kept, matches!(r, Value::Single(_))))
        }
        "float.sqrt" | "float.abs" | "float.floor" | "float.ceil" | "float.round" | "float.trunc" | "float.fract"
        | "float.ieee_eq" | "float.min" | "float.max" | "float.total_cmp" | "float.sin" | "float.cos" | "float.tan"
        | "float.asin" | "float.acos" | "float.atan" | "float.atan2" | "float.exp" | "float.ln" | "float.log2"
        | "float.log10" | "float.pow" | "float.is_nan" | "float.is_infinite" | "float.is_finite" => {
            let Some(x) = r.as_float() else { return err(span, format!("`{}` needs a float", &name[6..])) };
            let other = || {
                let v = a(0)?;
                v.as_float().map_or_else(|| err(span, format!("expected a float, found {}", v.type_name())), Ok)
            };
            let float = |x| Value::float(x, matches!(r, Value::Single(_)));
            Ok(match name {
                "float.sqrt" => float(x.sqrt()),
                "float.abs" => float(x.abs()),
                "float.floor" => float(x.floor()),
                "float.ceil" => float(x.ceil()),
                "float.round" => float(x.round()),
                "float.trunc" => float(x.trunc()),
                "float.fract" => float(x.fract()),
                "float.sin" => float(x.sin()),
                "float.cos" => float(x.cos()),
                "float.tan" => float(x.tan()),
                "float.asin" => float(x.asin()),
                "float.acos" => float(x.acos()),
                "float.atan" => float(x.atan()),
                "float.exp" => float(x.exp()),
                "float.ln" => float(x.ln()),
                "float.log2" => float(x.log2()),
                "float.log10" => float(x.log10()),
                "float.atan2" => float(x.atan2(other()?)),
                "float.pow" => {
                    let power = other()?;
                    float(if power == 2.0 { x * x } else { x.powf(power) })
                }
                "float.is_nan" => Value::Bool(x.is_nan()),
                "float.is_infinite" => Value::Bool(x.is_infinite()),
                "float.is_finite" => Value::Bool(x.is_finite()),
                "float.ieee_eq" => Value::Bool(x == other()?),
                "float.min" => float(float_min(x, other()?)),
                "float.max" => float(float_max(x, other()?)),
                _ => Value::Int(match x.total_cmp(&other()?) {
                    Ordering::Less => -1,
                    Ordering::Equal => 0,
                    Ordering::Greater => 1,
                }),
            })
        }
        "char.is_digit"
        | "char.is_alphabetic"
        | "char.is_alphanumeric"
        | "char.is_whitespace"
        | "char.is_uppercase"
        | "char.is_lowercase"
        | "char.is_punctuation"
        | "char.to_digit"
        | "char.lower"
        | "char.upper" => {
            let Value::Char(c) = r else { return err(span, "expected a char") };
            Ok(match name {
                "char.is_digit" => Value::Bool(c.is_ascii_digit()),
                "char.is_alphabetic" => Value::Bool(c.is_alphabetic()),
                "char.is_alphanumeric" => Value::Bool(c.is_alphanumeric()),
                "char.is_whitespace" => Value::Bool(c.is_whitespace()),
                "char.is_uppercase" => Value::Bool(c.is_uppercase()),
                "char.is_lowercase" => Value::Bool(c.is_lowercase()),
                "char.is_punctuation" => Value::Bool(c.is_ascii_punctuation()),
                "char.to_digit" => Value::option(c.to_digit(10).map(|d| Value::Int(d as i64))),
                "char.lower" => Value::Char(only(c.to_lowercase()).unwrap_or(c)),
                _ => Value::Char(only(c.to_uppercase()).unwrap_or(c)),
            })
        }
        n if n.ends_with(".truncate_from") => {
            let ty = n.split('.').next().unwrap();

            let whole = match a(0)? {
                Value::Int(i) => Whole::from(i),
                Value::Large(n) => *n,
                ref v if v.as_float().is_some() => {
                    let f = v.as_float().unwrap_or_default();
                    let whole = Whole::truncated(f).filter(|n| by_int_type!(ty, T => T::try_from(*n).is_ok()));
                    return match whole {
                        Some(n) => Ok(Value::whole(n)),
                        None => err(span, format!("{} doesn't fit in {ty}", display(v))),
                    };
                }
                other => return err(span, format!("`{n}` can't take a {}", other.type_name())),
            };

            Ok(Value::whole(by_int_type!(ty, T => Whole::from(whole.bits() as T))))
        }
        n if n.ends_with(".from") || n.ends_with(".try_from") => {
            let ty = n.split('.').next().unwrap();
            let v = a(0)?;
            let try_ = n.ends_with(".try_from");

            if matches!(ty, "f32" | "f64") {
                return match (v.as_float(), v.as_whole()) {
                    (Some(n), _) => Ok(Value::float(n, ty == "f32")),
                    (_, Some(n)) if ty == "f32" => Ok(Value::Single(n.to_f32())),
                    (_, Some(n)) => Ok(Value::Float(n.to_f64())),
                    _ => err(span, format!("`{ty}.from` can't take a {}", v.type_name())),
                };
            }

            if ty == "char" {
                return match v.as_whole() {
                    Some(i) => match u32::try_from(i).ok().and_then(char::from_u32) {
                        Some(c) => Ok(if try_ { Value::ok(Value::Char(c)) } else { Value::Char(c) }),
                        None if try_ => Ok(Value::err(Value::str(format!("{i} is not a character")))),
                        None => err(span, format!("{i} is not a character")),
                    },
                    None => err(span, format!("`char.from` can't take a {}", v.type_name())),
                };
            }

            let (lo, hi) = int_range(ty);

            let n: Whole = match v {
                Value::Int(i) => i.into(),
                Value::Large(n) => *n,
                Value::Char(c) => (c as u32).into(),
                Value::Bool(b) => (b as u8).into(),
                other => return err(span, format!("`{ty}.from` can't take a {}", other.type_name())),
            };

            let fits = n >= lo && n <= hi;

            if try_ {
                Ok(if fits {
                    Value::ok(Value::whole(n))
                } else {
                    Value::err(Value::str(format!("{n} doesn't fit in {ty}")))
                })
            } else if fits {
                Ok(Value::whole(n))
            } else {
                err(span, format!("{n} doesn't fit in {ty}: use `{ty}.try_from`"))
            }
        }

        // ---- Option and Result
        "opt.is_some" | "opt.is_none" | "res.is_ok" | "res.is_err" => {
            let Value::Variant(v) = &r else { unreachable!() };
            Ok(Value::Bool(match name {
                "opt.is_some" => v.name == "Some",
                "opt.is_none" => v.name == "None",
                "res.is_ok" => v.name == "Ok",
                _ => v.name == "Err",
            }))
        }
        "opt.unwrap" | "res.unwrap" | "opt.expect" | "res.expect" => {
            let Value::Variant(v) = &r else { unreachable!() };

            if matches!(v.name.as_str(), "Some" | "Ok") {
                return Ok(v.fields.borrow()[0].read());
            }

            let msg =
                if name.ends_with("expect") { display(&a(0)?) } else { format!("called `unwrap` on {}", debug(&r)) };
            err(span, msg)
        }
        "opt.unwrap_or" | "res.unwrap_or" => {
            let Value::Variant(v) = &r else { unreachable!() };

            if matches!(v.name.as_str(), "Some" | "Ok") {
                return Ok(v.fields.borrow()[0].read());
            }

            a(0)
        }
        "opt.unwrap_or_else" | "res.unwrap_or_else" => {
            let Value::Variant(v) = &r else { unreachable!() };
            let inner = v.fields.borrow().first().cloned();

            match inner {
                Some(value) if v.name != "Err" => Ok(value.read()),
                error => it.apply(&a(0)?, vec![(None, error.unwrap_or(Value::Unit))], span),
            }
        }
        "opt.map" | "res.map" | "res.map_err" => {
            let Value::Variant(v) = &r else { unreachable!() };

            let hit = match name {
                "opt.map" => v.name == "Some",
                "res.map" => v.name == "Ok",
                _ => v.name == "Err",
            };

            if !hit {
                return Ok(r.clone());
            }

            let inner = v.fields.borrow()[0].clone();
            let mapped = it.apply(&a(0)?, vec![(None, inner)], span)?;
            Ok(Value::variant(&v.name, vec![mapped]))
        }

        // ---- the system
        _ if name.strip_prefix("Intrinsics.").is_some_and(|name| tools::NAMES.contains(&name)) => {
            let args: Vec<Value> = args.iter().map(|a| a.1.clone()).collect();
            tools::call(it, &name["Intrinsics.".len()..], &args, span)
        }
        "Io.read_all" => {
            it.flush();
            let mut text = String::new();

            let read = match &mut it.world.input {
                Some(input) => input.read_to_string(&mut text),
                None => std::io::stdin().read_to_string(&mut text),
            };

            read.map(|_| Value::str(text)).or_else(|e| err(span, e.to_string()))
        }
        "Io.write_bytes" => {
            it.write_bytes(&bytes_of(&a(0)?, span)?);
            Ok(Value::Unit)
        }
        "Io.read_line" => {
            it.flush();
            let mut line = String::new();

            let read = match &mut it.world.input {
                Some(input) => input.read_line(&mut line),
                None => std::io::stdin().read_line(&mut line),
            };

            Ok(match read {
                Ok(0) => Value::none(),
                Ok(_) => Value::some(Value::str(line.lines().next().unwrap_or(""))),
                Err(e) => return err(span, e.to_string()),
            })
        }
        _ => err(span, format!("`{name}` isn't available in the interpreter")),
    }
}
