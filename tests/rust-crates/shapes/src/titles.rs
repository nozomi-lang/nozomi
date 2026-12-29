//! A value that keeps the texts it gets, and is taken apart after them.

pub struct Page<'a> {
    parts: Vec<Box<dyn Fn() -> &'a str + 'a>>,
}

impl<'a> Page<'a> {
    pub fn new() -> Page<'a> {
        Page { parts: vec![] }
    }
    pub fn title(&mut self, title: Option<&'a str>) -> &mut Self {
        self.parts.extend(title.map(|t| Box::new(move || t) as Box<dyn Fn() -> &'a str + 'a>));
        self
    }
    pub fn show(&self) -> String {
        self.parts.iter().map(|part| part()).collect::<Vec<_>>().join(", ")
    }
}
