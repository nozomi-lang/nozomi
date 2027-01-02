//! Several numbers in one value, such as an `f32x8`, and the answers to a question about each of
//! them, a `boolx8`. Here they are a list, and every operation goes through them one by one.

use super::numbers;
use super::place::out_of_bounds;
use super::run::{Machine, Out};
use super::steps::{At, Math, Step, Width};
use super::value::Value;
use std::cmp::Ordering;

pub struct Lanes {
    pub does: Does,
    /// What each of them is, in what it works with.
    pub of: Lane,
    pub given: Box<[Step]>,
    pub at: At,
}

#[derive(Clone, Copy)]
pub enum Lane {
    Whole(Width),
    Single,
    Float,
    Bool,
}

#[derive(Clone, Copy)]
pub enum Does {
    Math(Math),
    /// The same with what is at a place, which gets the result.
    Change(Math),
    Negate,
    Not,
    /// The same number this often.
    All(usize),
    /// So many items of a Vector.
    Load(usize),
    Store,
    /// Each as a number of this type.
    To(Lane),
    Is(Ordering),
    Min,
    Max,
    Abs,
    Sqrt,
    MulAdd,
    Sum,
    Largest,
    Smallest,
    Any,
    Every,
    Count,
    Places,
    Choose,
    Lane,
}

impl Lanes {
    pub fn value(&self, m: &mut Machine) -> Result<Value, Out> {
        let first = self.given[0].value(m)?;

        match self.does {
            Does::All(count) => return Ok(Value::many((0..count).map(|_| first.copy()).collect())),
            Does::Load(count) => {
                let at = self.given[1].int(m)? as u64;
                let items = m.with_some(&first, at, count, |items| items.iter().map(Value::copy).collect());
                let items = items.map_err(|length| outside(length, at, count));
                return items.map(Value::many).map_err(|why| m.stop(self.at, why));
            }
            _ => {}
        }

        let lanes = first.into_many();

        match self.does {
            Does::Store => {
                let items = self.given[1].value(m)?;
                let at = self.given[2].int(m)? as u64;
                let stored = m.change_part(&items, |items| {
                    let start = part(items.len(), at, lanes.len())?;
                    items[start..].iter_mut().zip(lanes).for_each(|(item, x)| *item = x);
                    Ok(Value::Empty)
                });
                return stored.map_err(|why: String| m.stop(self.at, why));
            }
            Does::Change(math) => {
                let place = self.given[1].value(m)?;
                let changed = m.change_items(&place, |items| {
                    items.iter_mut().zip(&lanes).try_for_each(|(x, by)| self.math(math, x, by).map(|new| *x = new))
                });
                return changed.map(|()| Value::Empty).map_err(|why| m.stop(self.at, why));
            }
            Does::Lane => {
                let i = self.given[1].int(m)? as u64;
                let count = lanes.len();
                let lane = lanes.into_iter().nth(i as usize);
                return lane.ok_or_else(|| m.stop(self.at, out_of_bounds(i, count)));
            }
            Does::MulAdd | Does::Choose => {
                let (b, c) = (self.given[1].value(m)?.into_many(), self.given[2].value(m)?.into_many());
                let one = if let Does::Choose = self.does { chosen } else { mul_add };
                let all = lanes.into_iter().zip(b.into_iter().zip(c));
                return Ok(Value::many(all.map(|(a, (b, c))| one(a, b, c)).collect()));
            }
            _ => {}
        }

        if let Some(other) = self.given.get(1) {
            let other = other.value(m)?.into_many();
            let all = lanes.iter().zip(&other).map(|(a, b)| self.of_two(a, b));
            return all.collect::<Result<_, _>>().map(Value::many).map_err(|why| m.stop(self.at, why));
        }

        self.of_one(lanes).map_err(|why| m.stop(self.at, why))
    }

