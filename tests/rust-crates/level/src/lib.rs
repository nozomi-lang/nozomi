//! A crate with C code, which a crate of macros uses too. Cargo builds it twice then.

unsafe extern "C" {
    #[link_name = "level"]
    safe fn level_of_c() -> i32;
}

/// How much its C code is optimized.
pub fn level() -> i32 {
    level_of_c()
}

pub trait Level {
    fn of_macro() -> i32;
}
