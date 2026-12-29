//! A Rust method returning `&mut str` (like `bumpalo::Bump::alloc_str`).

pub struct Holder {
    text: String,
}

impl Holder {
    pub fn new() -> Self {
        Self { text: String::new() }
    }

    pub fn alloc_str(&mut self, src: &str) -> &mut str {
        self.text = src.to_string();
        self.text.as_mut_str()
    }
}

impl Default for Holder {
    fn default() -> Self {
        Self::new()
    }
}

pub fn len_of(s: &str) -> usize {
    s.len()
}
