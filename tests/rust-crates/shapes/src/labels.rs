//! Values that may have a text, and that are only lent.

pub struct Label {
    text: Option<String>,
    parts: Vec<Label>,
}

impl Label {
    pub fn new(text: &str) -> Label {
        Label { text: Some(text.to_string()), parts: Vec::new() }
    }
    pub fn of(parts: Vec<Label>) -> Label {
        Label { text: None, parts }
    }
    pub fn as_str(&self) -> Option<&str> {
        self.text.as_deref()
    }
    pub fn name(&self) -> &str {
        self.as_str().unwrap_or("no name")
    }
    pub fn first(&self) -> Option<&Label> {
        self.parts.first()
    }
    pub fn parts(&self) -> Option<&Vec<Label>> {
        Some(&self.parts).filter(|parts| !parts.is_empty())
    }
}
