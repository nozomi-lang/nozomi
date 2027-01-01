//! A type with a number that only the crate can work out, as the `Iso8601` of `time`.

pub struct Inches(u32);

impl Inches {
    pub const DEFAULT: Inches = Inches(12);

    pub const fn marks(&self) -> u32 {
        self.0 * 16
    }
}

pub struct Ruler<const MARKS: u32 = { Inches::DEFAULT.marks() }>;

const SHORT: u32 = Inches(6).marks();
const DEFAULT: u32 = Inches::DEFAULT.marks();

impl Ruler<SHORT> {
    pub const SHORT: Self = Self;

    pub fn half() -> Self {
        Self
    }
}

impl Ruler<DEFAULT> {
    pub const DEFAULT: Self = Self;
}

pub trait Measure {
    fn marks(&self) -> u32;
}

impl<const MARKS: u32> Measure for Ruler<MARKS> {
    fn marks(&self) -> u32 {
        MARKS
    }
}

pub fn count(with: &impl Measure) -> u32 {
    with.marks()
}
