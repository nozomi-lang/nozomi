//! Functions as values: a `fun`, what it takes along from around it, and its calls.
//!
//! Most of them are written right where a function of the library gets them: `xs.map fun x -> x + 1`.
//! Such a one is only a part of the function around it (`Value::Here`) and sees its variables. All
//! others can outlive the place where they are written, so they are functions of their own, and get
//! what they use from around them as further arguments (`Value::Fun`).

use super::ends::{Ends, Owner};
use super::run::{Machine, Out};
use super::steps::{At, NewFun, Step};
use super::value::{another_type, Lent, Value};
use std::rc::Rc;

pub struct Fun {
    /// Its number in `Code::inside`.
    pub function: u32,
    /// Values that are small, and borrows of all others. Beside a borrow is what it is of, if the
    /// function owns that.
    pub captured: Vec<(Value, Value)>,
}

/// A function that a step of the library got, and where.
pub struct Given {
    pub fun: Value,
    pub at: At,
}

impl Given {
    #[inline]
    pub fn call<const N: usize>(&self, m: &mut Machine, given: [Value; N]) -> Result<Value, Out> {
        match &self.fun {
            Value::Here(n) => m.here(*n, given)?.value(m),
            fun => m.call_fun(fun, given, self.at),
        }
    }

    #[inline]
    pub fn test<const N: usize>(&self, m: &mut Machine, given: [Value; N]) -> Result<bool, Out> {
        match &self.fun {
            Value::Here(n) => m.here(*n, given)?.test(m),
            fun => Ok(m.call_fun(fun, given, self.at)?.bool()),
        }
    }

    pub fn copy(&self) -> Given {
        Given { fun: self.fun.copy(), at: self.at }
    }
}

impl<'c> Machine<'c> {
    /// The steps of a function that is a part of the running one.
    #[inline]
    fn here<const N: usize>(&mut self, n: u32, given: [Value; N]) -> Result<&'c Step, Out> {
        if self.code.sees_drops {
            self.end()?;
        }

        let code = self.code;
        let here = &code.here[n as usize];

        for (slot, value) in (here.first..).zip(given) {
            self.set(slot, value);
        }

        Ok(&here.body)
    }

    pub fn call_fun(&mut self, fun: &Value, given: impl IntoIterator<Item = Value>, at: At) -> Result<Value, Out> {
        self.stack.extend(given);
        self.call_with_given(fun, at)
    }
    /// The same where the arguments are already on the stack.
    pub fn call_with_given(&mut self, fun: &Value, at: At) -> Result<Value, Out> {
        let fun = match fun {
            Value::Fun(fun) => fun,
            // One that changes something can be lent.
            Value::Lent(_) => return self.call_with_given(&self.behind(fun, Value::copy), at),
            _ => another_type(),
        };
        self.stack.extend(fun.captured.iter().map(|(value, _)| value.copy()));
        let code = self.code;
        self.enter(&code.inside[fun.function as usize], at)
    }

    /// Something is on the stack for as long as somebody looks at a borrow of it.
    #[inline]
    pub fn while_lent<R>(
        &mut self,
        value: Value,
        look: impl FnOnce(&mut Self, Value) -> Result<R, Out>,
    ) -> Result<(Value, R), Out> {
        self.stack.push(value);
        let borrow = self.lend_slot(self.stack.len() as u32 - 1);
        let result = look(self, borrow)?;
        Ok((self.stack.pop().unwrap_or_default(), result))
    }
}

impl NewFun {
    pub fn make(&self, m: &mut Machine) -> Result<Value, Out> {
        let mut captured = Vec::with_capacity(self.captured.len());

        for (value, is_own) in &self.captured {
            let value = value.value(m)?;
            captured.push(if *is_own { with_home(value) } else { (value, Value::Empty) });
        }

        Ok(Value::Fun(Rc::new(Fun { function: self.function, captured })))
    }
}

/// A borrow of a value that isn't on the stack, and the value.
pub fn with_home(value: Value) -> (Value, Value) {
    let (borrow, home) = match value {
        Value::Node(node) => (Lent::In(node.node()), node),
        value => {
            let home = Owner::new(Value::many(vec![value]), Ends::Quietly);
            (Lent::Field([0], home.node()), home)
        }
    };
    (Value::Lent(borrow), Value::Node(home))
}
