//! The crates that the pieces of a program share: the runtime and the types. After a new type,
//! `rustc` compiles the crate with it again, so a large program has several beside each other.
//!
//! A type and all that it names have to be in the same crate, or in one below. What many others
//! name is in the lowest one. The rest falls into groups that have nothing to do with each other.
//! The pieces see all of them as one crate.

use super::needs::Items;
use super::parts::{file_name, number_of};
use std::collections::BTreeMap;

/// The crate that the pieces see.
pub(super) const TYPES: &str = "nozomi_types";
/// The parts have smaller ones.
pub(super) const FIRST_NUMBER: usize = 1000;

/// The places of the first two crates. Those after them are beside each other.
const CORE: usize = 0;
const BASE: usize = 1;

/// What more items than this name goes into the lowest crate.
const MANY: usize = 8;

/// A crate that others use.
pub struct Shared {
    pub name: String,
    /// The first one of the crate last. That one has a number as the parts have, for the table of
    /// calls, which starts after those of the parts.
    pub files: Vec<String>,
    /// It uses so many of the crates before it.
    pub uses: usize,
    /// Its first lines.
    pub(super) start: String,
}

impl Shared {
    pub(super) fn root(&self) -> &str {
        self.files.last().expect("a crate has a file")
    }

    /// What it needs from other pieces.
    pub(super) fn needed(&self) -> &str {
        &self.files[self.files.len() - 2]
    }
}

/// All of them, with so many crates of types beside each other.
pub(super) fn shared_crates(beside: usize) -> Vec<Shared> {
    let name_of = |number: usize| format!("nozomi_types_{number}");
    let start = |uses: &[String]| {
        let uses: String = uses.iter().map(|line| format!("{line};\n")).collect();
        format!("#![allow(warnings)]\nextern crate self as {TYPES};\n{uses}\n")
    };
    let one = |name: &str, needed: &str, number: usize, uses, lines: &[String]| Shared {
        name: name.into(),
        files: vec![format!("{needed}.rs"), file_name(Some(number))],
        uses,
        start: start(lines),
    };

    let lines = ["pub mod nz", "mod needed_by_core", "pub use needed_by_core::*"].map(String::from);
    let mut core = one("nozomi_core", "needed_by_core", FIRST_NUMBER, 0, &lines);
    core.files.insert(0, file_name(None));
    let mut all = vec![core];
    let mut below = vec!["pub use nozomi_core::*".to_string()];

    if beside > 0 {
        let base = FIRST_NUMBER + 2;

        for number in base..=base + beside {
            let is_base = number == base;
            let below = if is_base { below[0].clone() } else { format!("use {}::*", name_of(base)) };
            let needed = format!("needed_by_{number}");
            let lines = [below, format!("mod {needed}"), format!("use {needed}::*")];
            all.push(one(&name_of(number), &needed, number, if is_base { 1 } else { 2 }, &lines));
        }

        below = (base..=base + beside).map(|number| format!("pub use {}::*", name_of(number))).collect();
    }

    below.extend(["mod needed", "pub use needed::*"].map(String::from));
    let types = one(TYPES, "needed", FIRST_NUMBER + 1, all.len(), &below);
    all.push(types);
    all
}

/// How to divide the types.
#[derive(Clone, Copy)]
pub struct Division {
    /// A crate has about so many bytes at least.
    pub least: usize,
    /// So many crates are beside each other at most.
    pub most: usize,
}

impl Division {
    pub const USUAL: Division = Division { least: 50_000, most: 16 };
    /// For tests, where programs are small.
    pub const SMALL: Division = Division { least: 1, most: 2 };
}

