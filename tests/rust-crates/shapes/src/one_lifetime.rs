//! Results that say the one lifetime for which they last. What else a function gets is free again.

pub fn shared<'a>(text: &'a str, other: &str) -> impl Iterator<Item = char> + 'a {
    let other: Vec<char> = other.chars().collect();
    text.chars().filter(move |c| other.contains(c))
}

/// The `N` can't be in the result.
pub fn without_any<'a, N: AsRef<str>>(text: &'a str, others: &[N], more: impl AsRef<str>) -> impl Iterator<Item = char> + 'a {
    let others: String = others.iter().map(|o| o.as_ref()).chain([more.as_ref()]).collect();
    text.chars().filter(move |c| !others.contains(*c))
}

/// Here the `N` can be in there.
pub fn all_of<'a, N: AsRef<str> + 'a>(text: &'a str, others: Vec<N>) -> impl Iterator<Item = usize> + 'a {
    others.into_iter().map(move |o| o.as_ref().len() + text.len())
}

pub struct Page {
    pub text: String,
}

impl Page {
    /// Lasts as long as the page.
    pub fn without(&self, letters: &str) -> impl Iterator<Item = char> + '_ {
        let letters = letters.to_string();
        self.text.chars().filter(move |c| !letters.contains(*c))
    }

    /// Lasts as long as the numbers.
    pub fn longer<'n>(&self, sizes: &'n [usize]) -> impl Iterator<Item = &'n usize> + 'n {
        let size = self.text.len();
        sizes.iter().filter(move |n| **n > size)
    }
}
