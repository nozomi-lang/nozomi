//! A Map: its entries in the order in which they came, and a table that finds the place of a key.
//!
//! An entry that is removed leaves a gap, so the others stay where they are. The gaps close when the
//! Map needs more room.

use super::room;
use super::run::Machine;
use super::types::{Form, FormId};
use super::value::{another_type, Value};
use std::cmp::Ordering;

#[derive(Default)]
pub struct Map {
    /// A key, its value, the next key and so on. So the way to either of them is one turn, as in a
    /// Vector.
    pub entries: Vec<Value>,
    /// The hash of each key, or `GAP`.
    hashes: Vec<u32>,
    /// A hash and the place of its entry, or `FREE` or `GONE`. It has at least a quarter of free
    /// slots, and is empty in a small Map, where looking at each hash is faster.
    table: Vec<u64>,
    gaps: usize,
}

/// The hash of an entry that isn't there any more. No key has it.
pub const GAP: u32 = 0;
const FREE: u64 = 0;
/// The entry was removed, but others can come after it.
const GONE: u64 = 1;
/// The most entries of a Map without a table.
const FEW: usize = 8;

/// Where an entry has its key, and where its value.
pub fn key_at(place: u32) -> u32 {
    place * 2
}
pub fn value_at(place: u32) -> u32 {
    place * 2 + 1
}

impl Map {
    pub fn len(&self) -> usize {
        self.hashes.len() - self.gaps
    }
    /// Where the last entry ends.
    pub fn end(&self) -> u32 {
        self.hashes.len() as u32
    }

    /// The first entry from this place on.
    pub fn next_from(&self, place: u32) -> Option<u32> {
        (place..self.end()).find(|place| self.hashes[*place as usize] != GAP)
    }
    /// The last one before it.
    pub fn last_before(&self, place: u32) -> Option<u32> {
        (0..place).rev().find(|place| self.hashes[*place as usize] != GAP)
    }
    pub fn places(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.end()).filter(|place| self.hashes[*place as usize] != GAP)
    }
    pub fn key(&self, place: u32) -> &Value {
        &self.entries[key_at(place) as usize]
    }
    pub fn value(&self, place: u32) -> &Value {
        &self.entries[value_at(place) as usize]
    }
    pub fn value_mut(&mut self, place: u32) -> &mut Value {
        &mut self.entries[value_at(place) as usize]
    }
    pub fn hash(&self, place: u32) -> u32 {
        self.hashes[place as usize]
    }

    /// The place of the key with this hash that `is_it` says yes to.
    #[inline]
    pub fn find(&self, hash: u32, mut is_it: impl FnMut(&Value) -> bool) -> Option<u32> {
        if self.table.is_empty() {
            return (0..self.end()).find(|place| self.hashes[*place as usize] == hash && is_it(self.key(*place)));
        }

        self.slots(hash).map(|slot| self.table[slot]).take_while(|found| *found != FREE).find_map(|found| {
            let place = found as u32;
            ((found >> 32) as u32 == hash && is_it(self.key(place))).then_some(place)
        })
    }
    /// The slots where this hash can be, one after the other.
    #[inline]
    fn slots(&self, hash: u32) -> impl Iterator<Item = usize> {
        let last = self.table.len() - 1;
        (hash as usize..).map(move |slot| slot & last)
    }

    /// Adds a key that isn't there, and gives its place.
    pub fn add(&mut self, hash: u32, key: Value, value: Value) -> u32 {
        let most = if self.table.is_empty() { FEW } else { self.table.len() / 4 * 3 };

        if self.hashes.len() == most {
            self.make_room();
        }

        let place = self.end();
        self.hashes.push(hash);
        self.entries.extend([key, value]);
        self.put(hash, place);
        place
    }
    fn put(&mut self, hash: u32, place: u32) {
        if self.table.is_empty() {
            return;
        }

        if let Some(slot) = self.slots(hash).find(|slot| self.table[*slot] == FREE) {
            self.table[slot] = u64::from(hash) << 32 | u64::from(place);
        }
    }

    /// Closes the gaps, and makes the table larger if that wasn't enough.
    fn make_room(&mut self) {
        if self.gaps > 0 {
            let mut end = 0;

            for (place, hash) in self.hashes.iter().enumerate() {
                if *hash != GAP {
                    self.entries.swap(end * 2, place * 2);
                    self.entries.swap(end * 2 + 1, place * 2 + 1);
                    end += 1;
                }
            }

            self.entries.truncate(end * 2);
            self.hashes.retain(|hash| *hash != GAP);
            self.gaps = 0;
        }

        if self.hashes.len() < FEW {
            self.table = Vec::new();
            return;
        }

        let mut size = self.table.len().max(FEW * 2);

        while size / 4 * 3 < self.hashes.len() * 3 / 2 {
            size *= 2;
        }

        self.table.clear();
        self.table.resize(size, FREE);

        for place in 0..self.hashes.len() {
            self.put(self.hashes[place], place as u32);
        }
    }

    /// Takes an entry out, and gives its value.
    pub fn remove(&mut self, place: u32) -> Value {
        let hash = std::mem::take(&mut self.hashes[place as usize]);
        self.gaps += 1;

        if !self.table.is_empty() {
            let wanted = u64::from(hash) << 32 | u64::from(place);

            if let Some(slot) = self.slots(hash).find(|slot| self.table[*slot] == wanted) {
                self.table[slot] = GONE;
            }
        }

        self.entries[key_at(place) as usize] = Value::Empty;
        std::mem::take(&mut self.entries[value_at(place) as usize])
    }

    /// A key, its value, the next key and so on, without the gaps.
    pub fn into_entries(self) -> Vec<Value> {
        if self.gaps == 0 {
            return self.entries;
        }

        let is_there = self.hashes.iter().flat_map(|hash| [*hash != GAP; 2]);
        self.entries.into_iter().zip(is_there).filter_map(|(value, is_there)| is_there.then_some(value)).collect()
    }

    pub fn copy(&self) -> Map {
        let entries = self.entries.iter().map(Value::copy).collect();
        Map { entries, hashes: self.hashes.clone(), table: self.table.clone(), gaps: self.gaps }
    }
}

