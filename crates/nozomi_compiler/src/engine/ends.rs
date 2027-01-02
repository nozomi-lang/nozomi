//! The end of a value, where a program can see it: its `drop` runs, and its fields end from last to
//! first.
//!
//! Such a value is a node that knows how it ends (`is_node` in `make/types.rs`). When its `Owner`
//! goes, wherever that is, the value comes into a list. The machine goes through that before
//! anything else happens that somebody can see: before a call, and after each statement.
//! `Step::Scope` empties the names of a block, in the order in which they end.

use super::room;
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

/// So many nodes can be freed inside each other.
const DEEPEST: usize = 50;

/// What still has to end, where the last one is the next.
enum Left {
    Value(Ended),
    /// From last to first.
    Fields(Vec<Value>),
}

thread_local! {
    static FREEING: Cell<usize> = const { Cell::new(0) };
    static DEEP: RefCell<Vec<Rc<Node>>> = const { RefCell::new(Vec::new()) };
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
        room::inside(|| self.borrow_mut().hush());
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
        let Some(node) = self.0.take() else { return };

        if node.ends == Ends::Quietly {
            return free(node);
        }

        let value = node.take();

        if !matches!(value, Value::Empty) {
            // While a thread ends, there is no list any more.
            _ = ENDED.try_with(|ended| ended.borrow_mut().push(Ended { value, ends: node.ends }));
            HAS_ENDED.set(true);
        }
    }
}

/// Frees a node, and what is in it. In a long list, each node is in the one before, which is more
/// than the stack of a web page can take. So those that are very deep wait until the others are gone.
fn free(node: Rc<Node>) {
    if !room::is_counted() || Rc::strong_count(&node) > 1 {
        return;
    }

    FREEING.with(|freeing| {
        let depth = freeing.get();

        if depth == DEEPEST {
            // While a thread ends, there is no list any more.
            _ = DEEP.try_with(|deep| deep.borrow_mut().push(node));
            return;
        }

        freeing.set(depth + 1);
        drop(node);

        if depth == 0 {
            free_the_deep_ones();
        }

        freeing.set(depth);
    });
}
fn free_the_deep_ones() {
    while let Ok(Some(node)) = DEEP.try_with(|deep| deep.borrow_mut().pop()) {
        drop(node);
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
        let on_the_way = (std::mem::take(&mut self.given), std::mem::take(&mut self.again));
        // A value can have a long way to its last part, so no function calls itself here.
        let mut left = Vec::new();

        loop {
            // What ends with a field does so before the next field.
            if HAS_ENDED.replace(false) {
                ENDED.with_borrow_mut(|ended| left.extend(ended.drain(..).rev().map(Left::Value)));
            }

            match left.pop() {
                Some(Left::Value(ended)) => left.extend(self.end_one(ended)?),
                Some(Left::Fields(mut fields)) => {
                    let last = fields.pop();

                    if !fields.is_empty() {
                        left.push(Left::Fields(fields));
                    }

                    drop(last);
                }
                None => break,
            }
        }

        (self.given, self.again) = on_the_way;
        Ok(())
    }

    /// Gives the fields, which end after it.
    fn end_one(&mut self, Ended { mut value, ends }: Ended) -> Result<Option<Left>, Out> {
        if let Ends::Drops(function) = ends {
            let node = Node::new(value, Ends::Quietly);
            self.stack.push(Value::Lent(Lent::In(node.clone())));
            self.call_drop(function, self.code.functions[function as usize].at)?;
            value = node.take();
        }

        Ok(match value {
            Value::Many(fields) => Some(Left::Fields(*fields)),
            Value::Variant(of) if of.others.is_empty() => None,
            Value::Variant(mut of) => {
                let mut fields = std::mem::take(&mut of.others);
                fields.insert(0, std::mem::take(&mut of.first));
                Some(Left::Fields(fields))
            }
            _ => None,
        })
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
