//! An older version of the same crate, which another part of `shapes` still uses.

#[derive(Debug, Clone)]
pub struct Pack {
    pub label: String,
}
impl Pack {
    pub fn named(label: &str) -> Pack {
        Pack { label: label.into() }
    }
    pub fn count(&self) -> String {
        format!("only {}", self.label)
    }
}
