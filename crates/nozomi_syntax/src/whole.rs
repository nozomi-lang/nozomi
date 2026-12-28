//! A whole number of any of Nozomi's types, the largest of which have 128
//! bits.

use std::cmp::Ordering;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Whole {
    /// Never for zero.
    is_negative: bool,
    size: u128,
}

impl Whole {
    pub fn is_negative(self) -> bool {
        self.is_negative
    }
    /// Without what is after the point, unless it's too large for any type.
    pub fn truncated(n: f64) -> Option<Whole> {
        let size = n.abs().trunc();
        let fits = size < u128::MAX as f64;
        fits.then(|| Whole { is_negative: n < 0.0 && size > 0.0, size: size as u128 })
    }
    /// The next one, unless this is the largest `u128`.
    pub fn next(self) -> Whole {
        match self.is_negative {
            true => Whole { is_negative: self.size > 1, size: self.size - 1 },
            false => Whole { is_negative: false, size: self.size.saturating_add(1) },
        }
    }
    pub fn previous(self) -> Whole {
        -(-self).next()
    }
    /// As the computer stores it.
    pub fn bits(self) -> u128 {
        if self.is_negative {
            self.size.wrapping_neg()
        } else {
            self.size
        }
    }
    pub fn to_f32(self) -> f32 {
        let size = self.size as f32;

        if self.is_negative {
            -size
        } else {
            size
        }
    }
    pub fn to_f64(self) -> f64 {
        let size = self.size as f64;

        if self.is_negative {
            -size
        } else {
            size
        }
    }
}
impl std::ops::Neg for Whole {
    type Output = Whole;
    fn neg(self) -> Whole {
        Whole { is_negative: !self.is_negative && self.size > 0, size: self.size }
    }
}
impl Ord for Whole {
    fn cmp(&self, other: &Whole) -> Ordering {
        match (self.is_negative, other.is_negative) {
            (false, false) => self.size.cmp(&other.size),
            (true, true) => other.size.cmp(&self.size),
            (a, b) => b.cmp(&a),
        }
    }
}
impl PartialOrd for Whole {
    fn partial_cmp(&self, other: &Whole) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl fmt::Display for Whole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", if self.is_negative { "-" } else { "" }, self.size)
    }
}

impl TryFrom<Whole> for u128 {
    type Error = ();
    fn try_from(n: Whole) -> Result<u128, ()> {
        if n.is_negative {
            Err(())
        } else {
            Ok(n.size)
        }
    }
}
impl TryFrom<Whole> for i128 {
    type Error = ();
    fn try_from(n: Whole) -> Result<i128, ()> {
        let n = if n.is_negative { 0i128.checked_sub_unsigned(n.size) } else { n.size.try_into().ok() };
        n.ok_or(())
    }
}
macro_rules! whole {
    ($($t:ident)*) => { $(
        impl From<$t> for Whole {
            #[allow(unused_comparisons)]
            fn from(n: $t) -> Whole {
                Whole { is_negative: n < 0, size: if n < 0 { (n as i128).unsigned_abs() } else { n as u128 } }
            }
        }
    )* };
}
macro_rules! narrow {
    ($($t:ident)*) => { $(
        impl TryFrom<Whole> for $t {
            type Error = ();
            fn try_from(n: Whole) -> Result<$t, ()> {
                i128::try_from(n)?.try_into().map_err(drop)
            }
        }
    )* };
}
whole!(i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 usize isize);
narrow!(i8 i16 i32 i64 u8 u16 u32 u64 usize isize);
