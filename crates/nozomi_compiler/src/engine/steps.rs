//! What a function is made into: a tree of steps, where every name is already a number. `make`
//! builds it, and `run` goes through it.

use super::ends::Ends;
use super::entries::{EachEntry, Entries, NextEntry};
use super::lanes::Lanes;
use super::place::Place;
use super::run::{Machine, Out};
use super::show::Format;
use super::types::{Form, FormId};
use super::value::Value;
use super::walk::Part;
use crate::ast::Span;
use std::ops::Range;

/// Where a step can stop, as its number in `Code::places`.
pub type At = u32;

/// A whole program.
pub struct Code {
    pub functions: Vec<Function>,
    /// The functions inside others: those that are values of their own, and those that are only a
    /// part of the one around them.
    pub inside: Vec<Function>,
    pub here: Vec<Here>,
    /// The constants and the texts of the program. They are at the bottom of the stack.
    pub fixed: Vec<Step>,
    /// How many slots they need while they are worked out.
    pub fixed_slots: usize,
    /// The constants that have to be worked out. Their slots are above those, and the value of each
    /// is in its first one from its first use on.
    pub kept: Vec<Kept>,
    pub kept_slots: usize,
    pub places: Vec<Span>,
    /// How many steps are around each of them, in its function.
    pub depths: Vec<u16>,
    /// Where the library is in the text of the program.
    pub library: Vec<Span>,
    /// What showing, comparing and cloning have to know about the types.
    pub forms: Vec<Form>,
    /// For each of them: has a type in it an `impl Clone`, an `impl Eq` or an `impl Ord`?
    pub has_own: Vec<bool>,
    /// And is a borrow of it the value itself?
    pub is_small: Vec<bool>,
    /// Does it ask for all cores? The engine has one, and runs a `par for` in order.
    pub is_parallel: bool,
    /// Can a program see when a value ends? Then `Machine::end` has to run.
    pub sees_drops: bool,
}

pub struct Function {
    /// Its name, as an error shows it.
    pub name: Option<String>,
    pub of_library: bool,
    /// Is it a `fun` in another function, or a `drop`? An error doesn't show its calls.
    pub is_inside: bool,
    /// Where it is written. Nobody has written the call of a `drop`.
    pub at: At,
    pub parameters: usize,
    /// How many values it has room for, with its parameters.
    pub slots: usize,
    /// How many steps are inside each other at most.
    pub depth: u16,
    pub body: Step,
}

/// A constant that is worked out when the program uses it the first time.
pub struct Kept {
    pub value: Step,
    /// The use that its steps were made for.
    pub at: At,
    pub first: u32,
    pub slots: u32,
    /// Is a borrow of it the value itself?
    pub is_small: bool,
    /// Can it have a borrow of something in its other slots?
    pub needs_slots: bool,
}

/// A function that is a part of the one around it, as `Value::Here` says.
pub struct Here {
    /// The slot of its first parameter. The others come after it.
    pub first: u32,
    pub body: Step,
}

pub enum Step {
    Empty,
    Bool(bool),
    Int(i64),
    Float(f64),
    Single(f32),
    Char(char),
    Tag(u32),
    Text(Box<str>),

    Copy(Place),
    /// Nothing is left there.
    Take(Place),
    /// A copy whose end nobody sees.
    Glance(Place, At),
    /// A borrow.
    Lend(Place),

    // Whole numbers. What can overflow stops the program.
    Add(Width, Box<[Step; 2]>, At),
    Sub(Width, Box<[Step; 2]>, At),
    Mul(Width, Box<[Step; 2]>, At),
    Whole(Math, Width, Box<[Step; 2]>, At),
    Negate(Width, Box<Step>, At),
    /// The same for those of 128 bits. This one is too large for an `Int`.
    Big(Box<i128>),
    Wide(Math, Width, Box<[Step; 2]>, At),
    /// A `u64` with 128 bits.
    Widen(Box<Step>),
    /// Numbers with a point: of 64 bits, and of 32.
    Real(Math, Box<[Step; 2]>),
    Real32(Math, Box<[Step; 2]>),
    NegateReal(Box<Step>),

    // Tests.
    Less(Box<[Step; 2]>),
    Same(Box<[Step; 2]>),
    Compare(Test, Kind, Box<[Step; 2]>, At),
    Is(Box<(Place, Check)>),
    Not(Box<Step>),
    And(Box<[Step; 2]>),
    Or(Box<[Step; 2]>),

    If(Box<[Step; 3]>),
    /// The steps before the last one give nothing.
    Block(Box<[Step]>),
    /// Empties these slots afterwards, from last to first. Only for a program that can see it, as
    /// the next one.
    Scope(Box<(Step, Range<u32>)>),
    /// The end of a statement, and of the values without a name in it.
    End(Box<[u32]>),
    /// The value of a new name.
    Let(u32, Box<Step>),
    Set(Box<(Place, Step)>),
    /// `place += value` for whole numbers, and for those with a point.
    Change(Math, Width, Box<(Place, Step)>, At),
    ChangeWide(Math, Width, Box<(Place, Step)>, At),
    ChangeReal(Math, Box<(Place, Step)>),
    /// An operator of a Duration, and the type of the number if one side is one.
    Time(Math, Width, Box<[Step; 2]>, At),
    ChangeTime(Math, Width, Box<(Place, Step)>, At),

