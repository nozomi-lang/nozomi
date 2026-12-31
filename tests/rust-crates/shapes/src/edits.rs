//! Functions that lend what they have to another function, which changes it.

use std::cell::{RefCell, RefMut};
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

fn words() -> Vec<String> {
    vec!["a".to_string(), "b".to_string()]
}

pub fn edit<T: Clone + Send>(mut x: T, change: impl FnOnce(&mut T)) -> T {
    change(&mut x);
    x
}
pub fn edit_text(change: Box<dyn Fn(&mut String) + Send>) -> String {
    let mut text = "a".to_string();
    change(&mut text);
    change(&mut text);
    text
}
pub fn edit_words(change: fn(&mut Vec<String>)) -> Vec<String> {
    let mut words = words();
    change(&mut words);
    words
}
pub fn edit_some(mut change: impl FnMut(&mut [String]) -> usize) -> (Vec<String>, usize) {
    let mut words = words();
    let count = change(&mut words[1..]);
    (words, count)
}
pub fn edit_numbers(change: impl Fn(&mut [u32; 3])) -> [u32; 3] {
    let mut all = [1, 2, 3];
    change(&mut all);
    all
}
pub fn edit_option(change: impl Fn(&mut Option<u32>, &mut Option<String>)) -> (Option<u32>, Option<String>) {
    let mut both = (Some(1), None);
    change(&mut both.0, &mut both.1);
    both
}
pub fn edit_pair(change: impl Fn(&mut (u32, String))) -> (u32, String) {
    let mut pair = (1, "a".to_string());
    change(&mut pair);
    pair
}
/// A part of what it gives is lent.
pub fn edit_each(change: impl Fn((usize, &mut String))) -> Vec<String> {
    let mut words = words();
    words.iter_mut().enumerate().for_each(change);
    words
}
pub fn edit_maybe(change: impl Fn(Option<&mut String>) -> bool) -> (String, bool) {
    let mut text = "a".to_string();
    let was = change(Some(&mut text)) && !change(None);
    (text, was)
}
pub fn edit_lists(change: impl Fn(&mut Vec<HashMap<String, Vec<u32>>>)) -> usize {
    let mut all = vec![HashMap::from([("a".to_string(), vec![1])])];
    change(&mut all);
    all.iter().flat_map(HashMap::values).map(Vec::len).sum()
}
pub fn edit_result(change: impl Fn(&mut Result<u32, String>)) -> Result<u32, String> {
    let mut found = Err("a".to_string());
    change(&mut found);
    found
}
pub fn edit_by_ref(change: &mut dyn FnMut(u32, &mut String)) -> String {
    let mut text = "a".to_string();
    change(1, &mut text);
    change(2, &mut text);
    text
}
pub fn edit_number_list(change: impl Fn(&mut Vec<u32>)) -> Vec<u32> {
    let mut all = vec![3, 1, 2];
    change(&mut all);
    all
}
pub fn edit_number_part(change: impl Fn(&mut [u32])) -> Vec<u32> {
    let mut all = vec![3, 1, 2];
    change(&mut all[1..]);
    all
}
pub fn edit_maybe_number(change: impl Fn(&mut Option<u32>)) -> Option<u32> {
    let mut number = None;
    change(&mut number);
    number
}
pub fn edit_groups(change: impl Fn(&mut [Vec<String>])) -> Vec<Vec<String>> {
    let mut groups = vec![vec!["b".to_string(), "a".to_string()], words()];
    change(&mut groups);
    groups
}
pub fn edit_guarded(change: impl Fn(MutexGuard<Vec<String>>)) -> Vec<String> {
    let all = Mutex::new(words());
    change(all.lock().unwrap());
    all.into_inner().unwrap()
}
pub fn edit_behind_guard(change: impl Fn(&mut MutexGuard<Vec<String>>)) -> Vec<String> {
    let all = Mutex::new(words());
    change(&mut all.lock().unwrap());
    all.into_inner().unwrap()
}
pub fn edit_in_cell(change: impl Fn(RefMut<Vec<String>>)) -> Vec<String> {
    let all = RefCell::new(words());
    change(all.borrow_mut());
    all.into_inner()
}
pub fn edit_locked(change: impl Fn(&Mutex<Vec<String>>)) -> Vec<String> {
    let all = Mutex::new(words());
    change(&all);
    all.into_inner().unwrap()
}
/// Each part goes to a thread of its own.
pub fn edit_on_threads<T: Send>(all: &mut [T], change: impl Fn(&mut T) + Sync) {
    std::thread::scope(|scope| {
        for x in all {
            scope.spawn(|| change(x));
        }
    });
}

static DROPPED: AtomicUsize = AtomicUsize::new(0);

