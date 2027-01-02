//! What a value with a trait gives is in the brackets of the trait, as in the `impl Stream<Item = T>`
//! and the `BoxStream<T>` of `futures`.

pub trait Source {
    type Item;

    fn take_one(&mut self) -> Option<Self::Item>;
}

pub trait SourceExt: Source {
    fn first(&mut self) -> Option<Self::Item> {
        self.take_one()
    }
}

impl<S: Source + ?Sized> SourceExt for S {}

impl<S: Source + ?Sized> Source for Box<S> {
    type Item = S::Item;

    fn take_one(&mut self) -> Option<S::Item> {
        (**self).take_one()
    }
}

/// For one that gives a `Result`, as `TryStream` is.
pub trait TrySource: Source {
    type Good;
    type Bad;

    fn take_good(&mut self) -> Result<Option<Self::Good>, Self::Bad>;
}

impl<S: Source<Item = Result<T, E>> + ?Sized, T, E> TrySource for S {
    type Good = T;
    type Bad = E;

    fn take_good(&mut self) -> Result<Option<T>, E> {
        self.take_one().transpose()
    }
}

pub trait TrySourceExt: TrySource {
    fn good(&mut self) -> Result<Option<Self::Good>, Self::Bad> {
        self.take_good()
    }
}

impl<S: TrySource + ?Sized> TrySourceExt for S {}

struct Down(u8);

impl Source for Down {
    type Item = Result<String, String>;

    fn take_one(&mut self) -> Option<Self::Item> {
        self.0 = self.0.checked_sub(1)?;
        Some(if self.0 == 0 { Err("empty".into()) } else { Ok(format!("cup {}", self.0)) })
    }
}

pub type BoxSource<'a, T> = Box<dyn Source<Item = T> + Send + 'a>;

pub fn plain(n: u8) -> impl Source<Item = Result<String, String>> {
    Down(n)
}

pub fn boxed(n: u8) -> BoxSource<'static, Result<String, String>> {
    Box::new(Down(n))
}

/// Some bytes, which lead to a `[u8]`.
pub struct Part(Vec<u8>);

impl std::ops::Deref for Part {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

struct Parts(u8);

impl Source for Parts {
    type Item = Result<Part, String>;

    fn take_one(&mut self) -> Option<Self::Item> {
        self.0 = self.0.checked_sub(1)?;
        Some(Ok(Part(vec![b'a'; self.0.into()])))
    }
}

pub fn parts(n: u8) -> impl Source<Item = Result<Part, String>> {
    Parts(n)
}

pub fn weigh(bytes: &[u8]) -> usize {
    bytes.len()
}