impl Value {
    pub fn map(&self) -> &Map {
        match self {
            Value::Map(map) => map,
            _ => another_type(),
        }
    }
    pub fn map_mut(&mut self) -> &mut Map {
        match self {
            Value::Map(map) => map,
            _ => another_type(),
        }
    }
}

impl Machine<'_> {
    /// The place of a key in a borrowed Map.
    pub fn place_in(&self, map: &Value, key: &Value, hash: u32, form: FormId) -> Option<u32> {
        match &self.code.forms[self.without_borrow(form) as usize] {
            Form::Text => self.with_text(key, |key| {
                self.behind(map, |map| map.map().find(hash, |own| self.with_text(own, |own| own == key)))
            }),
            Form::Int(width) if !width.is_wide() => {
                let key = self.behind(key, Value::int);
                self.behind(map, |map| map.map().find(hash, |own| self.behind(own, |own| own.int() == key)))
            }
            _ => self.behind(map, |map| {
                map.map().find(hash, |own| self.order_of(own, key, [form, form]) == Some(Ordering::Equal))
            }),
        }
    }

    /// Are these two Maps the same, in any order? No type in them has an `impl Eq`.
    pub fn same_maps(&self, a: &Map, b: &Map, [key, value]: [[FormId; 2]; 2]) -> bool {
        let is_same = |a: &Value, b: &Value, forms| self.order_of(a, b, forms) == Some(Ordering::Equal);

        a.len() == b.len()
            && a.places().all(|place| {
                let other = b.find(a.hash(place), |own| is_same(a.key(place), own, key));
                other.is_some_and(|other| is_same(a.value(place), b.value(other), value))
            })
    }

    fn without_borrow(&self, mut form: FormId) -> FormId {
        while let Form::Lent(of) = self.code.forms[form as usize] {
            form = of;
        }

        form
    }

    /// The hash of a key, or of a borrow of one.
    pub fn hash_of(&self, key: &Value, form: FormId) -> u32 {
        let mut hash = Hash(self.seed);
        self.add_to_hash(key, form, &mut hash);
        // It is never `GAP`.
        (hash.0 ^ hash.0 >> 32) as u32 | 1 << 31
    }
    /// A type with an `impl Eq` can't be a key, so two keys are the same if all that is in them is.
    fn add_to_hash(&self, v: &Value, form: FormId, hash: &mut Hash) {
        match (&self.code.forms[form as usize], v) {
            (Form::Lent(of), v) => self.add_to_hash(v, *of, hash),
            (Form::Text, v) => self.with_text(v, |text| hash.add_bytes(text.as_bytes())),
            (Form::List(of), v) => self.with_items(v, |items| {
                hash.add(items.len() as u64);
                items.iter().for_each(|item| self.add_to_hash(item, *of, hash));
            }),
            (_, Value::Lent(_)) => self.behind(v, |v| self.add_to_hash(v, form, hash)),
            (_, Value::Node(node)) => _ = room::inside(|| self.add_to_hash(&node.borrow(), form, hash)),
            (_, Value::Int(n)) => hash.add(*n as u64),
            (_, Value::Wide(n)) => [**n as u64, (**n >> 64) as u64].into_iter().for_each(|half| hash.add(half)),
            (_, Value::Bool(b)) => hash.add((*b).into()),
            (_, Value::Char(c)) => hash.add((*c).into()),
            (Form::Tuple(of), Value::Many(parts)) => {
                parts.iter().zip(of).for_each(|(part, of)| self.add_to_hash(part, *of, hash));
            }
            (Form::Range(of), Value::Many(ends)) => ends.iter().for_each(|end| self.add_to_hash(end, *of, hash)),
            (Form::Struct(of), Value::Many(parts)) => {
                parts.iter().zip(&of.fields).for_each(|(part, of)| self.add_to_hash(part, of.1, hash));
            }
            (Form::Enum(cases, _), v) => {
                let tag = v.tag();
                hash.add(tag.into());

                if let Value::Variant(of) = v {
                    let parts = std::iter::once(&of.first).chain(&of.others);
                    let fields = &cases[tag as usize].fields;
                    parts.zip(fields).for_each(|(part, of)| self.add_to_hash(part, of.1, hash));
                }
            }
            (_, Value::Empty) => hash.add(0),
            (Form::Bare(of), v) => self.add_to_hash(v, *of, hash),
            _ => another_type(),
        }
    }
}

/// It starts with a number that is another one in each run, so nobody can choose keys that make a
/// program slow.
struct Hash(u64);

impl Hash {
    #[inline]
    fn add(&mut self, x: u64) {
        let product = u128::from(self.0 ^ x) * 0x9e37_79b9_7f4a_7c15;
        self.0 = product as u64 ^ (product >> 64) as u64;
    }
    fn add_bytes(&mut self, bytes: &[u8]) {
        let (eights, rest) = bytes.as_chunks::<8>();
        eights.iter().for_each(|eight| self.add(u64::from_le_bytes(*eight)));
        self.add(rest.iter().fold(bytes.len() as u64, |all, byte| all << 8 | u64::from(*byte)));
    }
}
