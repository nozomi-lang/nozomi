//! A debug build compiles a program in pieces, and each piece is a crate: the runtime with the
//! types that it needs, the types of the program, some functions, what starts the program, and
//! the table of its calls. A piece only declares the functions of the others. So after a change
//! in a function, `rustc` compiles one small piece again, and the linker joins it with what it
//! made before.
//!
//! What has type parameters is with the types, because `rustc` makes it where it is used. An
//! `async` function gives a type without a name, so it can't be declared either: it is in one
//! piece with the functions that call it.

use super::asked::Asked;
use super::beside::{crates_of, shared_crates, Division, FIRST_NUMBER, TYPES};
use super::lines::File;
use super::needs::{names, words, Items, HEAD};
use super::parts::{file_name, number_of, LEAST_PART};
use super::{angled, Output, Printer, RUNTIME_SOURCES};
use crate::ast::Span;
use crate::core::{Function, Program};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::collections::BTreeSet;

/// With more pieces than this, they get larger.
const MOST_PIECES: usize = 500;

const START_OF_PIECE: &str = "#![allow(warnings)]\nuse nozomi_types::*;\n\n";
const TABLES: &str = r#"
unsafe extern "Rust" {
    #[link_name = "nozomi.NAMES"]
    pub safe static NAMES: &'static [&'static str];
    #[link_name = "nozomi.FILES"]
    pub safe static FILES: &'static [&'static str];
    #[link_name = "nozomi.CALLS"]
    pub safe static CALLS: &'static [[u32; 7]];
    #[link_name = "nozomi.FROM_RUST"]
    pub safe static FROM_RUST: &'static [[u32; 8]];
}
"#;

/// The same program as `print` makes, in pieces.
pub fn print_apart<'a>(
    p: &'a Program,
    sources: &'a crate::link::Sources,
    copied: &'a HashSet<Span>,
    division: Division,
) -> Output {
    let mut w = Printer::new(p, sources, copied);
    (w.has_parts, w.is_apart, w.open, w.root) = (true, true, "pub ", TYPES);
    w.asked = Some(Asked::new(p, true));
    let (functions, has_lanes) = w.types_and_functions();
    let place = w.pieces(&functions, division);
    let start_of_main = w.files.last().map_or(0, |f| f.1);

    if p.main.is_empty() {
        w.tests(p);
    } else {
        w.main(p);
    }

    let of_main = named(&w.numbers_of_functions(), &w.out[start_of_main..]).collect();
    let declared = w.declared_for(of_main, |i| place[i] != Place::Main);
    w.out.push_str(&declared);
    w.start_file(&file_name(None));
    let start_of_runtime = w.out.len();
    w.runtime_of_program(has_lanes);
    w.needed(start_of_runtime, &place);
    w.start_file("calls.rs");
    w.lay_out(true);
    w.table_of_calls();
    let files = std::mem::take(&mut w.files);
    let items = std::mem::take(&mut w.items);
    let shared = std::mem::take(&mut w.below);
    let mut output = w.output(files);
    output.shared = shared;
    output.needs = needs(&output, &items);
    output
}

