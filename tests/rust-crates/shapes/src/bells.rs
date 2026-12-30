//! Types with something in a private field that decides what their end does.

/// Its functions go away with it, and one of them could do something then.
#[derive(Default)]
pub struct Bell<'a>(Vec<Box<dyn FnMut(&str) -> usize + 'a>>);
impl<'a> Bell<'a> {
    pub fn new() -> Bell<'a> {
        Bell(Vec::new())
    }
    pub fn on(&mut self, f: impl FnMut(&str) -> usize + 'a) {
        self.0.push(Box::new(f));
    }
    pub fn watch(&mut self, spot: &'a Spot) {
        self.on(|text| text.len() + spot.0);
    }
    pub fn watch_shed(&mut self, shed: &'a Shed) {
        self.on(|text| text.len() + shed.0.len());
    }
    /// The function gets exactly this bell, so it can put something in it.
    pub fn edit(&mut self, f: impl FnOnce(&mut Bell<'a>)) {
        f(self);
    }
    pub fn ring(&mut self, text: &str) -> usize {
        self.0.iter_mut().map(|f| f(text)).sum()
    }
}

#[derive(Clone, Copy)]
pub struct Spot(usize);
impl Spot {
    pub fn new(at: usize) -> Spot {
        Spot(at)
    }
}

pub struct Shed(Vec<String>);
impl Shed {
    pub fn new(names: Vec<String>) -> Shed {
        Shed(names)
    }
}

/// Has an end of its own, whatever is in it.
pub struct Hold<T>(Option<T>);
impl<T> Hold<T> {
    pub fn empty() -> Hold<T> {
        Hold(None)
    }
    pub fn set(&mut self, value: T) {
        self.0 = Some(value);
    }
    pub fn is_full(&self) -> bool {
        self.0.is_some()
    }
}
impl<T> Drop for Hold<T> {
    fn drop(&mut self) {}
}

/// Has none, so only what is in it matters.
pub struct Loose<T>(Option<T>);
impl<T> Loose<T> {
    pub fn empty() -> Loose<T> {
        Loose(None)
    }
    pub fn set(&mut self, value: T) {
        self.0 = Some(value);
    }
    pub fn is_full(&self) -> bool {
        self.0.is_some()
    }
}

pub trait Voice {
    fn volume(&self) -> usize;
}
struct Talker<'a>(&'a str);
impl Voice for Talker<'_> {
    fn volume(&self) -> usize {
        self.0.len()
    }
}
pub fn voice<'a>(name: &'a str) -> Box<dyn Voice + 'a> {
    Box::new(Talker(name))
}