    fn of_two(&self, a: &Value, b: &Value) -> Result<Value, String> {
        Ok(match self.does {
            Does::Math(math) => return self.math(math, a, b),
            Does::Is(order) => Value::Bool(self.order(a, b) == Some(order)),
            Does::Min => self.end(a, b, Ordering::Less),
            _ => self.end(a, b, Ordering::Greater),
        })
    }
    fn math(&self, math: Math, a: &Value, b: &Value) -> Result<Value, String> {
        Ok(match (self.of, a, b) {
            (Lane::Whole(width), a, b) => Value::Int(numbers::whole(math, width, a.int(), b.int())?),
            (_, Value::Single(a), Value::Single(b)) => Value::Single(numbers::real(math, *a, *b)),
            (_, Value::Float(a), Value::Float(b)) => Value::Float(numbers::real(math, *a, *b)),
            (_, a, b) => Value::Bool(match math {
                Math::And => a.bool() && b.bool(),
                Math::Or => a.bool() || b.bool(),
                _ => a.bool() != b.bool(),
            }),
        })
    }
    fn order(&self, a: &Value, b: &Value) -> Option<Ordering> {
        match self.of {
            Lane::Whole(width) if width.is_unsigned() => Some((a.int() as u64).cmp(&(b.int() as u64))),
            Lane::Whole(_) => Some(a.int().cmp(&b.int())),
            _ => a.float().partial_cmp(&b.float()),
        }
    }
    /// The smaller or the larger one.
    fn end(&self, a: &Value, b: &Value, wanted: Ordering) -> Value {
        match (self.of, wanted) {
            (Lane::Whole(_), _) => if self.order(a, b) == Some(wanted) { a } else { b }.copy(),
            (_, Ordering::Less) => numbers::same_size(a, numbers::least(a.float(), b.float())),
            _ => numbers::same_size(a, numbers::most(a.float(), b.float())),
        }
    }

    fn of_one(&self, lanes: Vec<Value>) -> Result<Value, String> {
        let each = |f: &dyn Fn(Value) -> Result<Value, String>| {
            lanes.iter().map(|x| f(x.copy())).collect::<Result<_, _>>().map(Value::many)
        };
        let places = || (0..lanes.len()).filter(|i| lanes[*i].bool());

        Ok(match self.does {
            Does::Negate | Does::Abs => {
                let is_abs = matches!(self.does, Does::Abs);
                return each(&|x| {
                    Ok(match (self.of, x) {
                        (Lane::Whole(_), Value::Int(n)) if is_abs && n >= 0 => Value::Int(n),
                        (Lane::Whole(width), x) => Value::Int(numbers::whole(Math::Sub, width, 0, x.int())?),
                        (_, x) => numbers::same_size(&x, if is_abs { x.float().abs() } else { -x.float() }),
                    })
                });
            }
            Does::Not => {
                return each(&|x| {
                    Ok(match self.of {
                        Lane::Whole(width) => Value::Int(width.cut(!x.int())),
                        _ => Value::Bool(!x.bool()),
                    })
                });
            }
            Does::Sqrt => return each(&|x| Ok(numbers::same_size(&x, x.float().sqrt()))),
            Does::To(to) => return each(&|x| self.as_lane(&x, to)),
            Does::Sum => {
                let mut all = lanes.iter();
                let first = all.next().map_or(Value::Empty, Value::copy);
                all.try_fold(first, |sum, x| self.math(Math::Add, &sum, x))?
            }
            // One half with the other: which of two zeros it is can depend on the order.
            Does::Largest | Does::Smallest => {
                let wanted = if let Does::Largest = self.does { Ordering::Greater } else { Ordering::Less };
                let mut left = lanes;

                while left.len() > 1 {
                    let other = left.split_off(left.len() / 2);
                    left = left.iter().zip(&other).map(|(a, b)| self.end(a, b, wanted)).collect();
                }

                left.remove(0)
            }
            Does::Any => Value::Bool(places().next().is_some()),
            Does::Every => Value::Bool(places().count() == lanes.len()),
            Does::Count => Value::size(places().count()),
            _ => Value::many(places().map(Value::size).collect()),
        })
    }
    fn as_lane(&self, x: &Value, to: Lane) -> Result<Value, String> {
        let from = if let Lane::Whole(width) = self.of { width } else { Width::I64 };

        match to {
            Lane::Whole(to) => {
                numbers::to_whole(x, from, to).map(Value::Int).ok_or_else(|| numbers::no_room(x, from, to))
            }
            Lane::Single => Ok(Value::Single(numbers::to_single(x, from))),
            _ => Ok(Value::Float(numbers::to_float(x, from))),
        }
    }
}

fn mul_add(x: Value, a: Value, b: Value) -> Value {
    numbers::mul_add(&x, &a, &b)
}
fn chosen(is_first: Value, yes: Value, no: Value) -> Value {
    if is_first.bool() {
        yes
    } else {
        no
    }
}

/// Where the part with so many items starts, if the Vector has all of them.
fn part(length: usize, at: u64, count: usize) -> Result<usize, String> {
    match at.checked_add(count as u64) {
        Some(end) if end <= length as u64 => Ok(at as usize),
        _ => Err(outside(length, at, count)),
    }
}
fn outside(length: usize, at: u64, count: usize) -> String {
    format!("the {count} items from index {at} on are out of bounds for length {length}")
}
