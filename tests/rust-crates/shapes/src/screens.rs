//! Types with a default that a function changes to what it gets.

/// Another name for a function, as `zip` has one.
pub trait Keeps: Fn(&str) -> bool {}
impl<F: Fn(&str) -> bool> Keeps for F {}

pub struct Screen<F = fn(&str) -> bool> {
    keeps: Option<F>,
}

impl Screen {
    pub fn open() -> Self {
        Screen { keeps: None }
    }
}

impl<F> Screen<F> {
    pub fn with_keeps<G: Keeps>(self, keeps: G) -> Screen<G> {
        Screen { keeps: Some(keeps) }
    }

    pub fn with_test<G: Fn(&str) -> bool>(self, keeps: G) -> Screen<G> {
        Screen { keeps: Some(keeps) }
    }
}

impl<F: Fn(&str) -> bool> Screen<F> {
    pub fn lets(&self, text: &str) -> bool {
        self.keeps.as_ref().is_none_or(|keeps| keeps(text))
    }
}

pub trait Ink {
    fn ink(&self) -> String;
}

pub struct Black;
impl Ink for Black {
    fn ink(&self) -> String {
        "black".into()
    }
}

pub struct Red;
impl Ink for Red {
    fn ink(&self) -> String {
        "red".into()
    }
}

pub struct Pen<I = Black> {
    ink: I,
}

impl Pen {
    pub fn usual() -> Self {
        Pen { ink: Black }
    }
}

impl<I> Pen<I> {
    pub fn with_ink<J: Ink>(self, ink: J) -> Pen<J> {
        Pen { ink }
    }
}

impl<I: Ink> Pen<I> {
    pub fn draws(&self) -> String {
        self.ink.ink()
    }
}

/// Rust takes no function here that has something from outside.
pub fn count_if(texts: &[&str], keeps: fn(&str) -> bool) -> usize {
    texts.iter().filter(|text| keeps(text)).count()
}

pub struct Rule {
    pub name: &'static str,
    pub test: fn(i32) -> bool,
}

impl Rule {
    pub fn new(name: &'static str, test: fn(i32) -> bool) -> Rule {
        Rule { name, test }
    }

    pub fn holds(&self, number: i32) -> bool {
        (self.test)(number)
    }

    pub fn set_test(&mut self, test: fn(i32) -> bool) {
        self.test = test;
    }
}

pub fn first_rule(rules: &[fn(i32) -> bool], number: i32) -> Option<usize> {
    rules.iter().position(|rule| rule(number))
}

pub fn maybe(test: Option<fn(i32) -> bool>, number: i32) -> bool {
    test.is_none_or(|test| test(number))
}

pub fn maybe_any<F: Fn(i32) -> bool>(test: Option<F>, number: i32) -> bool {
    test.is_none_or(|test| test(number))
}

pub fn maybe_boxed(test: Option<Box<dyn Fn(i32) -> bool>>, number: i32) -> bool {
    test.is_none_or(|test| test(number))
}

pub fn all_boxed(tests: Vec<Box<dyn Fn(i32) -> bool>>, number: i32) -> bool {
    tests.iter().all(|test| test(number))
}

pub fn all_any<F: Fn(i32) -> bool>(tests: &[F], number: i32) -> bool {
    tests.iter().all(|test| test(number))
}
