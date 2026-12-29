//! The maps and sets of the compiler. Rust's own ones are safe from someone who chooses keys to
//! make a server slow, and that was a tenth of the time of `nozomi check`.

use std::hash::{BuildHasherDefault, Hasher};

pub type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<Quick>>;
pub type HashSet<T> = std::collections::HashSet<T, BuildHasherDefault<Quick>>;

/// `HashMap::new()` is only there for Rust's own ones.
pub trait New: Default {
    fn new() -> Self {
        Self::default()
    }
}

impl<K, V> New for HashMap<K, V> {}
impl<T> New for HashSet<T> {}

/// The way of Firefox and `rustc`: a multiplication for every eight bytes.
#[derive(Clone, Copy, Default)]
pub struct Quick(u64);

impl Quick {
    fn add(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        let (eights, rest) = bytes.as_chunks::<8>();
        eights.iter().for_each(|eight| self.add(u64::from_le_bytes(*eight)));

        if !rest.is_empty() {
            self.add(rest.iter().fold(rest.len() as u64, |all, byte| all << 8 | *byte as u64));
        }
    }

    fn write_u8(&mut self, x: u8) {
        self.add(x as u64);
    }

    fn write_u32(&mut self, x: u32) {
        self.add(x as u64);
    }

    fn write_u64(&mut self, x: u64) {
        self.add(x);
    }

    fn write_usize(&mut self, x: usize) {
        self.add(x as u64);
    }

    /// A map looks at the lowest and the highest bits. A multiplication mixes the ones in the
    /// middle best, so both halves of the next one together depend on all of them.
    fn finish(&self) -> u64 {
        let all = self.0 as u128 * 0x9e37_79b9_7f4a_7c15;
        all as u64 ^ (all >> 64) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::{BuildHasher, Hash};

    /// Names with numbers, and places in memory: the keys that a compiler has.
    #[test]
    fn keys_that_are_alike_have_different_hashes() {
        fn slots<T: Hash>(keys: impl Iterator<Item = T>) -> (usize, usize) {
            let hashes: Vec<u64> = keys.map(|key| BuildHasherDefault::<Quick>::default().hash_one(key)).collect();
            let used = |bits: &dyn Fn(u64) -> u64| hashes.iter().map(|h| bits(*h)).collect::<HashSet<u64>>().len();
            (used(&|h| h), used(&|h| h % 4096))
        }

        // Of 4096 slots, chance fills 2589 with as many keys.
        for (all, low) in [
            slots((0..4096).map(|i| format!("Part{i:04}.run"))),
            slots((0..4096).map(|i| format!("f{i}"))),
            slots((0..4096).map(|i| 0x1_0400_0000_usize + i * 48)),
            slots((0..4096).map(|i| (i, i + 7))),
        ] {
            assert_eq!(all, 4096);
            assert!(low > 2300, "{low}");
        }
    }

    #[test]
    fn a_map_finds_its_keys() {
        let mut map = HashMap::new();
        (0..1000).for_each(|i| _ = map.insert(format!("name{i}"), i));
        assert!((0..1000).all(|i| map[&format!("name{i}")] == i) && !map.contains_key("name"));
    }
}
