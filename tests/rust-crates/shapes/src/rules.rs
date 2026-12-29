//! Types that keep a callback.

pub struct Rule<F> {
    name: String,
    fits: F,
}

impl<F: Fn(u32) -> bool> Rule<F> {
    pub fn new(name: &str, fits: F) -> Rule<F> {
        Rule { name: name.to_string(), fits }
    }
    /// `None` without a name.
    pub fn named(name: &str, fits: F) -> Option<Rule<F>> {
        (!name.is_empty()).then(|| Rule::new(name, fits))
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn first(&self, below: u32) -> Option<u32> {
        (0..below).find(|n| (self.fits)(*n))
    }
}

/// What it gives follows from its callback.
pub struct Cached<T, F> {
    made: Option<T>,
    make: F,
}

impl<T: Clone, F: FnMut() -> T> Cached<T, F> {
    pub fn new(make: F) -> Cached<T, F> {
        Cached { made: None, make }
    }
    pub fn get(&mut self) -> T {
        self.made.get_or_insert_with(&mut self.make).clone()
    }
}
