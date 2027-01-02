//! What a program works with while the engine runs it.
//!
//! A value doesn't know its type: each step is made for the type of what it gets. So a struct, a
//! tuple and a Vector look the same here, and a `u64` is an `i64` with the same bits.

use super::ends::{Ends, Node, Owner};
use super::functions::Fun;
use super::map::Map;
use super::place::Joined;
use super::room;
use super::walk::Walk;
use std::rc::Rc;

#[derive(Default)]
pub enum Value {
    /// `()`, and what is left where a value was moved away. Also the `None` of an Option whose
    /// other values are never `Empty`: such a `Some` is only what is in it (`Form::Bare`).
    #[default]
    Empty,
    Bool(bool),
    Int(i64),
    /// A number of 128 bits that doesn't fit in an `i64`. One that does is an `Int`.
    Wide(Box<i128>),
    Float(f64),
    Single(f32),
    Char(char),
    /// A variant without fields.
    Tag(u32),
    Text(Box<String>),
    /// The items of a Vector, or the fields of a struct or a tuple.
    Many(Box<Vec<Value>>),
    Map(Box<Map>),
    Variant(Box<Variant>),
    /// A value of a type that contains itself: a borrow of something deep in a tree starts at the
    /// nearest of these, so it stays short. Also one whose end a program can see.
    Node(Owner),
    Lent(Lent),
    /// What gives items one after the other, as `text.words` does.
    Walk(Box<Walk>),
    /// A function that is a part of the running one, by its number in `Code::here`.
    Here(u32),
    /// Any other function. What it changes is behind a borrow, so a copy is the same function.
    Fun(Rc<Fun>),
}

// The tags of an Option that isn't bare, and of a Result.
pub const NONE: u32 = 0;
pub const SOME: u32 = 1;
pub const OK: u32 = 0;
pub const ERR: u32 = 1;

pub struct Variant {
    pub tag: u32,
    /// Most variants have one field, and that one needs no list.
    pub first: Value,
    pub others: Vec<Value>,
}

/// A borrow: a place on the stack, and the way from there, as `field 2, item 7`. The check of the
/// borrows has shown that the value stays there. A `&` of something small is the value itself
/// (`is_small` in `make/types.rs`).
#[derive(Clone)]
pub enum Lent {
    At(u32),
    One(u32, [u32; 1]),
    Two(u32, [u32; 2]),
    /// A node, and a field of one.
    In(Rc<Node>),
    Field([u32; 1], Rc<Node>),
    Far(Box<Far>),
}

#[derive(Clone)]
pub struct Far {
    pub start: Start,
    pub way: Vec<u32>,
    /// Only these items, or these bytes of a text: `&xs[2..5]`.
    pub part: Option<(usize, usize)>,
}

#[derive(Clone)]
pub enum Start {
    Slot(u32),
    Node(Rc<Node>),
}

impl Value {
    pub fn text(text: impl Into<String>) -> Value {
        Value::Text(Box::new(text.into()))
    }
    pub fn many(items: Vec<Value>) -> Value {
        Value::Many(Box::new(items))
    }
    /// A pair that the library makes, and how it ends.
    pub fn pair(a: Value, b: Value, ends: Ends) -> Value {
        let pair = Value::many(vec![a, b]);
        if ends == Ends::Quietly {
            pair
        } else {
            Value::Node(Owner::new(pair, ends))
        }
    }
    pub fn variant(tag: u32, mut fields: Vec<Value>) -> Value {
        if fields.is_empty() {
            return Value::Tag(tag);
        }

        let first = fields.remove(0);
        Value::Variant(Box::new(Variant { tag, first, others: fields }))
    }
    /// A `Some` or a `None`, for an Option that is bare or isn't.
    pub fn option(value: Option<Value>, is_bare: bool) -> Value {
        match value {
            Some(value) if is_bare => value,
            Some(value) => Value::variant(SOME, vec![value]),
            None if is_bare => Value::Empty,
            None => Value::Tag(NONE),
        }
    }
    /// Is it the `None` of an Option that is bare? A node in such an Option stays when somebody with
    /// a borrow of it puts a `None` there.
    pub fn is_none(&self) -> bool {
        match self {
            Value::Empty => true,
            Value::Node(node) => matches!(*node.borrow(), Value::Empty),
            _ => false,
        }
    }
    pub fn into_option(self, is_bare: bool) -> Option<Value> {
        match self {
            value if is_bare => (!value.is_none()).then_some(value),
            Value::Variant(some) => Some(some.first),
            Value::Tag(_) => None,
            _ => another_type(),
        }
    }
    pub fn result(value: Result<Value, String>) -> Value {
        match value {
            Ok(value) => Value::variant(OK, vec![value]),
            Err(why) => Value::variant(ERR, vec![Value::text(why)]),
        }
    }
    pub fn into_result(self) -> Result<Value, Value> {
        let Value::Variant(of) = self else { another_type() };

        if of.tag == OK {
            Ok(of.first)
        } else {
            Err(of.first)
        }
    }
    pub fn size(n: usize) -> Value {
        Value::Int(n as i64)
    }

