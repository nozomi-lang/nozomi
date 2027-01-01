//! Functions with any number of parameters, as the filters of `minijinja` are, and a list that is
//! filled through a value that lends it.

pub trait Part: Sized {
    fn read(text: &str) -> Option<Self>;
}
impl Part for f64 {
    fn read(text: &str) -> Option<f64> {
        text.parse().ok()
    }
}
impl Part for u32 {
    fn read(text: &str) -> Option<u32> {
        text.parse().ok()
    }
}
impl Part for String {
    fn read(text: &str) -> Option<String> {
        Some(text.to_string())
    }
}

pub trait Given {
    fn text(self) -> String;
}
impl Given for String {
    fn text(self) -> String {
        self
    }
}
impl Given for u32 {
    fn text(self) -> String {
        self.to_string()
    }
}

pub trait Plugin<Gives, Parts>: 'static {
    fn run(&self, parts: &[&str]) -> Option<String>;
}

macro_rules! plugins {
    ($($name:ident)*) => {
        impl<F, Gives, $($name),*> Plugin<Gives, ($($name,)*)> for F
        where
            F: Fn($($name),*) -> Gives + 'static,
            Gives: Given,
            $($name: Part,)*
        {
            #[allow(unused, non_snake_case)]
            fn run(&self, parts: &[&str]) -> Option<String> {
                let mut parts = parts.iter();
                $(let $name = $name::read(parts.next()?)?;)*
                Some(self($($name),*).text())
            }
        }
    };
}
plugins! {}
plugins! { A }
plugins! { A B }
plugins! { A B C }

#[derive(Default)]
pub struct Plugins {
    all: Vec<(String, Box<dyn Fn(&[&str]) -> Option<String>>)>,
}
impl Plugins {
    pub fn add<F, Gives, Parts>(&mut self, name: &str, plugin: F)
    where
        F: Plugin<Gives, Parts>,
        Gives: Given,
    {
        self.all.push((name.to_string(), Box::new(move |parts| plugin.run(parts))));
    }
    pub fn run(&self, name: &str, parts: &[&str]) -> Option<String> {
        self.all.iter().find(|p| p.0 == name)?.1(parts)
    }
}

pub struct Form {
    pairs: Vec<String>,
}
impl Form {
    pub fn new() -> Form {
        Form { pairs: Vec::new() }
    }
    pub fn text(&self) -> String {
        self.pairs.join("&")
    }
    pub fn pairs_mut(&mut self) -> Pairs<'_> {
        Pairs { form: self }
    }
}

pub struct Pairs<'a> {
    form: &'a mut Form,
}
impl Pairs<'_> {
    pub fn add(&mut self, name: &str, value: &str) -> &mut Self {
        self.form.pairs.push(format!("{name}={value}"));
        self
    }
}
impl Drop for Pairs<'_> {
    fn drop(&mut self) {
        self.form.pairs.push("end".into());
    }
}
