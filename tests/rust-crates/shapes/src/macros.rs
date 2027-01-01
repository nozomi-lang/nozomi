//! Macros of a crate, which only Rust can call.

#[macro_export]
macro_rules! params {
    ($($value:expr),*) => { ($($value,)*) };
}

#[macro_export]
macro_rules! smallvec {
    ($($item:expr),*) => { [$($item),*] };
}

#[macro_export]
macro_rules! nothing {
    () => {};
}

#[macro_export]
macro_rules! bail {
    ($why:expr) => { return Err($why.into()) };
}
