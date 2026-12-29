//! Structs with const generic defaults (like `bumpalo::Bump<const MIN_ALIGN: usize = 1>`).

pub struct Arena<const ALIGN: usize = 1> {
    prefix: String,
}

impl Arena<1> {
    pub fn new() -> Self {
        Self { prefix: String::from("a1:") }
    }
    pub fn alloc_str(&self, text: &str) -> String {
        format!("{}{text}", self.prefix)
    }
}

impl Default for Arena<1> {
    fn default() -> Self {
        Self::new()
    }
}