/// The crate of each item, if `core` has those that the runtime needs, and how many crates are
/// beside each other. `items` can have more after the ones in `texts`, such as the heads of
/// functions: those are wherever somebody needs them.
pub(super) fn crates_of(
    items: &Items,
    texts: &[&str],
    core: impl Fn(usize) -> bool,
    division: Division,
) -> (Vec<usize>, usize) {
    let count = texts.len();
    let mut crate_of: Vec<usize> = (0..count).map(|i| if core(i) { CORE } else { BASE }).collect();
    let is_beside = |i: &usize| *i < count && !core(*i);
    let needs: Vec<Vec<usize>> = (0..count).map(|i| items.behind(i, count).filter(is_beside).collect()).collect();
    let mut users = vec![0; count];
    needs.iter().flatten().for_each(|i| users[*i] += 1);

    // The lowest crate, with all that it needs itself.
    let mut left: Vec<usize> = (0..count).filter(|i| users[*i] > MANY || items.name(*i).is_none()).collect();
    let mut is_base = vec![false; count];

    while let Some(i) = left.pop() {
        if !std::mem::replace(&mut is_base[i], true) {
            left.extend(&needs[i]);
        }
    }

    let rest: Vec<usize> = (0..count).filter(|i| is_beside(i) && !is_base[*i]).collect();
    let bytes: usize = rest.iter().map(|i| texts[*i].len()).sum();
    let crates = (bytes / division.least).next_power_of_two().min(division.most);

    if crates < 2 {
        return (crate_of, 0);
    }

    let mut group: Vec<usize> = (0..count).collect();

    for &i in &rest {
        for &needed in needs[i].iter().filter(|needed| !is_base[**needed]) {
            let (a, b) = (first(&mut group, i), first(&mut group, needed));
            group[a] = b;
        }
    }

    // A group stays in its crate as long as its first name is the same.
    let mut names: BTreeMap<usize, &str> = BTreeMap::new();

    for &i in &rest {
        let name = items.name(i).unwrap_or_default();
        let known = names.entry(first(&mut group, i)).or_insert(name);
        *known = name.min(known);
    }

    for i in rest {
        crate_of[i] = BASE + 1 + number_of(names[&first(&mut group, i)]) as usize % crates;
    }

    (crate_of, crates)
}

/// The item that stands for the group of this one.
fn first(group: &mut [usize], mut i: usize) -> usize {
    while group[i] != i {
        group[i] = group[group[i]];
        i = group[i];
    }

    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_belongs_together_is_in_one_crate() {
        let mut all: Vec<String> = (0..40).map(|i| format!("struct A{i} {{ b: B{i} }}")).collect();
        all.extend((0..40).map(|i| format!("struct B{i} {{ c: Common }}")));
        // It needs `B0` only through the head of a function, and `A1` and `A2` directly.
        all.extend(["struct Common { d: Deep }", "struct Deep;", "fn both() { head(); A1; A2 }"].map(String::from));
        all.push("struct Core;".into());
        let count = all.len();
        let head = "    pub safe fn head() -> B0;";
        let texts: Vec<&str> = all.iter().map(|text| text.as_str()).collect();
        let items = Items::new(texts.iter().copied().chain([head]).map(|text| ("", text)).collect(), vec!["Core"]);
        let found = |division| crates_of(&items, &texts, |i| i == count - 1, division);
        let (crate_of, crates) = found(Division { least: 100, most: 8 });
        assert_eq!(crates, 8);
        let of =
            |name: &str| crate_of[texts.iter().position(|t| t.split(['(', ' ', ';']).nth(1) == Some(name)).unwrap()];

        assert_eq!((of("Core"), of("Common"), of("Deep")), (CORE, BASE, BASE));
        assert!((0..40).all(|i| of(&format!("A{i}")) == of(&format!("B{i}")) && of(&format!("A{i}")) > BASE));
        assert!(["B0", "A1", "B2"].iter().all(|name| of(name) == of("both")));
        assert!((0..40).any(|i| of(&format!("A{i}")) != of("both")));
        assert!(crate_of.iter().all(|c| *c < BASE + 1 + 8));
        // A small program has one crate for all.
        let (crate_of, crates) = found(Division::USUAL);
        assert!(crates == 0 && crate_of.iter().all(|c| *c <= BASE));
    }
}