    Count(Box<Count>),
    Each(Box<Each>),
    EachEntry(Box<EachEntry>),
    /// A loop over what a method `next` gives.
    Next(Box<Next>),
    While(Box<[Step; 2]>),
    Break,
    Continue,
    Return(Box<Step>),
    /// A `return` in it leaves only this.
    Inline(Box<Step>),

    Call(Box<Call>),
    CallValue(Box<CallValue>),
    Here(u32),
    Fun(Box<NewFun>),
    /// The function calls itself as its last step, so it starts again.
    Again(Box<[Step]>),
    /// Something that the library does.
    Do(Box<Do>),
    /// The entries of a Map, one after the other, and the first one from a place on.
    Entries(Box<Entries>),
    NextEntry(Box<NextEntry>),
    PartOf(Box<Step>, Part),

    Many(Box<[Step]>),
    Variant(u32, Box<[Step]>),
    Node(Box<Step>, Ends),
    /// The value without some of its fields, and those.
    Update(Box<(Step, Vec<(u32, Step)>)>),
    Exit(Box<Step>, At),
    /// An error that the program has in it.
    Stop(Box<str>, At),
    Format(Box<Format>),
    Order(Box<Order>),
    Lanes(Box<Lanes>),
    Assert(Box<Assert>),
    /// The first test that is true says which step comes.
    Match(Box<[(Step, Step)]>),
}

/// A comparison of two borrows.
pub struct Order {
    pub test: Test,
    pub of: [Step; 2],
    pub forms: [FormId; 2],
    pub at: At,
}

/// `assert (a == b)`
pub struct Assert {
    pub test: Step,
    /// The slots of both sides of a comparison, and their forms.
    pub sides: Option<[(u32, FormId); 2]>,
    pub at: At,
}

/// `for i in from..to`
pub struct Count {
    pub name: Option<u32>,
    pub from: Step,
    pub to: Step,
    pub is_inclusive: bool,
    pub width: Width,
    pub body: Step,
}

/// `for item in items`
pub struct Each {
    pub name: Option<u32>,
    pub items: Step,
    pub gives: Gives,
    /// The items are kept here while the loop runs, if it takes them.
    pub home: u32,
    pub body: Step,
}

/// What a loop gives of each item.
#[derive(Clone, Copy, PartialEq)]
pub enum Gives {
    Itself,
    Copy,
    Borrow,
}

pub struct Next {
    pub name: u32,
    /// The function `next`, and where what it is called on lives.
    pub next: u32,
    pub home: u32,
    pub of: Step,
    pub body: Step,
    /// Is a `Some` only what is in it?
    pub is_bare: bool,
    pub at: At,
}

pub struct Call {
    pub function: u32,
    pub given: Box<[Step]>,
    pub at: At,
}

pub struct CallValue {
    pub fun: Step,
    pub given: Box<[Step]>,
    pub at: At,
}

pub struct NewFun {
    /// Its number in `Code::inside`.
    pub function: u32,
    /// What it takes along. `true` if it owns that, so that it needs a home.
    pub captured: Box<[(Step, bool)]>,
}

pub type Native = fn(&mut Machine, &Do) -> Result<Value, Out>;

pub struct Do {
    pub run: Native,
    pub given: Box<[Step]>,
    pub at: At,
    // What else it has to know, and not all of them need all of it.
    /// The form of what it works with, and of what a function gives that it got.
    pub form: FormId,
    pub made: FormId,
    /// The type of the whole number that it gives, and of the one that it gets.
    pub width: Width,
    pub from: Width,
    /// Is a `Some` only what is in it, of the Option that it gives or gets?
    pub is_bare: bool,
    /// Nobody reads the text of the error that it gives.
    pub is_quiet: bool,
    /// Does a function that looks at an item get a copy of it, and not a borrow?
    pub is_copied: bool,
    /// How the pairs end that it makes.
    pub ends: Ends,
}

/// What a pattern asks of a place.
pub enum Check {
    Tag(u32),
    Some,
    None,
    Text(Box<str>),
    /// So many items, or at least so many.
    Length(usize, bool),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Math {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    WrapAdd,
    WrapSub,
    WrapMul,
    Shl,
    WrapShl,
    Shr,
    Xor,
    And,
    Or,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Test {
    Same,
    Differ,
    Less,
    AtMost,
    More,
    AtLeast,
}

/// What a comparison compares, so that nothing has to look at the values for that.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Signed,
    Unsigned,
    /// Of 128 bits.
    Wide(Width),
    Real,
    Other,
}

/// The type of a whole number.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Width {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    Isize,
    Usize,
    I128,
    U128,
}
