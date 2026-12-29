//! A debug build compiles a program in pieces, and each piece is a crate: the runtime with the
//! types that it needs, the types of the program, some functions, what starts the program, and
//! the table of its calls. A piece only declares the functions of the others. So after a change
//! in a function, `rustc` compiles one small piece again, and the linker joins it with what it
//! made before.
//!
//! What has type parameters is with the types, because `rustc` makes it where it is used. An
//! `async` function gives a type without a name, so it can't be declared either: it is in one
//! piece with the functions that call it.

use super::needs::{names, words, Items, HEAD};
use super::parts::{file_name, number_of, LEAST_PART};
use super::{angled, Output, Printer, RUNTIME_SOURCES};
use crate::ast::Span;
use crate::core::{Function, Program};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::collections::BTreeSet;

/// The crate with the types.
pub const TYPES: &str = "nozomi_types";
/// The crate with the runtime, which the types need.
pub const CORE: &str = "nozomi_core";
/// The files of both, the first one of a crate last. That one has a number as the parts have,
/// for the table of calls.
pub const FILES_OF_CORE: [&str; 3] = ["nz.rs", "needed_by_core.rs", "part_1000.rs"];
pub const FILES_OF_TYPES: [&str; 2] = ["needed.rs", "part_1001.rs"];
/// The parts have smaller ones.
const FIRST_NUMBER: usize = 1000;
/// With more pieces than this, they get larger.
const MOST_PIECES: usize = 500;

const START_OF_CORE: &str = "#![allow(warnings)]
extern crate self as nozomi_types;
pub mod nz;
mod needed_by_core;
pub use needed_by_core::*;

";
const START_OF_TYPES: &str = "#![allow(warnings)]
extern crate self as nozomi_types;
pub use nozomi_core::*;
mod needed;
pub use needed::*;

";
const START_OF_PIECE: &str = "#![allow(warnings)]\nuse nozomi_types::*;\n\n";
const TABLES: &str = r#"
unsafe extern "Rust" {
    #[link_name = "nozomi.NAMES"]
    pub safe static NAMES: &'static [&'static str];
    #[link_name = "nozomi.FILES"]
    pub safe static FILES: &'static [&'static str];
    #[link_name = "nozomi.CALLS"]
    pub safe static CALLS: &'static [[u32; 6]];
    #[link_name = "nozomi.FROM_RUST"]
    pub safe static FROM_RUST: &'static [[u32; 7]];
}
"#;

/// The same program as `print` makes, in pieces.
pub fn print_apart<'a>(p: &'a Program, sources: &'a crate::link::Sources, copied: &'a HashSet<Span>) -> Output {
    let mut w = Printer::new(p, sources, copied);
    (w.has_parts, w.is_apart, w.open, w.root) = (true, true, "pub ", TYPES);
    let (functions, has_lanes) = w.types_and_functions();
    let place = w.pieces(&functions);
    let start_of_main = w.files.last().map_or(0, |f| f.1);

    if p.main.is_empty() {
        w.tests(p);
    } else {
        w.main(p);
    }

    let of_main = named(&w.numbers_of_functions(), &w.out[start_of_main..]).collect();
    let declared = w.declared_for(of_main, |i| place[i] != Place::Main);
    w.out.push_str(&declared);
    w.start_file(FILES_OF_CORE[0]);
    let start_of_runtime = w.out.len();
    w.runtime_of_program(has_lanes);
    w.needed(start_of_runtime, &place);
    w.start_file("calls.rs");
    w.table_of_calls();
    let files = std::mem::take(&mut w.files);
    let items = std::mem::take(&mut w.items);
    let mut output = w.output(files);
    output.needs = needs(&output, &items);
    output
}

/// For each piece beside the types, a number that stands for what it needs from there.
fn needs(output: &Output, items: &[Span]) -> HashMap<String, u64> {
    let files = output.files();
    // The first two files have all items.
    let types = &output.source[..output.files[2].1];
    let (mut texts, mut common) = (Vec::new(), Vec::new());
    let mut at = 0;

    for item in items {
        common.push(&types[at..item.start]);
        texts.push(&types[item.clone()]);
        at = item.end;
    }

    common.push(&types[at..]);

    for (name, text) in &files {
        if [FILES_OF_CORE[1], FILES_OF_TYPES[0]].contains(&name.as_str()) {
            // The same names are in the `link_name` lines.
            let lines = text.lines().filter(|line| !line.starts_with("    #[link_name"));
            let (own, others): (Vec<_>, Vec<_>) =
                lines.partition(|l| l.starts_with(HEAD) || l.starts_with("pub type "));
            texts.extend(own);
            common.extend(others);
        } else if name == FILES_OF_CORE[0] {
            common.push(text);
        }
    }

    let items = Items::new(texts, common);
    let is_shared = |name: &str| FILES_OF_CORE.contains(&name) || FILES_OF_TYPES.contains(&name);
    let parts = files.iter().filter(|(name, _)| !is_shared(name));
    parts.map(|(name, text)| (name.clone(), items.hash_for(text))).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Types,
    Main,
    Part,
}

