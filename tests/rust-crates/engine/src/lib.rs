//! Traits that a program implements itself, and functions that use its values.

use std::error::Error;
use std::collections::HashMap;
use std::fmt::{Debug, Display};
use std::io;
use std::path::{Path, PathBuf};

/// Something that changes in each step.
pub trait System {
    fn step(&mut self, dt: f32);
    fn name(&self) -> &str;

    fn is_done(&self) -> bool {
        false
    }

    fn label(&self) -> String {
        format!("<{}>", self.name())
    }

    /// The last thing it says.
    fn finish(self) -> String
    where
        Self: Sized;
}

pub fn run<S: System>(mut system: S, steps: u32) -> String {
    for _ in 0..steps {
        if system.is_done() {
            break;
        }

        system.step(0.5);
    }

    let label = system.label();
    format!("{label} {}", system.finish())
}

/// A part of a text, as a regex `Match` lends it.
pub fn first_word(text: &str) -> &str {
    text.split(' ').next().unwrap_or("")
}

/// Text, lists and values of this crate go in and out.
pub trait Handler {
    fn handle(&mut self, title: &str, words: &[String], sizes: &[u32], at: Option<Point>) -> Vec<String>;
    fn write(&self, out: &mut String);
    fn moved(&self, by: &Point) -> Point;
    fn parse(&self, text: &str) -> Result<u32, Box<dyn Error>>;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

pub fn handle_all<H: Handler>(handler: &mut H) -> Vec<String> {
    let words = ["one".to_string(), "two".to_string()];
    let mut all = handler.handle("title", &words, &[1, 2, 3], Some(Point { x: 1, y: 2 }));
    all.extend(handler.handle("", &[], &[], None));
    let mut out = "out:".to_string();
    handler.write(&mut out);
    all.push(out);
    all.push(format!("{:?}", handler.moved(&Point { x: 3, y: 4 })));

    for text in ["42", "x"] {
        all.push(match handler.parse(text) {
            Ok(n) => format!("got {n}"),
            Err(e) => format!("failed: {e}"),
        });
    }

    all
}

/// A trait that says what it gives.
pub trait Source {
    type Item;
    fn pull(&mut self) -> Option<Self::Item>;
    fn put_back(&mut self, item: Self::Item);
}

pub fn drain<S: Source>(mut source: S) -> Vec<S::Item> {
    let mut all = Vec::new();

    if let Some(first) = source.pull() {
        source.put_back(first);
    }

    while let Some(item) = source.pull() {
        all.push(item);
    }

    all
}

/// Two values of the same type.
pub trait Mix: Clone + PartialEq + Debug {
    fn mix(&self, other: &Self) -> Self;
    fn new(level: u32) -> Self;
}

pub fn mixed<M: Mix>(a: M) -> (M, bool) {
    let b = M::new(3);
    let both = a.mix(&b);
    let is_same = both == a.clone();
    (both, is_same)
}

/// It needs another trait of this crate.
pub trait Named {
    fn title(&self) -> String;
}

pub trait Shown: Named {
    fn shown(&self) -> String {
        format!("[{}]", self.title())
    }
}

pub fn show<S: Shown>(shown: &S) -> String {
    shown.shown()
}

/// It keeps what it is given.
#[derive(Default)]
pub struct World {
    systems: Vec<Box<dyn Update>>,
}

pub trait Update: Send + Sync + 'static {
    fn update(&mut self, tick: u64) -> u64;
}

impl World {
    pub fn new() -> World {
        World::default()
    }

    pub fn add(&mut self, system: Box<dyn Update>) {
        self.systems.push(system);
    }

    pub fn add_plain<U: Update>(&mut self, system: U) {
        self.systems.push(Box::new(system));
    }

    pub fn tick(&mut self, tick: u64) -> Vec<u64> {
        self.systems.iter_mut().map(|s| s.update(tick)).collect()
    }
}

#[derive(Debug)]
pub struct Mark {
    text: String,
}

impl Mark {
    pub fn new(text: &str) -> Mark {
        Mark { text: text.into() }
    }
}

/// It calls what it was given later.
#[derive(Default)]
pub struct Game {
    frame: u64,
    on_frame: Vec<Box<dyn FnMut(u64) -> bool>>,
    on_text: Vec<Box<dyn Fn(&str) -> String + Send + Sync>>,
    at_end: Option<Box<dyn FnOnce(&mut Point) -> Vec<String> + Send>>,
}

impl Game {
    pub fn new() -> Game {
        Game::default()
    }

    /// Until it gives `false`.
    pub fn on_frame(&mut self, f: impl FnMut(u64) -> bool + 'static) {
        self.on_frame.push(Box::new(f));
    }

    pub fn on_text<F>(&mut self, f: F)
    where
        F: Fn(&str) -> String + Send + Sync + 'static,
    {
        self.on_text.push(Box::new(f));
    }

