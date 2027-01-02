//! Loops and chains over the entries of a Map.

use super::map::{key_at, value_at};
use super::run::{goes_on, Machine, Out};
use super::steps::Step;
use super::value::{another_type, Value};
use super::walk::{Part, Walk};

/// What somebody wants of the key of a borrowed entry, or of its value.
#[derive(Clone, Copy, PartialEq)]
pub enum Want {
    Nothing,
    Copy,
    Borrow,
}

/// `for (key, value) in map`
pub struct EachEntry {
    pub map: Step,
    /// The slots of both, if somebody uses them.
    pub names: [Option<u32>; 2],
    pub wants: [Want; 2],
    pub body: Step,
}

/// The entries of a Map in a chain.
pub struct Entries {
    pub map: Step,
    pub wants: [Want; 2],
    pub part: Option<Part>,
}

/// The first entry from a place on, with its place, as an Option.
pub struct NextEntry {
    pub map: Step,
    pub place: Step,
    pub wants: [Want; 2],
}

impl EachEntry {
    pub fn run(&self, m: &mut Machine) -> Result<(), Out> {
        let map = self.map.value(m)?;

        if let Value::Map(map) = map {
            return self.run_with_own(map.into_entries(), m);
        }

        let mut from = 0;

        while let Some((place, entry)) = m.next_entry(&map, from, self.wants) {
            from = place + 1;

            if !self.round(entry, m)? {
                break;
            }
        }

        Ok(())
    }
    /// A loop that ends early drops the others.
    fn run_with_own(&self, entries: Vec<Value>, m: &mut Machine) -> Result<(), Out> {
        let mut entries = entries.into_iter();

        while let Some(entry) = next_pair(&mut entries) {
            if !self.round(entry, m)? {
                break;
            }
        }

        Ok(())
    }
    /// Does the loop go on after this one?
    fn round(&self, entry: [Value; 2], m: &mut Machine) -> Result<bool, Out> {
        for (name, value) in self.names.iter().zip(entry) {
            if let Some(name) = name {
                m.set(*name, value);
            }
        }

        goes_on(self.body.run(m))
    }
}

impl Entries {
    pub fn walk(&self, m: &mut Machine) -> Result<Value, Out> {
        let walk = match self.map.value(m)? {
            Value::Map(map) => Walk::OwnEntries(map.into_entries().into_iter(), self.part),
            map => {
                let end = m.behind(&map, |map| map.map().end());
                Walk::Entries { map, at: 0, end, wants: self.wants, part: self.part }
            }
        };
        Ok(Value::Walk(Box::new(walk)))
    }
}

impl NextEntry {
    pub fn next(&self, m: &mut Machine) -> Result<Value, Out> {
        let map = self.map.value(m)?;
        // No Map has more entries than that.
        let from = u32::try_from(self.place.int(m)?).unwrap_or(u32::MAX);
        let next = m.next_entry(&map, from, self.wants);
        Ok(next.map_or(Value::Empty, |(place, [key, value])| Value::many(vec![Value::Int(place.into()), key, value])))
    }
}

impl Walk {
    pub fn next_entry(&mut self, m: &mut Machine) -> Result<Option<Value>, Out> {
        Ok(match self {
            Walk::Entries { map, at, end, wants, part } => {
                let next = m.next_entry(map, *at, *wants).filter(|(place, _)| place < end);
                *at = next.as_ref().map_or(*end, |(place, _)| place + 1);
                next.map(|(_, entry)| seen(entry, *part))
            }
            Walk::OwnEntries(entries, part) => next_pair(entries).map(|entry| seen(entry, *part)),
            Walk::Part(of, part) => of.next(m)?.map(|entry| part_of(entry, *part)),
            _ => another_type(),
        })
    }
    /// The same from the end.
    pub fn last_entry(&mut self, m: &mut Machine) -> Result<Option<Value>, Out> {
        Ok(match self {
            Walk::Entries { map, at, end, wants, part } => {
                let last = m.behind(map, |map| map.map().last_before(*end)).filter(|place| place >= at);
                *end = last.unwrap_or(*at);
                last.map(|place| seen(m.entry(map, place, *wants), *part))
            }
            Walk::OwnEntries(entries, part) => {
                let value = entries.next_back();
                value.zip(entries.next_back()).map(|(value, key)| seen([key, value], *part))
            }
            Walk::Part(of, part) => of.next_back(m)?.map(|entry| part_of(entry, *part)),
            _ => another_type(),
        })
    }
}

fn next_pair(entries: &mut std::vec::IntoIter<Value>) -> Option<[Value; 2]> {
    Some([entries.next()?, entries.next()?])
}
fn seen([key, value]: [Value; 2], part: Option<Part>) -> Value {
    match part {
        Some(Part::Key) => key,
        Some(Part::Value) => value,
        None => Value::many(vec![key, value]),
    }
}
fn part_of(entry: Value, part: Part) -> Value {
    let Ok(entry) = <[Value; 2]>::try_from(entry.into_many()) else { another_type() };
    seen(entry, Some(part))
}

impl Machine<'_> {
    fn next_entry(&self, map: &Value, from: u32, wants: [Want; 2]) -> Option<(u32, [Value; 2])> {
        let place = self.behind(map, |map| map.map().next_from(from))?;
        Some((place, self.entry(map, place, wants)))
    }
    fn entry(&self, map: &Value, place: u32, wants: [Want; 2]) -> [Value; 2] {
        let part = |i, want| match want {
            Want::Nothing => Some(Value::Empty),
            Want::Copy => self.item(map, i),
            Want::Borrow => self.lent_item(map, i),
        };
        [part(key_at(place), wants[0]), part(value_at(place), wants[1])]
            .map(|part| part.unwrap_or_else(|| another_type()))
    }
}
