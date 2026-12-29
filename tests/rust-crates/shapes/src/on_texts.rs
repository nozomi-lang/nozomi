//! A trait for `&str` whose brackets say what goes over the characters, as in
//! `unicode-normalization`.

use std::str::Chars;

pub trait Louder<I: Iterator<Item = char>> {
    fn loud(self) -> Loud<I>;
    fn loud_words(self) -> usize;
}

pub struct Loud<I>(I);

impl<I: Iterator<Item = char>> Iterator for Loud<I> {
    type Item = char;
    fn next(&mut self) -> Option<char> {
        self.0.next().map(|c| c.to_ascii_uppercase())
    }
}

impl<'a> Louder<Chars<'a>> for &'a str {
    fn loud(self) -> Loud<Chars<'a>> {
        Loud(self.chars())
    }
    fn loud_words(self) -> usize {
        self.split(' ').filter(|w| w.chars().all(char::is_uppercase)).count()
    }
}

impl<I: Iterator<Item = char>> Louder<I> for I {
    fn loud(self) -> Loud<I> {
        Loud(self)
    }
    fn loud_words(self) -> usize {
        0
    }
}