    pub fn at_end(&mut self, f: Box<dyn FnOnce(&mut Point) -> Vec<String> + Send>) {
        self.at_end = Some(f);
    }

    pub fn run(&mut self, frames: u64) -> usize {
        for _ in 0..frames {
            self.frame += 1;
            let frame = self.frame;
            self.on_frame.retain_mut(|f| f(frame));
        }

        self.on_frame.len()
    }

    /// Each one on a thread of its own.
    pub fn say(&self, text: &str) -> Vec<String> {
        std::thread::scope(|s| {
            let all: Vec<_> = self.on_text.iter().map(|f| s.spawn(move || f(text))).collect();
            all.into_iter().map(|t| t.join().unwrap()).collect()
        })
    }

    pub fn end(self) -> Vec<String> {
        let mut at = Point { x: 1, y: 2 };
        let end = self.at_end.map(|f| std::thread::spawn(move || (f(&mut at), at)).join().unwrap());
        end.map(|(mut all, at)| {
            all.push(format!("{at:?}"));
            all
        })
        .unwrap_or_default()
    }
}

/// What it is given to change, and what it gives a borrow of.
pub trait Store {
    fn add_to(&mut self, all: &mut Vec<String>, count: &mut u32, at: &mut Point);
    fn mark(&self) -> Option<&Mark>;
    fn all(&self) -> &[Point];
    fn pick<'a>(&self, name: &str, from: &'a str) -> &'a str;
    fn point(&mut self) -> &mut Point;
    fn home(&self) -> PathBuf;
    fn is_in(&self, folder: &Path, ages: &HashMap<String, u32>) -> bool;
    fn load(&mut self, name: String) -> io::Result<usize>;
    fn told(&self, by: &dyn Named) -> String;
}

struct Boss;

impl Named for Boss {
    fn title(&self) -> String {
        "boss".into()
    }
}

pub fn use_store<S: Store>(store: &mut S) -> Vec<String> {
    let mut all = vec!["start".to_string()];
    let (mut count, mut at) = (1, Point { x: 0, y: 0 });
    store.add_to(&mut all, &mut count, &mut at);
    let ages = HashMap::from([("ann".to_string(), 30)]);
    all.push(format!("{count} {at:?} {:?} {:?}", store.mark(), store.all()));
    let from = "a long text".to_string();
    all.push(store.pick("long", &from).to_string());
    store.point().x += 10;
    all.push(format!("{:?} {}", store.all(), store.home().display()));
    all.push(format!("{} {}", store.is_in(Path::new("/tmp"), &ages), store.told(&Boss)));

    for name in ["file", ""] {
        all.push(match store.load(name.into()) {
            Ok(n) => format!("{n} read"),
            Err(e) => format!("{:?} {e}", e.kind()),
        });
    }

    all
}

/// What `T` is without an answer, as in winit's `ApplicationHandler`.
pub trait Listen<T: 'static = u32> {
    fn heard(&mut self, what: T);
    fn last(&self) -> Option<T>;
}

pub fn tell<T: 'static, L: Listen<T>>(to: &mut L, all: Vec<T>) -> Option<T> {
    all.into_iter().for_each(|x| to.heard(x));
    to.last()
}

pub fn shout<T: Display>(value: T) -> String {
    value.to_string().to_uppercase()
}

pub fn look<T: Debug>(value: &T) -> String {
    format!("{value:?}")
}

pub fn failed<E: Error + Send + Sync + 'static>(error: E) -> String {
    let error: Box<dyn Error + Send + Sync> = Box::new(error);
    format!("{error} / {error:?} / {}", error.source().is_none())
}

pub fn causes(error: &dyn Error) -> String {
    format!("{error} {}", error.source().is_none())
}

pub fn total(numbers: impl Iterator<Item = u32>) -> u32 {
    numbers.sum()
}

/// It needs a trait of Rust's library that Nozomi has too.
pub trait Steps: Iterator<Item = u32> + Clone {
    fn stride(&self) -> usize;
}

pub fn strided<S: Steps>(steps: S) -> u32 {
    steps.clone().step_by(steps.stride()).sum()
}

/// A borrow of what Nozomi copies.
pub trait Center {
    fn center(&self) -> Option<&Point>;
}

/// What can't be implemented yet.
pub trait Visit {
    fn visit<T: Display>(&self, value: T) -> String;
}

pub trait Convert<T> {
    fn convert(&self) -> T;
}

/// # Safety
/// Nothing may go wrong.
pub unsafe trait Raw {
    fn raw(&self) -> u32;
}

pub trait Constant {
    const SIZE: usize;
    fn size(&self) -> usize {
        Self::SIZE
    }
}

pub trait Fresh: Default {
    fn size(&self) -> u32;
}
pub fn fresh<T: Fresh>(like: &T) -> u32 {
    T::default().size() + like.size()
}

pub trait Endless {
    fn go(&self) -> !;
}
