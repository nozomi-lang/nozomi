//! Constants with a private type, as `tantivy` has `STORED` and `FAST`.

mod private {
    use std::ops::BitOr;

    #[derive(Clone)]
    pub struct Flags<Head, Tail> {
        pub head: Head,
        pub tail: Tail,
    }

    #[derive(Clone)]
    pub struct Stored;
    #[derive(Clone)]
    pub struct Fast;

    impl<Head, First, Rest> BitOr<Flags<Head, ()>> for Flags<First, Rest> {
        type Output = Flags<Head, Flags<First, Rest>>;

        fn bitor(self, other: Flags<Head, ()>) -> Self::Output {
            Flags { head: other.head, tail: self }
        }
    }
}

use private::{Fast, Flags, Stored};

pub const STORED: Flags<Stored, ()> = Flags { head: Stored, tail: () };
pub const FAST: Flags<Fast, ()> = Flags { head: Fast, tail: () };

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub is_stored: bool,
    pub is_fast: bool,
}

impl<T: Into<Options>> std::ops::BitOr<T> for Options {
    type Output = Options;

    fn bitor(self, other: T) -> Options {
        let other = other.into();
        Options { is_stored: self.is_stored || other.is_stored, is_fast: self.is_fast || other.is_fast }
    }
}

impl From<()> for Options {
    fn from(_: ()) -> Self {
        Options::default()
    }
}
impl From<Stored> for Options {
    fn from(_: Stored) -> Self {
        Options { is_stored: true, is_fast: false }
    }
}
impl From<Fast> for Options {
    fn from(_: Fast) -> Self {
        Options { is_stored: false, is_fast: true }
    }
}
impl<Head, Tail> From<Flags<Head, Tail>> for Options
where
    Options: From<Head> + From<Tail>,
{
    fn from(all: Flags<Head, Tail>) -> Self {
        Options::from(all.head) | Options::from(all.tail)
    }
}

pub fn field(name: &str, options: impl Into<Options>) -> String {
    format!("{name} {:?}", options.into())
}