/// For each piece beside the types, a number that stands for what it needs from there.
fn needs(output: &Output, items: &[Span]) -> HashMap<String, u64> {
    let files = output.files_as_printed();
    // The first file of each shared crate. They have all items.
    let roots = output.shared.len();
    let types = &output.source[..output.files[roots].1];
    let (mut texts, mut common) = (Vec::new(), Vec::new());
    let mut at = 0;

    for item in items {
        // What moves to another crate has another name in the machine code.
        let root = output.files[..roots].iter().rfind(|(_, start)| *start <= item.start).expect("a file");
        common.push(&types[at..item.start]);
        texts.push((root.0.as_str(), &types[item.clone()]));
        at = item.end;
    }

    common.push(&types[at..]);

    for File { name, text, .. } in &files {
        if output.shared.iter().any(|of| of.needed() == name) {
            // The same names are in the `link_name` lines.
            let lines = text.lines().filter(|line| !line.starts_with("    #[link_name"));
            let (own, others): (Vec<_>, Vec<_>) = lines.partition(|l| l.starts_with(HEAD));
            texts.extend(own.into_iter().map(|line| ("", line)));
            common.extend(others);
        } else if *name == file_name(None) {
            common.push(text);
        }
    }

    let items = Items::new(texts, common);
    let is_shared = |name: &String| output.shared.iter().any(|of| of.files.contains(name));
    let parts = files.iter().filter(|file| !is_shared(&file.name));
    parts.map(|File { name, text, .. }| (name.clone(), items.hash_for(text))).collect()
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
    fn pieces(&mut self, functions: &[Span], division: Division) -> Vec<Place> {
        let all = self.program.fns.iter();
        self.heads = all.map(|f| self.is_declarable(f).then(|| self.declaration(f))).collect();
        let types = std::mem::take(&mut self.items);
        let end = self.out.len();
        let start = functions.first().map_or(end, |f| f.start);
        // The functions named these. What only the start of the program names comes later.
        let count = self.stored_types.borrow().len();
        let stored: Vec<Span> = (0..count).map(|i| self.stored_item(i)).collect();
        let text = std::mem::take(&mut self.out);
        let texts: Vec<&str> = functions.iter().map(|f| &text[f.clone()]).collect();
        let numbers = self.numbers_of_functions();
        let calls: Vec<Vec<usize>> = texts.iter().map(|text| named(&numbers, text).collect()).collect();
        let place = self.places(named(&numbers, &text[..start]).collect(), &calls);
        let heads = std::mem::take(&mut self.heads);
        let all_in = |wanted: Place| (0..functions.len()).filter(|i| place[*i] == wanted).collect::<Vec<_>>();

        // Between the types is what a Rust type needs to be shown. It has to be with the runtime.
        let ends = types.iter().map(|t| t.start).chain([start]);
        let between: Vec<Span> =
            [0].into_iter().chain(types.iter().map(|t| t.end)).zip(ends).map(|(a, b)| a..b).collect();
        let generic = all_in(Place::Types);
        let mut items = [types, stored].concat();
        let types = items.len();
        items.extend(generic.iter().map(|i| functions[*i].clone()));
        let texts: Vec<&str> = items.iter().map(|item| &text[item.clone()]).collect();
        let named = texts.iter().copied().chain(heads.iter().flatten().map(|h| h.as_str())).map(|text| ("", text));
        let of_runtime = RUNTIME_SOURCES.into_iter().chain(between.iter().map(|b| &text[b.clone()]));
        let all = Items::new(named.collect(), of_runtime.collect());
        let needed = all.for_all();
        let (crate_of, beside) = crates_of(&all, &texts, |i| needed.contains(&i), division);
        self.below = shared_crates(beside);

        let mut now_at = Vec::new();
        let mut put = |w: &mut Self, part: &Span| {
            now_at.push((part.clone(), w.out.len()));
            w.out.push_str(&text[part.clone()]);
        };

        for n in 0..self.below.len() {
            let (root, start) = (self.below[n].root().to_string(), self.below[n].start.clone());
            self.start_file(&root);
            self.out.push_str(&start);

            if n == 0 {
                between.iter().for_each(|part| put(self, part));
            }

            for (i, item) in items.iter().enumerate().filter(|(i, _)| crate_of[*i] == n) {
                let start = self.out.len();
                let names = if i < types { names(&text[item.clone()]) } else { Vec::new() };

                // `rustc` counts the `impl`s of a module, and the names in the machine code have
                // that number, so each type has a module of its own. With `use super::*`, each
                // would have the names of all types in what `rustc` writes for other crates.
                if let Some(name) = names.first() {
                    let mut used: BTreeSet<&str> = all.names_in(&text[item.clone()]).collect();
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
        let shares = (end - start).div_ceil(MOST_PIECES).div_ceil(LEAST_PART);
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

    /// Adds the struct for a kind of stored function to `out`: see `stored_type`.
    fn stored_item(&mut self, i: usize) -> Span {
        let start = self.out.len();
        self.out.push_str(&std::mem::take(&mut self.stored_types.borrow_mut()[i].2));
        start..self.out.len()
    }

    /// What the shared crates need from the other pieces. Each declares only what it needs itself,
    /// because two would have the same name for the others. What the runtime needs is for all.
    fn needed(&mut self, start_of_runtime: usize, place: &[Place]) {
        let numbers = self.numbers_of_functions();
        let of_runtime: Vec<usize> = named(&numbers, &self.out[start_of_runtime..]).collect();
        let mut of_core = BTreeSet::new();

        for n in 0..self.below.len() {
            let is_core = n == 0;
            let code = &self.out[self.files[n].1..self.files[n + 1].1];
            let mut functions: BTreeSet<usize> = named(&numbers, code).filter(|i| !of_core.contains(i)).collect();

            if is_core {
                functions.extend(&of_runtime);
                of_core = functions.clone();
            }

            let declared = self.declared_for(functions, |i| place[i] != Place::Types);
            let file = self.below[n].needed().to_string();
            self.start_file(&file);
            self.out.push_str(&format!("use super::*;\n{declared}"));

            if is_core {
                self.out.push_str(TABLES);
                self.facts();
            }
        }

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