    /// Has it nothing behind it that has to go with it?
    #[inline(always)]
    pub fn is_plain(&self) -> bool {
        matches!(self, Value::Int(_) | Value::Bool(_) | Value::Empty | Value::Float(_))
    }

    #[inline(always)]
    pub fn int(&self) -> i64 {
        match self {
            Value::Int(n) => *n,
            _ => another_type(),
        }
    }
    #[inline(always)]
    pub fn bool(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            _ => another_type(),
        }
    }
    #[inline(always)]
    pub fn float(&self) -> f64 {
        match self {
            Value::Float(x) => *x,
            Value::Single(x) => f64::from(*x),
            _ => another_type(),
        }
    }
    pub fn char(&self) -> char {
        match self {
            Value::Char(c) => *c,
            _ => another_type(),
        }
    }
    pub fn into_many(self) -> Vec<Value> {
        match self {
            Value::Many(items) => *items,
            Value::Node(node) => node.open().into_many(),
            _ => another_type(),
        }
    }
    pub fn tag(&self) -> u32 {
        match self {
            Value::Tag(tag) => *tag,
            Value::Variant(of) => of.tag,
            Value::Node(node) => node.borrow().tag(),
            _ => another_type(),
        }
    }

    /// A copy of all of it, where no type in it has an `impl Clone`.
    #[inline(always)]
    pub fn copy(&self) -> Value {
        match self {
            Value::Int(n) => Value::Int(*n),
            Value::Float(x) => Value::Float(*x),
            other => other.copy_any(),
        }
    }
    #[inline(never)]
    fn copy_any(&self) -> Value {
        match self {
            Value::Empty => Value::Empty,
            Value::Bool(b) => Value::Bool(*b),
            Value::Int(n) => Value::Int(*n),
            Value::Wide(n) => Value::Wide(n.clone()),
            Value::Float(x) => Value::Float(*x),
            Value::Single(x) => Value::Single(*x),
            Value::Char(c) => Value::Char(*c),
            Value::Tag(tag) => Value::Tag(*tag),
            Value::Text(text) => Value::Text(text.clone()),
            Value::Many(items) => Value::many(items.iter().map(Value::copy).collect()),
            Value::Map(map) => Value::Map(Box::new(map.copy())),
            Value::Variant(of) => Value::Variant(Box::new(Variant {
                tag: of.tag,
                first: of.first.copy(),
                others: of.others.iter().map(Value::copy).collect(),
            })),
            Value::Node(node) => {
                let copy = room::inside(|| node.borrow().copy()).unwrap_or_default();
                Value::Node(Owner::new(copy, node.ends))
            }
            Value::Lent(lent) => Value::Lent(lent.clone()),
            Value::Walk(walk) => Value::Walk(Box::new(walk.copy())),
            Value::Here(n) => Value::Here(*n),
            Value::Fun(fun) => Value::Fun(fun.clone()),
        }
    }
}

impl Variant {
    #[inline(always)]
    pub fn field(&self, n: u32) -> &Value {
        if n == 0 {
            &self.first
        } else {
            &self.others[n as usize - 1]
        }
    }
    #[inline(always)]
    pub fn field_mut(&mut self, n: u32) -> &mut Value {
        if n == 0 {
            &mut self.first
        } else {
            &mut self.others[n as usize - 1]
        }
    }
}

impl Lent {
    pub fn new(start: Start, way: Joined) -> Lent {
        let mut rest = way;

        match (start, [rest.next(), rest.next(), rest.next()]) {
            (Start::Slot(at), [None, ..]) => Lent::At(at),
            (Start::Slot(at), [Some(a), None, _]) => Lent::One(at, [a]),
            (Start::Slot(at), [Some(a), Some(b), None]) => Lent::Two(at, [a, b]),
            (Start::Node(node), [None, ..]) => Lent::In(node),
            (Start::Node(node), [Some(a), None, _]) => Lent::Field([a], node),
            (start, _) => Lent::Far(Box::new(Far { start, way: way.collect(), part: None })),
        }
    }

    pub fn way(&self) -> (Start, &[u32]) {
        match self {
            Lent::At(n) => (Start::Slot(*n), &[]),
            Lent::One(n, way) => (Start::Slot(*n), way),
            Lent::Two(n, way) => (Start::Slot(*n), way),
            Lent::In(node) => (Start::Node(node.clone()), &[]),
            Lent::Field(way, node) => (Start::Node(node.clone()), way),
            Lent::Far(far) => (far.start.clone(), &far.way),
        }
    }
    pub fn part(&self) -> Option<(usize, usize)> {
        if let Lent::Far(far) = self {
            far.part
        } else {
            None
        }
    }
}

/// A step got a value that it wasn't made for, which is a mistake in `make`.
#[cold]
#[inline(never)]
pub fn another_type() -> ! {
    panic!("a bug in `nozomi run`: a step got a value of another type")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Vector has one of these for each item.
    #[test]
    fn a_value_takes_16_bytes() {
        assert_eq!(size_of::<Value>(), 16);
        assert_eq!(size_of::<Result<Value, crate::engine::run::Out>>(), 16);
    }
}