/// It counts how often one is dropped.
#[derive(Clone, Debug)]
pub struct Dropped {
    pub number: usize,
}
impl Drop for Dropped {
    fn drop(&mut self) {
        DROPPED.fetch_add(1, Ordering::SeqCst);
    }
}
pub fn count_drops(change: impl Fn(&mut Vec<Dropped>)) -> usize {
    let mut all: Vec<Dropped> = (0..10).map(|number| Dropped { number }).collect();
    change(&mut all);
    drop(all);
    DROPPED.load(Ordering::SeqCst)
}

/// It changes the list after the call that made it, and once more at its end.
pub struct Adding<'a>(&'a mut Vec<String>);
pub fn adding(all: &mut Vec<String>) -> Adding<'_> {
    Adding(all)
}
impl Adding<'_> {
    pub fn add(self, text: &str) -> Self {
        self.0.push(text.to_string());
        self
    }
    pub fn count(&self) -> usize {
        self.0.len()
    }
}
impl Drop for Adding<'_> {
    fn drop(&mut self) {
        self.0.push("end".to_string());
    }
}
pub fn first_peg(pegs: &mut Vec<Peg>) -> &mut Peg {
    &mut pegs[0]
}
pub fn from_second(numbers: &mut Vec<u32>) -> &mut [u32] {
    &mut numbers[1..]
}

/// It keeps the function.
pub struct Editor(Box<dyn FnMut(&mut String) + Send>);
impl Editor {
    pub fn new(change: impl FnMut(&mut String) + Send + 'static) -> Editor {
        Editor(Box::new(change))
    }
    pub fn edit(&mut self, text: &str) -> String {
        let mut text = text.to_string();
        (self.0)(&mut text);
        text
    }
}
pub async fn edit_later(change: impl AsyncFn(&mut String)) -> String {
    let mut text = "a".to_string();
    change(&mut text).await;
    text
}

/// What it lends holds borrows.
pub fn with_parts(change: impl Fn(&mut Vec<&str>) -> usize) -> (usize, usize) {
    let mut parts = vec!["a", "b"];
    let count = change(&mut parts);
    (count, parts.len())
}
/// It could call that on another thread.
pub async fn with_future<F, Fut>(change: F) -> usize
where
    F: Fn(&'static mut String) -> Fut + Send,
    Fut: Future<Output = usize> + Send,
{
    change(Box::leak(Box::default())).await
}

/// It can't be copied.
#[derive(Debug)]
pub struct Peg {
    pub number: u32,
}
impl Peg {
    pub fn new(number: u32) -> Peg {
        Peg { number }
    }
    pub fn double(&mut self) {
        self.number *= 2;
    }
}
pub fn with_pegs(change: impl Fn(&mut [Peg])) -> u32 {
    let mut pegs = [Peg { number: 1 }];
    change(&mut pegs);
    pegs[0].number
}

/// Never done: only somebody who stops it goes on.
pub async fn edit_forever(words: &mut Vec<String>) {
    words.push("begun".to_string());
    std::future::pending::<()>().await;
    words.clear();
}
pub async fn edit_part_forever<T: Edited>(all: &mut [T]) {
    all.iter_mut().for_each(T::edit);
    std::future::pending::<()>().await;
}
pub async fn edit_one_forever<T: Edited>(x: &mut T) {
    x.edit();
    std::future::pending::<()>().await;
}

pub trait Edited {
    fn edit(&mut self);
}
impl Edited for String {
    fn edit(&mut self) {
        self.push('!');
    }
}
impl<T: Clone> Edited for Vec<T> {
    fn edit(&mut self) {
        self.push(self[0].clone());
    }
}
impl<T: Edited> Edited for Option<T> {
    fn edit(&mut self) {
        self.iter_mut().for_each(T::edit);
    }
}
impl<A, B: Edited> Edited for (A, B) {
    fn edit(&mut self) {
        self.1.edit();
    }
}
pub fn edit_one<T: Edited>(x: &mut T) {
    x.edit();
}
pub fn edit_impl(x: &mut impl Edited) {
    x.edit();
}
pub fn put_copy<T: Clone>(x: &mut T, other: &T) {
    *x = other.clone();
}
pub fn reset<T: Default>(x: &mut T) {
    *x = T::default();
}
pub fn swap_copies<T: Clone>(a: &mut T, b: &mut T) {
    std::mem::swap(a, b);
}
pub fn turn<T: Clone>(all: &mut [T]) {
    all.reverse();
}
pub fn double_first<T: Clone>(all: &mut Vec<T>) {
    all.push(all[0].clone());
}
pub fn add_to<E: Extend<String>>(all: &mut E) {
    all.extend(["added".to_string()]);
}
pub fn turn_array(all: &mut [u32; 3]) {
    all.reverse();
}
pub fn go_into(path: &mut std::path::PathBuf) {
    path.push("inside");
}
pub fn shout(text: &mut str) {
    text.make_ascii_uppercase();
}
pub fn edit_if_there(text: Option<&mut String>) {
    text.into_iter().for_each(|text| text.push('!'));
}
