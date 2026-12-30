//! What crates for databases have: values of different types in one list, as `&[&dyn Value]`,
//! and a trait that lists of borrows have.

/// A value that can go into a query.
pub trait Value {
    fn text(&self) -> String;
}

/// A value that stays on its thread.
pub struct Cell(std::rc::Rc<i64>);

impl Cell {
    pub fn new(n: i64) -> Self {
        Cell(std::rc::Rc::new(n))
    }
}

macro_rules! shown {
    ($($t:ty)*) => { $(
        impl Value for $t {
            fn text(&self) -> String {
                format!("{} {self:?}", stringify!($t))
            }
        }
    )* };
}

shown!(i64 bool str String [u8]);

impl Value for Cell {
    fn text(&self) -> String {
        format!("Cell {}", self.0)
    }
}

impl<T: Value> Value for Option<T> {
    fn text(&self) -> String {
        self.as_ref().map_or("nothing".into(), |t| t.text())
    }
}

impl<T: Value + ?Sized> Value for &T {
    fn text(&self) -> String {
        (**self).text()
    }
}

/// What a query takes. A `Vec` doesn't have it.
pub trait Params {
    fn texts(self) -> Vec<String>;
}

impl Params for () {
    fn texts(self) -> Vec<String> {
        vec![]
    }
}

macro_rules! arrays {
    ($($n:literal)*) => { $(
        impl<T: Value + ?Sized> Params for &[&T; $n] {
            fn texts(self) -> Vec<String> {
                self.iter().map(|v| v.text()).collect()
            }
        }

        impl<S: AsRef<str>, T: Value + ?Sized> Params for &[(S, &T); $n] {
            fn texts(self) -> Vec<String> {
                self.iter().map(|(name, v)| format!("{} = {}", name.as_ref(), v.text())).collect()
            }
        }

        impl<T: Value> Params for [T; $n] {
            fn texts(self) -> Vec<String> {
                self.iter().map(|v| v.text()).collect()
            }
        }
    )* };
}

arrays!(1 2 3);

pub fn ask(params: impl Params) -> String {
    params.texts().join(", ")
}

/// As in `postgres`.
pub fn ask_all(params: &[&(dyn Value + Sync)]) -> String {
    params.iter().map(|v| v.text()).collect::<Vec<_>>().join(", ")
}

pub fn ask_one(value: &dyn Value) -> String {
    value.text()
}

/// Something that can change.
pub trait Bump {
    fn bump(&mut self);
}

impl Bump for i64 {
    fn bump(&mut self) {
        *self += 1
    }
}

impl Bump for String {
    fn bump(&mut self) {
        self.push('!')
    }
}

/// A trait with a type in its brackets.
pub trait Turn<T> {
    fn turn(&self, by: T) -> String;
}

impl Turn<i64> for i64 {
    fn turn(&self, by: i64) -> String {
        format!("{self} by {by}")
    }
}

pub fn turn(what: &(dyn Turn<i64> + Send)) -> String {
    what.turn(7)
}
