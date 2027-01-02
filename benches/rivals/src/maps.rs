use crate::{Race, Random};
use hashbrown::HashMap;
use std::hash::Hash;

/// What the benchmarks need of a map.
trait Table<K, V> {
    fn with_room(size: usize) -> Self;
    fn insert(&mut self, k: K, v: V);
    fn get(&self, k: &K) -> Option<&V>;
    fn remove(&mut self, k: &K) -> Option<V>;
    fn len(&self) -> usize;
    fn each(&self, f: impl FnMut(&K, &V));
}
macro_rules! table {
    ($map:ident, $remove:ident) => {
        impl<K: Hash + Eq, V> Table<K, V> for $map<K, V> {
            fn with_room(size: usize) -> Self {
                Self::with_capacity_and_hasher(size, Default::default())
            }
            fn insert(&mut self, k: K, v: V) {
                self.insert(k, v);
            }
            fn get(&self, k: &K) -> Option<&V> {
                self.get(k)
            }
            fn remove(&mut self, k: &K) -> Option<V> {
                self.$remove(k)
            }
            fn len(&self) -> usize {
                self.len()
            }
            fn each(&self, mut f: impl FnMut(&K, &V)) {
                for (k, v) in self {
                    f(k, v)
                }
            }
        }
    };
}
// Its hash function is foldhash.
table!(HashMap, remove);
/// It keeps its entries in one row, as Nozomi's `Map` does.
type IndexMap<K, V> = indexmap::IndexMap<K, V, hashbrown::DefaultHashBuilder>;
table!(IndexMap, swap_remove);

macro_rules! cpp {
    ($($name:ident)*) => { unsafe extern "C" { $(safe fn $name();)* } };
}
cpp!(map_insert map_get map_missing map_remove map_loop map_small map_big map_text wordcount);

pub fn races() -> Vec<Race> {
    const DENSE: &str = "unordered_dense";
    macro_rules! all {
        ($($name:ident $k:ty, $v:ty;)*) => { vec![$(
            (stringify!($name), "hashbrown", rust::$name::<HashMap<$k, $v>>),
            (stringify!($name), DENSE, || $name()),
        )*] };
    }
    let mut races: Vec<Race> = all! {
        map_insert u64, u64;
        map_get u64, u64;
        map_missing u64, u64;
        map_remove u64, usize;
        map_loop u64, u64;
        map_small u64, u64;
        map_big u64, u64;
        map_text String, u32;
    };
    races.push(("map_loop", "indexmap", rust::map_loop::<IndexMap<u64, u64>>));
    races.push(("wordcount", "hashbrown", rust::wordcount));
    races.push(("wordcount", DENSE, || wordcount()));
    races
}

/// Those that make many small pieces of memory, for `with_mimalloc`.
#[allow(dead_code)]
pub fn with_memory() -> Vec<Race> {
    vec![
        ("map_small", "hashbrown, mimalloc", rust::map_small::<HashMap<u64, u64>>),
        ("map_text", "hashbrown, mimalloc", rust::map_text::<HashMap<String, u32>>),
    ]
}

mod rust {
    use super::*;

    pub fn map_insert<M: Table<u64, u64>>() {
        let mut random = Random(42);
        let mut total = 0;
        for _ in 0..40 {
            let mut map = M::with_room(100_000);
            for i in 0..100_000 {
                map.insert(random.next() >> 20, i);
            }
            total += map.len();
        }
        println!("{total}");
    }

    pub fn map_get<M: Table<u64, u64>>() {
        let mut random = Random(42);
        let mut keys = Vec::new();
        let mut map = M::with_room(100_000);
        for i in 0..100_000 {
            let key = random.next() >> 20;
            keys.push(key);
            map.insert(key, i);
        }
        keys.sort();
        let mut sum = 0;
        for _ in 0..60 {
            for key in &keys {
                if let Some(value) = map.get(key) {
                    sum += value;
                }
            }
        }
        println!("{sum}");
    }

    pub fn map_missing<M: Table<u64, u64>>() {
        let mut random = Random(42);
        let mut keys = Vec::new();
        let mut map = M::with_room(100_000);
        for i in 0..100_000 {
            let key = (random.next() >> 20) * 2;
            keys.push(key + 1);
            map.insert(key, i);
        }
        keys.sort();
        let mut found = 0;
        for _ in 0..60 {
            for key in &keys {
                if map.get(key).is_some() {
                    found += 1;
                }
            }
        }
        println!("{found}");
    }

    pub fn map_remove<M: Table<u64, usize>>() {
        let (steps, size) = (1_000_000, 1000);
        let mut random = Random(42);
        let keys: Vec<u64> = (0..steps).map(|_| random.next() >> 20).collect();
        let mut map = M::with_room(size + 1);
        let mut sum = 0;
        for i in 0..steps {
            map.insert(keys[i], i);
            if i >= size {
                sum += map.remove(&keys[i - size]).unwrap_or(0);
            }
        }
        println!("{sum} {}", map.len());
    }

    pub fn map_loop<M: Table<u64, u64>>() {
        let mut random = Random(42);
        let mut map = M::with_room(100_000);
        for i in 0..100_000 {
            map.insert(random.next() >> 20, i);
        }
        let mut sum = 0u64;
        for _ in 0..1000 {
            map.each(|key, value| sum = sum.wrapping_add(key ^ value));
        }
        println!("{sum}");
    }

    pub fn map_small<M: Table<u64, u64>>() {
        let mut sum = 0;
        for round in 0..400_000 {
            let mut map = M::with_room(8);
            for i in 0..8 {
                map.insert(round + i * 977, i);
            }
            for i in 0..8 {
                sum += map.get(&(round + i * 977)).copied().unwrap_or(0);
            }
        }
        println!("{sum}");
    }

    pub fn map_big<M: Table<u64, u64>>() {
        let size = 3_000_000;
        let mut map = M::with_room(size as usize);
        let mut random = Random(42);
        for i in 0..size {
            map.insert(random.next() >> 20, i);
        }
        let mut sum = 0;
        random = Random(42);
        for _ in 0..size {
            let state = random.next();
            if let Some(value) = map.get(&(state >> 20)) {
                sum += value;
            }
            if map.get(&(state >> 19)).is_some() {
                sum += 1;
            }
        }
        println!("{sum} {}", map.len());
    }

    pub fn map_text<M: Table<String, u32>>() {
        let (mut keys, mut others) = (Vec::new(), Vec::new());
        for i in 0..50_000u32 {
            let n = i.wrapping_mul(2654435761) % 1000003;
            keys.push(format!("user-{n}"));
            others.push(format!("guest-{n}"));
        }
        let mut map = M::with_room(50_000);
        for i in 0..50_000 {
            map.insert(keys[i as usize].clone(), i);
        }
        let mut sum = 0;
        for _ in 0..40 {
            for key in &keys {
                if let Some(value) = map.get(key) {
                    sum += *value as usize;
                }
            }
            for key in &others {
                if map.get(key).is_some() {
                    sum += 1;
                }
            }
        }
        println!("{sum} {}", map.len());
    }

    pub fn wordcount() {
        let text = crate::texts::words(200_000);
        let mut total = 0;
        let mut counts: hashbrown::HashMap<String, u32> = hashbrown::HashMap::new();
        for _ in 0..10 {
            counts = hashbrown::HashMap::new();
            // The words are only apart by spaces, and a tuned program may know that.
            for word in text.split_ascii_whitespace() {
                *counts.entry_ref(word).or_default() += 1;
            }
            total += counts.len();
        }
        println!("{total} {}", counts["river"]);
    }
}
