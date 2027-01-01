//! What the programs of this package share.

/// The name of a benchmark, what is fast about this program, and the program.
pub type Race = (&'static str, &'static str, fn());
#[allow(dead_code)]
pub type ArgRace = (&'static str, &'static str, fn(&[String]));

/// The random numbers that the Nozomi programs use.
pub struct Random(pub u64);
impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }
}
