//! SIMD types in the interpreter: every lane apart, as one number.

use super::*;
use crate::lanes;
use crate::value::LanesVal;

fn new<'a>(ty: &str, items: Vec<Value<'a>>) -> Value<'a> {
    Value::Lanes(Rc::new(LanesVal { ty: ty.to_string(), items }))
}
fn answers<'a>(items: Vec<bool>) -> Value<'a> {
    new(&format!("boolx{}", items.len()), items.into_iter().map(Value::Bool).collect())
}
fn lanes_of<'a>(v: &Value<'a>, span: &Span) -> R<'a, Rc<LanesVal<'a>>> {
    match v {
        Value::Lanes(l) => Ok(l.clone()),
        other => err(span, format!("expected a SIMD type, found a {}", other.type_name())),
    }
}
fn is_true(v: &Value) -> bool {
    matches!(v, Value::Bool(true))
}

pub fn operator<'a>(
    it: &mut Interp<'a>,
    op: BinOp,
    a: &LanesVal<'a>,
    b: &LanesVal<'a>,
    span: &Span,
) -> R<'a, Value<'a>> {
    let mut items = Vec::new();

    for (x, y) in a.items.iter().zip(&b.items) {
        items.push(match (op, x, y) {
            (BinOp::And, Value::Bool(x), Value::Bool(y)) => Value::Bool(*x && *y),
            (BinOp::Or, Value::Bool(x), Value::Bool(y)) => Value::Bool(*x || *y),
            _ => binop(it, op, x.clone(), y.clone(), span)?,
        });
    }

    Ok(new(&a.ty, items))
}
/// The same change to every lane.
pub fn each<'a>(a: &LanesVal<'a>, change: impl FnMut(&Value<'a>) -> R<'a, Value<'a>>) -> R<'a, Value<'a>> {
    Ok(new(&a.ty, a.items.iter().map(change).collect::<Result<_, _>>()?))
}

/// The places of a part of a Vector, if it is inside.
fn part<'a>(count: usize, at: &Value<'a>, len: usize, span: &Span) -> R<'a, std::ops::Range<usize>> {
    let at = size(as_int(at, span)?);

    match at.checked_add(count) {
        Some(end) if end <= len => Ok(at..end),
        _ => err(span, format!("the {count} items from index {at} on are out of bounds for length {len}")),
    }
}

/// `f32x8.all`, `f32x8.load` and `f32x8.from`.
pub fn function<'a>(
    it: &mut Interp<'a>,
    ty: &str,
    name: &str,
    args: Vec<(Option<String>, Value<'a>)>,
    span: &Span,
) -> R<'a, Value<'a>> {
    let (of, count) = lanes::lanes(ty).expect("a SIMD type");
    let first = arg(&args, 0, name, span)?;

    match name {
        "all" => Ok(new(ty, vec![first; count])),
        "load" => {
            let Value::List(items) = &first else { return err(span, "`load` takes a Vector") };
            let items = items.borrow();
            let part = part(count, &arg(&args, 1, name, span)?, items.len(), span)?;
            Ok(new(ty, items[part].to_vec()))
        }
        _ => {
            let mut items = Vec::new();

            for x in &lanes_of(&first, span)?.items {
                items.push(call(it, &format!("{of}.from"), None, vec![(None, x.clone())], span)?);
            }

            Ok(new(ty, items))
        }
    }
}

pub fn method<'a>(
    it: &mut Interp<'a>,
    a: &LanesVal<'a>,
    name: &str,
    args: Vec<(Option<String>, Value<'a>)>,
    span: &Span,
) -> R<'a, Value<'a>> {
    let one = if a.items[0].as_float().is_some() { "float" } else { "int" };
    let other = |i: usize| lanes_of(&arg(&args, i, name, span)?, span);

    match name {
        "store" => {
            let Value::List(items) = arg(&args, 0, name, span)? else { return err(span, "`store` takes a Vector") };
            let mut items = items.borrow_mut();
            let part = part(a.items.len(), &arg(&args, 1, name, span)?, items.len(), span)?;
            items[part].clone_from_slice(&a.items);
            Ok(Value::Unit)
        }
        "equal" | "less" | "greater" => {
            let b = other(0)?;
            let answer = |(x, y): (&Value, &Value)| {
                let order = match (x.as_float(), y.as_float()) {
                    (Some(x), Some(y)) => x.partial_cmp(&y),
                    _ => x.as_whole().partial_cmp(&y.as_whole()),
                };

                match name {
                    "equal" => order == Some(Ordering::Equal),
                    "less" => order == Some(Ordering::Less),
                    _ => order == Some(Ordering::Greater),
                }
            };
            Ok(answers(a.items.iter().zip(&b.items).map(answer).collect()))
        }
        "min" | "max" => {
            let b = other(0)?;
            let mut items = Vec::new();

            for (x, y) in a.items.iter().zip(&b.items) {
                items.push(call(it, &format!("{one}.{name}"), Some(x.clone()), vec![(None, y.clone())], span)?);
            }

            Ok(new(&a.ty, items))
        }
        "abs" | "sqrt" => each(a, |x| call(it, &format!("{one}.{name}"), Some(x.clone()), vec![], span)),
        "mul_add" => {
            let (b, c) = (other(0)?, other(1)?);
            let mut items = Vec::new();

            for (x, (y, z)) in a.items.iter().zip(b.items.iter().zip(&c.items)) {
                let given = vec![(None, y.clone()), (None, z.clone())];
                items.push(call(it, &format!("{one}.mul_add"), Some(x.clone()), given, span)?);
            }

            Ok(new(&a.ty, items))
        }
        "sum" => {
            let first = a.items[0].clone();
            a.items[1..].iter().try_fold(first, |sum, x| binop(it, BinOp::Add, sum, x.clone(), span))
        }
        "largest" | "smallest" => {
            let method = format!("{one}.{}", if name == "largest" { "max" } else { "min" });
            let mut items = a.items.clone();

            // One half with the other, as in a built program: which of 0.0 and -0.0 it is can depend on that.
            while items.len() > 1 {
                let other = items.split_off(items.len() / 2);

                for (x, y) in items.iter_mut().zip(other) {
                    *x = call(it, &method, Some(x.clone()), vec![(None, y)], span)?;
                }
            }

            Ok(items.remove(0))
        }
        "any" => Ok(Value::Bool(a.items.iter().any(is_true))),
        "all" => Ok(Value::Bool(a.items.iter().all(is_true))),
        "count" => Ok(Value::Int(a.items.iter().filter(|x| is_true(x)).count() as i64)),
        "places" => {
            let places = a.items.iter().enumerate().filter(|(_, x)| is_true(x));
            Ok(Value::list(places.map(|(i, _)| Value::Int(i as i64)).collect()))
        }
        "choose" => {
            let (yes, no) = (other(0)?, other(1)?);
            let items = a.items.iter().zip(yes.items.iter().zip(&no.items));
            Ok(new(&yes.ty, items.map(|(x, (yes, no))| if is_true(x) { yes.clone() } else { no.clone() }).collect()))
        }
        _ => err(span, format!("a `{}` has no method `{name}`", a.ty)),
    }
}
/// Is this method called without an argument?
pub fn is_alone(name: &str) -> bool {
    !matches!(name, "store" | "equal" | "less" | "greater" | "min" | "max" | "mul_add" | "choose")
}
