//! The end of a value, where a program can see it: its `drop` runs, and its fields end from last to
//! first.
//!
//! Such a value is a node that knows how it ends (`is_node` in `make/types.rs`). When its `Owner`
//! goes, wherever that is, the value comes into a list. The machine goes through that before
//! anything else happens that somebody can see: before a call, and after each statement.
//! `Step::Scope` empties the names of a block, in the order in which they end.

use super::run::{Machine, Out};
use super::value::{Lent, Value};
use std::cell::{Cell, RefCell};
use std::ops::{Deref, Range};
use std::rc::Rc;

/// What a borrow of something in a node keeps.
pub struct Node {
    value: RefCell<Value>,
    pub ends: Ends,
}

/// What happens when the value of a node ends.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ends {
    /// Nothing that somebody can see.
    Quietly,
    /// Its fields end from last to first.
    InOrder,
    /// This function runs before that.
    Drops(u32),
}

/// Who has this has the value. Everybody else has only a borrow.
pub struct Owner(Option<Rc<Node>>);

/// A value that is gone, but whose end nobody has seen yet.
struct Ended {
    value: Value,
    ends: Ends,
}

thread_local! {
    static ENDED: RefCell<Vec<Ended>> = const { RefCell::new(Vec::new()) };
    /// Is there something in it? This is asked after each step of a program with a `drop`.
    static HAS_ENDED: Cell<bool> = const { Cell::new(false) };
}

impl Node {
    pub fn new(value: Value, ends: Ends) -> Rc<Node> {
        Rc::new(Node { value: RefCell::new(value), ends })
    }
}

impl Deref for Node {
    type Target = RefCell<Value>;

    fn deref(&self) -> &RefCell<Value> {
        &self.value
    }
}

impl Owner {
    pub fn new(value: Value, ends: Ends) -> Owner {
        Owner(Some(Node::new(value, ends)))
    }

    /// For a borrow of it.
    pub fn node(&self) -> Rc<Node> {
        Rc::clone(self)
    }

    /// Lets somebody look at a borrowed node as if it were the value.
    pub fn with<R>(node: &Rc<Node>, f: impl FnOnce(&Value) -> R) -> R {
        let whole = Value::Node(Owner(Some(node.clone())));
        let result = f(&whole);

        if let Value::Node(mut owner) = whole {
            owner.0 = None;
        }

        result
    }

    /// What is in it. The value goes on without its node, so it doesn't end.
    pub fn open(mut self) -> Value {
        match self.0.take().map(Rc::try_unwrap) {
            Some(Ok(node)) => node.value.into_inner(),
            Some(Err(shared)) => shared.take(),
            None => Value::Empty,
        }
    }

    /// Nobody sees the end of this copy.
    fn hush(&mut self) {
        let value = std::mem::replace(self, Owner(None)).open();
        *self = Owner::new(value, Ends::Quietly);
        self.borrow_mut().hush();
    }
}

impl Deref for Owner {
    type Target = Rc<Node>;

    fn deref(&self) -> &Rc<Node> {
        self.0.as_ref().expect("only `open` and `with` take it")
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let Some(node) = self.0.take().filter(|node| node.ends != Ends::Quietly) else { return };
        let value = node.take();

        if !matches!(value, Value::Empty) {
            // While a thread ends, there is no list any more.
            _ = ENDED.try_with(|ended| ended.borrow_mut().push(Ended { value, ends: node.ends }));
            HAS_ENDED.set(true);
        }
    }
}

impl Value {
    /// Makes this a value that only the engine has, and whose end nobody sees.
    pub fn hush(&mut self) {
        match self {
            Value::Node(owner) => owner.hush(),
            Value::Many(items) => items.iter_mut().for_each(Value::hush),
            Value::Map(map) => map.entries.iter_mut().for_each(Value::hush),
            Value::Variant(of) => {
                of.first.hush();
                of.others.iter_mut().for_each(Value::hush);
            }
            _ => {}
        }
    }
}

/// What the run before left.
pub fn forget_all() {
    ENDED.take();
    HAS_ENDED.set(false);
}

impl Machine<'_> {
    /// Ends what is gone since the last time.
    #[inline]
    pub fn end(&mut self) -> Result<(), Out> {
        if HAS_ENDED.get() {
            self.end_all()
        } else {
            Ok(())
        }
    }
    #[inline(never)]
    fn end_all(&mut self) -> Result<(), Out> {
        HAS_ENDED.set(false);
        let on_the_way = (std::mem::take(&mut self.given), std::mem::take(&mut self.again));

        for ended in ENDED.take() {
            self.end_one(ended)?;
        }

        (self.given, self.again) = on_the_way;
        Ok(())
    }

    fn end_one(&mut self, Ended { mut value, ends }: Ended) -> Result<(), Out> {
        if let Ends::Drops(function) = ends {
            let node = Node::new(value, Ends::Quietly);
            self.stack.push(Value::Lent(Lent::In(node.clone())));
            self.call(function, self.code.functions[function as usize].at)?;
            value = node.take();
        }

        match value {
            Value::Many(mut fields) => self.end_last_first(&mut fields),
            Value::Variant(mut of) => {
                self.end_last_first(&mut of.others)?;
                drop(of);
                self.end()
            }
            other => {
                drop(other);
                self.end()
            }
        }
    }
    fn end_last_first(&mut self, fields: &mut Vec<Value>) -> Result<(), Out> {
        while let Some(field) = fields.pop() {
            drop(field);
            self.end()?;
        }

        Ok(())
    }

    /// Empties these slots, from last to first, and what a `return` left above them.
    pub fn end_slots(&mut self, slots: Range<u32>, height: usize) -> Result<(), Out> {
        self.end()?;

        while self.stack.len() > height {
            drop(self.stack.pop());
            self.end()?;
        }

        slots.rev().try_for_each(|slot| self.end_slot(slot))
    }
    pub fn end_slot(&mut self, slot: u32) -> Result<(), Out> {
        if self.local(slot).is_plain() {
            return Ok(());
        }

        drop(std::mem::take(self.local_mut(slot)));
        self.end()
    }
}
