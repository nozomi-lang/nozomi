//! What an `impl Trait` has in it before edition 2024: the types, but no lifetime.

pub trait Labelled {
    fn label(&self) -> String;
}

impl Labelled for String {
    fn label(&self) -> String {
        self.clone()
    }
}

impl Labelled for &str {
    fn label(&self) -> String {
        self.to_string()
    }
}

/// This can have what the item is made of.
pub fn relabelled(item: &impl Labelled) -> impl Labelled {
    format!("<{}>", item.label())
}

/// This has nothing of the text.
pub fn framed(text: &str) -> impl Labelled {
    format!("[{text}]")
}
