//! Types with a default that only private fields have, and that programs change.

/// As `geo_types::Polygon` is.
#[derive(Clone, Debug)]
pub struct Field<T = f64> {
    sides: Vec<T>,
}

impl<T: Copy + std::iter::Sum> Field<T> {
    pub fn new(sides: Vec<T>) -> Self {
        Field { sides }
    }

    pub fn empty() -> Self {
        Field { sides: vec![] }
    }

    pub fn around(&self) -> T {
        self.sides.iter().copied().sum()
    }
}

/// As `geo::ConvexHull` is.
pub trait Hull {
    type Number;

    fn hull(&self) -> Field<Self::Number>;
}

impl<T: Copy> Hull for Vec<T> {
    type Number = T;

    fn hull(&self) -> Field<T> {
        Field { sides: self.clone() }
    }
}

pub trait Cut {
    fn cut(&self, text: &str) -> Vec<String>;
}

impl Cut for Box<dyn Cut> {
    fn cut(&self, text: &str) -> Vec<String> {
        (**self).cut(text)
    }
}

/// As the `TextAnalyzerBuilder` of `tantivy` is.
pub struct Chain<T = Box<dyn Cut>> {
    first: T,
}

impl<T: Cut + 'static> Chain<T> {
    pub fn then<S: Step>(self, step: S) -> Chain<S::Made<T>> {
        Chain { first: step.after(self.first) }
    }

    pub fn boxed(self) -> Chain {
        Chain { first: Box::new(self.first) }
    }

    pub fn cut(&self, text: &str) -> Vec<String> {
        self.first.cut(text)
    }
}

pub fn chain<T: Cut>(first: T) -> Chain<T> {
    Chain { first }
}

pub trait Step {
    type Made<T: Cut>: Cut;

    fn after<T: Cut>(self, first: T) -> Self::Made<T>;
}

pub struct Spaces;

impl Cut for Spaces {
    fn cut(&self, text: &str) -> Vec<String> {
        text.split(' ').map(|word| word.to_string()).collect()
    }
}

pub struct Louder;
pub struct Loud<T>(T);

impl<T: Cut> Cut for Loud<T> {
    fn cut(&self, text: &str) -> Vec<String> {
        self.0.cut(text).into_iter().map(|word| word.to_uppercase()).collect()
    }
}

impl Step for Louder {
    type Made<T: Cut> = Loud<T>;

    fn after<T: Cut>(self, first: T) -> Loud<T> {
        Loud(first)
    }
}

pub struct Shorter;

mod private {
    pub struct Short<T>(pub T);
}

impl<T: Cut> Cut for private::Short<T> {
    fn cut(&self, text: &str) -> Vec<String> {
        self.0.cut(text).into_iter().filter(|word| word.len() < 5).collect()
    }
}

impl Step for Shorter {
    type Made<T: Cut> = private::Short<T>;

    fn after<T: Cut>(self, first: T) -> private::Short<T> {
        private::Short(first)
    }
}

/// What this makes has no type in Nozomi.
pub struct Nowhere;

impl<T> Cut for *const T {
    fn cut(&self, _: &str) -> Vec<String> {
        vec![]
    }
}

impl Step for Nowhere {
    type Made<T: Cut> = *const T;

    fn after<T: Cut>(self, _: T) -> *const T {
        std::ptr::null()
    }
}