impl<'a> Printer<'a> {
    /// Prints a type with all that belongs to it.
    pub(super) fn item(&mut self, print: impl FnOnce(&mut Self)) {
        let start = self.out.len();
        print(self);
        self.items.push(start..self.out.len());
    }

    fn start_file(&mut self, name: &str) {
        self.files.push((name.to_string(), self.out.len()));
    }

    /// Can another crate declare this function?
    pub(super) fn is_declarable(&self, f: &Function) -> bool {
        let is_open = |t: &str| !t.contains("impl ");
        let mut params = f.params.iter().enumerate();
        f.generics.is_empty()
            && !f.is_async
            && is_open(&self.returned(f))
            && params.all(|(i, (_, t))| is_open(&self.param_type(f, i, t)))
    }

    /// Puts each type and function into its piece.
    fn pieces(&mut self, functions: &[Span]) -> Vec<Place> {
        let text = std::mem::take(&mut self.out);
        let types = std::mem::take(&mut self.items);
        let start = functions.first().map_or(text.len(), |f| f.start);
        let texts: Vec<&str> = functions.iter().map(|f| &text[f.clone()]).collect();
        let numbers = self.numbers_of_functions();
        let calls: Vec<Vec<usize>> = texts.iter().map(|text| named(&numbers, text).collect()).collect();
        let all = self.program.fns.iter();
        self.heads = all.map(|f| self.is_declarable(f).then(|| self.declaration(f))).collect();
        let place = self.places(named(&numbers, &text[..start]).collect(), &calls);
        let heads = std::mem::take(&mut self.heads);
        let all_in = |wanted: Place| (0..functions.len()).filter(|i| place[*i] == wanted).collect::<Vec<_>>();

        // Between the types is what a Rust type needs to be shown. It has to be with the runtime.
        let ends = types.iter().map(|t| t.start).chain([start]);
        let between: Vec<Span> =
            [0].into_iter().chain(types.iter().map(|t| t.end)).zip(ends).map(|(a, b)| a..b).collect();
        let generic = all_in(Place::Types);
        let (types, spans) = (types.len(), types);
        let items: Vec<Span> = spans.into_iter().chain(generic.iter().map(|i| functions[*i].clone())).collect();
        let named = items.iter().map(|item| &text[item.clone()]).chain(heads.iter().flatten().map(|h| h.as_str()));
        let of_runtime = RUNTIME_SOURCES.into_iter().chain(between.iter().map(|b| &text[b.clone()]));
        let aliases: HashSet<String> = self.stored_types.borrow().iter().map(|(_, name, _)| name.clone()).collect();
        let all = Items::new(named.collect(), of_runtime.collect());
        let needed = all.for_all();

        let mut now_at = Vec::new();
        let mut put = |w: &mut Self, part: &Span| {
            now_at.push((part.clone(), w.out.len()));
            w.out.push_str(&text[part.clone()]);
        };

        for (is_core, root, start) in
            [(true, FILES_OF_CORE[2], START_OF_CORE), (false, FILES_OF_TYPES[1], START_OF_TYPES)]
        {
            self.start_file(root);
            self.out.push_str(start);

            if is_core {
                between.iter().for_each(|part| put(self, part));
            }

            for (i, item) in items.iter().enumerate().filter(|(i, _)| needed.contains(i) == is_core) {
                let start = self.out.len();
                let names = if i < types { names(&text[item.clone()]) } else { Vec::new() };

                // `rustc` counts the `impl`s of a module, and the names in the machine code have
                // that number, so each type has a module of its own. With `use super::*`, each
                // would have the names of all types in what `rustc` writes for other crates.
                if let Some(name) = names.first() {
                    let mut used: BTreeSet<&str> = all.names_in(&text[item.clone()]).collect();
                    used.extend(words(&text[item.clone()]).filter(|word| aliases.contains(*word)));
                    names.iter().for_each(|own| _ = used.remove(own));
                    let used: String = used.into_iter().map(|name| format!("{name}, ")).collect();
                    let head = format!("pub use of_{name}::*;\npub mod of_{name} {{\nuse super::{{nz, {used}}};\n");
                    self.out.push_str(&head);
                    put(self, item);
                    self.out.push_str("}\n");
                } else {
                    put(self, item);
                }

                self.items.push(start..self.out.len());
            }
        }

        self.heads = heads;
        let shares = (text.len() - start).div_ceil(MOST_PIECES).div_ceil(LEAST_PART);
        let groups = self.groups(&calls, functions, shares.next_power_of_two() * LEAST_PART);
        let mut taken = HashSet::new();

        for (named, group) in groups {
            let group: Vec<usize> = group.into_iter().filter(|i| place[*i] == Place::Part).collect();

            if group.is_empty() {
                continue;
            }

            let number = number_of(&self.program.fns[named].name) as usize % FIRST_NUMBER;
            let mut free = (number..FIRST_NUMBER).chain(0..number);
            let number = free.find(|n| taken.insert(*n)).expect("a program has fewer parts than numbers");
            self.start_file(&file_name(Some(number)));
            self.out.push_str(START_OF_PIECE);
            group.iter().for_each(|i| put(self, &functions[*i]));
            let named = group.iter().flat_map(|i| &calls[*i]).copied().collect();
            let declared = self.declared_for(named, |i| !group.contains(&i));
            self.out.push_str(&declared);
        }

        self.start_file("main.rs");
        self.out.push_str(START_OF_PIECE);
        all_in(Place::Main).iter().for_each(|i| put(self, &functions[*i]));
        now_at.sort_by_key(|(part, _)| (part.start, part.end));
        let (parts, now_at): (Vec<Span>, Vec<usize>) = now_at.into_iter().unzip();
        self.move_places(&parts, &now_at);
        place
    }

