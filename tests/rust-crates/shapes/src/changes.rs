//! Texts, lists and Maps inside structs, and traits and functions that change them.

use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Page {
    pub title: String,
    pub lines: Vec<String>,
    pub counts: Vec<u32>,
    pub votes: HashMap<String, u32>,
    pub rows: Vec<Vec<String>>,
    pub note: Option<String>,
    pub pair: (String, u32),
    pub size: u32,
}

impl Page {
    fn new() -> Page {
        let texts = |all: &str| all.split(' ').map(String::from).collect::<Vec<_>>();
        Page {
            title: "t".into(),
            lines: texts("a b c d"),
            counts: vec![1, 2, 3, 4],
            votes: HashMap::from([("x".into(), 1)]),
            rows: vec![texts("a b c"), texts("d e")],
            note: Some("n".into()),
            pair: ("p".into(), 1),
            size: 7,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Book {
    pub first: Page,
    pub pages: Vec<Page>,
}

impl Book {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Book {
        Book { first: Page::new(), pages: vec![Page::new(), Page::new()] }
    }
    pub fn page(&mut self) -> &mut Page {
        &mut self.first
    }
    pub fn some_lines(&mut self) -> &mut [String] {
        &mut self.first.lines
    }
    pub fn all_lines(&mut self) -> &mut Vec<String> {
        &mut self.first.lines
    }
}

pub trait Turn {
    fn turn(&mut self);
    fn turn_by(&mut self, by: usize) -> usize;
}
impl<T> Turn for [T] {
    fn turn(&mut self) {
        self.reverse();
    }
    fn turn_by(&mut self, by: usize) -> usize {
        self.rotate_left(by % self.len());
        self.len()
    }
}

pub trait Twice {
    fn twice(&mut self);
}
impl Twice for String {
    fn twice(&mut self) {
        *self = self.repeat(2);
    }
}
impl<T: Clone> Twice for Vec<T> {
    fn twice(&mut self) {
        self.extend_from_within(..);
    }
}
impl Twice for HashMap<String, u32> {
    fn twice(&mut self) {
        self.values_mut().for_each(|n| *n *= 2);
    }
}
impl Twice for u32 {
    fn twice(&mut self) {
        *self *= 2;
    }
}

pub fn turn_texts(texts: &mut [String]) {
    texts.reverse();
}
pub fn turn_numbers(numbers: &mut [u32]) {
    numbers.reverse();
}
pub fn add_text(texts: &mut Vec<String>) {
    texts.push("new".into());
}
pub fn double_text(text: &mut String) {
    text.twice();
}
pub fn double_votes(votes: &mut HashMap<String, u32>) {
    votes.twice();
}
pub fn double_number(number: &mut u32) {
    number.twice();
}

impl Twice for Page {
    fn twice(&mut self) {
        self.title.twice();
    }
}
impl Twice for (String, u32) {
    fn twice(&mut self) {
        self.0.twice();
    }
}
impl Twice for Option<String> {
    fn twice(&mut self) {
        self.iter_mut().for_each(|text| text.twice());
    }
}
pub fn double_page(page: &mut Page) {
    page.twice();
}
pub fn double_pair(pair: &mut (String, u32)) {
    pair.twice();
}
pub fn double_note(note: &mut Option<String>) {
    note.twice();
}
