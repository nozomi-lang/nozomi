//! Maps that a value lends, with values that can't be copied, as in the processes of `sysinfo`.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Seat(pub u32);

pub struct Guest {
    name: String,
    tags: Vec<String>,
}

impl Guest {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn tags(&self) -> &[String] {
        &self.tags
    }
}

pub struct Table {
    guests: HashMap<Seat, Guest>,
    by_name: HashMap<String, Guest>,
    groups: HashMap<String, Vec<Guest>>,
}

fn guest(name: &str) -> Guest {
    Guest { name: name.into(), tags: vec!["tea".into(), name.to_uppercase()] }
}

impl Table {
    pub fn new() -> Self {
        Table {
            guests: HashMap::from([(Seat(1), guest("ada")), (Seat(2), guest("bob"))]),
            by_name: HashMap::from([("ada".to_string(), guest("ada"))]),
            groups: HashMap::from([("one".to_string(), vec![guest("cem"), guest("dee")])]),
        }
    }
    pub fn guests(&self) -> &HashMap<Seat, Guest> {
        &self.guests
    }
    pub fn by_name(&self) -> &HashMap<String, Guest> {
        &self.by_name
    }
    pub fn groups(&self) -> &HashMap<String, Vec<Guest>> {
        &self.groups
    }
}

impl Default for Table {
    fn default() -> Self {
        Self::new()
    }
}