    /// Where each function has to be. The types call those in `left`, and each function some of
    /// the others.
    fn places(&self, mut left: Vec<usize>, calls: &[Vec<usize>]) -> Vec<Place> {
        let all = &self.program.fns;
        let is_declarable = |i: usize| self.heads[i].is_some();
        let mut place: Vec<Place> =
            all.iter().map(|f| if f.generics.is_empty() { Place::Part } else { Place::Types }).collect();
        // A type or a function beside the types can only call what is declarable, or there too.
        left.extend((0..all.len()).filter(|i| place[*i] == Place::Types).flat_map(|i| &calls[i]));

        while let Some(i) = left.pop() {
            if !is_declarable(i) && place[i] != Place::Types {
                place[i] = Place::Types;
                left.extend(&calls[i]);
            }
        }

        let is_nameless: Vec<bool> = (0..all.len()).map(|i| !is_declarable(i) && place[i] != Place::Types).collect();

        for i in 0..all.len() {
            let is_with_main =
                || all[i].name == self.program.main || is_nameless[i] || calls[i].iter().any(|f| is_nameless[*f]);

            if place[i] == Place::Part && is_with_main() {
                place[i] = Place::Main;
            }
        }

        place
    }

    /// Declares the functions that some code names, if they are elsewhere.
    fn declared_for(&self, named: BTreeSet<usize>, is_elsewhere: impl Fn(usize) -> bool) -> String {
        let all = named.into_iter().filter(|i| is_elsewhere(*i));
        let declared: String = all.filter_map(|i| self.heads[i].as_deref()).collect();
        format!("\nunsafe extern \"Rust\" {{\n{declared}}}\n")
    }

    fn declaration(&self, f: &Function) -> String {
        let params = f.params.iter().enumerate();
        let mut params: String = params.map(|(i, (n, t))| format!("{n}: {}, ", self.param_type(f, i, t))).collect();

        if self.program.refusing.contains(&f.name) {
            params.push_str("at: &str");
        }

        let (name, generics, given) = (&f.name, angled(&self.lifetimes(f)), self.returned(f));
        format!("    #[link_name = \"nozomi.{name}\"]\n    pub safe fn {name}{generics}({params}) -> {given};\n")
    }

    /// What the runtime and the types need from the other pieces.
    fn needed(&mut self, start_of_runtime: usize, place: &[Place]) {
        let [core, types] = [0..self.files[1].1, self.files[1].1..self.files[2].1].map(|part| &self.out[part]);
        let runtime = &self.out[start_of_runtime..];
        let numbers = self.numbers_of_functions();
        let of_core: BTreeSet<usize> = [core, runtime].iter().flat_map(|code| named(&numbers, code)).collect();
        let of_types = named(&numbers, types).filter(|i| !of_core.contains(i)).collect();
        let [for_core, for_types] =
            [of_core, of_types].map(|named| self.declared_for(named, |i| place[i] != Place::Types));

        self.start_file(FILES_OF_CORE[1]);
        self.out.push_str(&format!("use super::*;\n{for_core}{TABLES}"));
        self.facts();
        self.start_file(FILES_OF_TYPES[0]);
        self.out.push_str(&format!("use super::*;\n{for_types}"));
        self.name_stored_types();
    }

    pub(super) fn numbers_of_functions(&self) -> Numbers<'a> {
        self.program.fns.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect()
    }
}

/// The number of each function in the program.
pub(super) type Numbers<'a> = HashMap<&'a str, usize>;

/// The functions that a piece of code names.
pub(super) fn named<'a>(numbers: &'a Numbers, text: &'a str) -> impl Iterator<Item = usize> + 'a {
    words(text).filter_map(|word| numbers.get(word).copied())
}
