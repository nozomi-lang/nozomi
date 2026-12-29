//! Functions that take any iterator.

/// Only the first ones, so the iterator needs no end.
pub fn first_of(count: usize, numbers: impl Iterator<Item = u32>) -> Vec<u32> {
    numbers.take(count).collect()
}

pub fn joined<I>(words: I, end: &str) -> String
where
    I: IntoIterator<Item = String>,
{
    words.into_iter().take_while(|word| word != end).collect::<Vec<_>>().join(" ")
}

/// The iterator is still used after the call.
pub fn odd(numbers: impl Iterator<Item = u32>) -> impl Iterator<Item = u32> {
    numbers.filter(|n| n % 2 == 1)
}

pub fn sum_elsewhere(numbers: impl Iterator<Item = u32> + Send + 'static) -> u32 {
    std::thread::spawn(move || numbers.sum()).join().unwrap()
}

/// This needs more than the next item.
pub fn from_the_end(numbers: impl DoubleEndedIterator<Item = u32>) -> Vec<u32> {
    numbers.rev().collect()
}

pub fn in_both(a: impl IntoIterator<Item = u32>, b: impl IntoIterator<Item = u32>) -> Vec<u32> {
    a.into_iter().zip(b).filter(|(a, b)| a == b).map(|(a, _)| a).collect()
}

#[derive(Debug, Default)]
pub struct Tally {
    pub counts: Vec<(String, u32)>,
}
impl Tally {
    pub fn new() -> Tally {
        Tally::default()
    }
    pub fn add_all(&mut self, items: impl IntoIterator<Item = (String, u32)>) -> usize {
        let before = self.counts.len();
        self.counts.extend(items);
        self.counts.len() - before
    }
}
