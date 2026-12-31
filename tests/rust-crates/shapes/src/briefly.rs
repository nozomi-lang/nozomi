//! Functions that lend something only as long as another function runs.

#[derive(Clone, Debug)]
pub struct Page {
    pub number: u32,
    pub title: String,
}

pub fn with_titles<R>(f: impl FnOnce(&mut Vec<String>) -> R) -> R {
    f(&mut vec!["first".into(), "last".into()])
}
pub fn with_numbers<R>(f: impl FnOnce(&mut Vec<u32>) -> R) -> R {
    f(&mut vec![1, 2])
}
pub fn with_text<R>(f: impl FnOnce(&mut String) -> R) -> R {
    f(&mut " text ".into())
}
pub fn with_page<R>(f: impl FnOnce(&Page) -> R) -> R {
    f(&Page { number: 4, title: "four".into() })
}
/// The pages stay, so what `f` gives can lead to them.
pub fn of_pages<'a, R>(pages: &'a [Page], f: impl Fn(&'a Page) -> R) -> Vec<R> {
    pages.iter().map(f).collect()
}
pub fn pages() -> Vec<Page> {
    vec![Page { number: 1, title: "one".into() }, Page { number: 2, title: "two".into() }]
}
