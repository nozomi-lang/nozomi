//! Leaves out what a program doesn't need of the runtime and of the library's functions. `rustc`
//! makes machine code only for what `main` reaches, but it checks all the rest too, and in a small
//! program that takes longest.
//!
//! An item stays if its name is anywhere in the code that stays, also in a text. An
//! `impl` stays if its trait and its type do: nobody can need it without them. So there may be
//! more than a program needs, but never less.
//!
//! In the runtime's files each item starts at the start of a line, and what is in it doesn't.

use super::needs::words;
use crate::ast::Span;
use nozomi_syntax::table::{HashMap, HashSet, New};

/// The numbers that few programs have. The runtime makes code for each kind of number.
const RARE: [&str; 4] = ["i8", "i16", "u16", "f32"];

#[derive(Debug)]
struct Item<'a> {
    /// With the comments and attributes before it.
    text: &'a str,
    stays: Stays<'a>,
}

#[derive(Debug)]
enum Stays<'a> {
    Always,
    /// If the code that stays has one of these names.
    WithOne(Vec<&'a str>),
    /// If all of these stay that are names of items.
    WithAll(Vec<&'a str>),
}

/// Which functions of the library the program needs, and the part of the runtime. The functions
/// are at `library` in `code`, one after another.
pub(super) fn needed(code: &str, library: &[Span], runtime: &str) -> (Vec<bool>, String) {
    let mut items: Vec<Item> = library.iter().map(|at| function(&code[at.clone()])).collect();
    items.extend(items_of(runtime));
    let mut named: HashMap<&str, Vec<usize>> = HashMap::new();

    for (i, item) in items.iter().enumerate() {
        if let Stays::WithOne(names) = &item.stays {
            names.iter().for_each(|name| named.entry(name).or_default().push(i));
        }
    }

    let mut stays = vec![false; items.len()];
    // Names that the code that stays has, and those of the items that do.
    let (mut found, mut there) = (HashSet::new(), HashSet::<&str>::new());
    let mut left: Vec<usize> = Vec::new();
    let mut read = |text, left: &mut Vec<usize>| {
        let new = words(text).filter(|word| named.contains_key(word) && found.insert(*word));
        new.for_each(|word| left.extend(&named[word]));
    };
    let mut end = 0;

    for at in library {
        read(&code[end..at.start], &mut left);
        end = at.end;
    }

    read(&code[end..], &mut left);
    left.extend((0..items.len()).filter(|i| matches!(items[*i].stays, Stays::Always)));

    while !left.is_empty() {
        while let Some(i) = left.pop() {
            if std::mem::replace(&mut stays[i], true) {
                continue;
            }

            if let Stays::WithOne(names) = &items[i].stays {
                there.extend(names);
            }

            let code = items[i].text.lines().filter(|line| !line.trim_start().starts_with("//"));
            code.for_each(|line| read(line, &mut left));
        }

        let is_there = |name: &&str| there.contains(name) || !named.contains_key(name);
        let is_next = |i: &usize| match &items[*i].stays {
            Stays::WithAll(names) => !stays[*i] && names.iter().all(is_there),
            _ => false,
        };
        left.extend((0..items.len()).filter(is_next));
    }

    let of_runtime = items.iter().zip(&stays).skip(library.len());
    let runtime = of_runtime.filter(|(_, stays)| **stays).map(|(item, _)| item.text).collect();
    stays.truncate(library.len());
    (stays, runtime)
}

/// The runtime without the numbers that nothing in the program names, in lists such as
/// `ints!(i8 i16 i32);`.
pub(super) fn without_rare_numbers(code: &str, runtime: &str) -> String {
    // Every number can become an `f32`.
    let is_named = |rare: &str| {
        let mut others = runtime.lines().filter(|line| !is_list(line) && !is_for_f32(line) && !line.contains("to_f32"));
        code.contains(rare) || others.any(|line| line.contains(rare))
    };
    let unneeded: Vec<&str> = RARE.into_iter().filter(|rare| !is_named(rare)).collect();
    let mut out = String::with_capacity(runtime.len());

    for line in runtime.split_inclusive('\n').filter(|line| !is_for_f32(line) || !unneeded.contains(&"f32")) {
        if !is_list(line) {
            out += line;
            continue;
        }

        let without = |line: String, number: &&str| {
            let atomic = format!("{number} Atomic{} ", number.to_uppercase());
            line.replace(&atomic, "").replace(&format!("{number} "), "")
        };
        out += &unneeded.iter().fold(line.to_string(), without);
    }

    out
}

/// A call of a macro in one line, which makes no function by itself.
fn is_list(line: &str) -> bool {
    let is_name = |name: &str| name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    let call = line.split_once('!').filter(|(name, _)| is_name(name) && *name != "macro_rules");
    call.is_some_and(|(_, rest)| rest.trim_end().ends_with([';', '}']) && !rest.contains("fn "))
}

fn is_for_f32(line: &str) -> bool {
    line.starts_with("impl Float for f32 ")
}

/// One of the library, which can have its rest in a second one.
fn function(text: &str) -> Item<'_> {
    let names = words(text).zip(words(text).skip(1)).filter(|(word, _)| *word == "fn").map(|(_, name)| name);
    Item { text, stays: Stays::WithOne(names.collect()) }
}

fn items_of(runtime: &str) -> Vec<Item<'_>> {
    let mut items = Vec::new();
    let mut lines = runtime.split_inclusive('\n').peekable();
    // Macros that make a function for each word that they get.
    let mut makers = HashSet::new();
    let (mut start, mut end) = (0, 0);

    while let Some(line) = lines.next() {
        end += line.len();

        if is_before_item(line) {
            continue;
        }

        // The items of such a module aren't indented.
        let has_inside = lines.peek().is_some_and(|next| next.starts_with(' '));
        let is_around = is_module(line) && !has_inside;
        let mut is_open = has_inside || !is_around && !is_whole(line);

        while let Some(line) = lines.next_if(|_| is_open) {
            end += line.len();
            is_open = !line.starts_with(['}', ')', ']']) || !is_whole(line);
        }

        let text = &runtime[start..end];
        let stays = if is_around { Stays::Always } else { stays(&text[before(text)..], &mut makers) };
        items.push(Item { text, stays });
        start = end;
    }

    items.push(Item { text: &runtime[start..], stays: Stays::Always });
    items
}

/// A comment, or an attribute in a line of its own.
fn is_before_item(line: &str) -> bool {
    line.starts_with("//") || line.starts_with("#[") && line.trim_end().ends_with(']')
}

/// How long the lines before the item are.
fn before(text: &str) -> usize {
    text.split_inclusive('\n').take_while(|line| is_before_item(line)).map(str::len).sum()
}

fn is_module(line: &str) -> bool {
    line.trim_end().ends_with('{') && words(line).find(|word| !["pub", "super"].contains(word)) == Some("mod")
}

/// Does the line end an item, or have all of it?
fn is_whole(line: &str) -> bool {
    let code = line.split_once(" // ").map_or(line, |(code, _)| code).trim_end();
    code.is_empty() || code.ends_with(['}', ';', ')'])
}

fn stays<'a>(item: &'a str, makers: &mut HashSet<&'a str>) -> Stays<'a> {
    let head = item.split('{').next().unwrap_or(item);
    let after = |keyword: &'static str| {
        let next = words(item).zip(words(item).skip(1)).filter(move |(word, _)| *word == keyword);
        next.map(|(_, name)| name)
    };

    let mut code = item;

    // `#[inline] fn`
    while let Some((_, after)) = code.strip_prefix("#[").and_then(|code| code.split_once(']')) {
        code = after.trim_start();
    }

    let mut all = words(code).skip_while(|word| ["pub", "super", "unsafe", "async"].contains(word));

    match (all.next(), all.next()) {
        (Some("impl"), _) => Stays::WithAll(words(head).collect()),
        // Whoever calls a method of a trait may not name the trait.
        (Some("trait"), Some(name)) => Stays::WithOne([name].into_iter().chain(after("fn")).collect()),
        (Some("macro_rules"), Some(name)) => {
            if item.contains("fn $") {
                makers.insert(name);
            }

            Stays::WithOne(vec![name])
        }
        (Some("const" | "extern"), _) if words(head).any(|word| word == "fn") => {
            Stays::WithOne(after("fn").take(1).collect())
        }
        (Some("const" | "static"), Some("_")) => Stays::Always,
        (Some("static"), Some("mut")) => Stays::WithOne(after("mut").take(1).collect()),
        (Some("fn" | "struct" | "enum" | "type" | "const" | "static" | "mod"), Some(name)) => {
            Stays::WithOne(vec![name])
        }
        (Some(name), _) if makers.contains(name) => {
            let functions: Vec<&str> = after("fn").collect();
            let all = || words(item).skip(1).collect();
            Stays::WithOne(if functions.is_empty() { all() } else { functions })
        }
        _ => Stays::Always,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOME: &str = "
/// Reads.
#[inline]
pub fn read(
    x: &Shelf,
) -> usize {
    look(x)
}
fn look(x: &Shelf) -> usize { x.0 }
pub struct Shelf(usize);
impl Shelf { fn put(&mut self) {} }
impl Clone for Shelf { fn clone(&self) -> Self { Shelf(self.0) } }

pub trait Paint {
    fn paint(&self);
}
impl Paint for Shelf { fn paint(&self) {} }
impl<T> Paint for Box<T> { fn paint(&self) {} }
macro_rules! stops { ($(pub fn $f:ident $x:tt $body:block)*) => { $(pub fn $f $x $body)* } }
stops! {
    pub fn stop(at: &str) { panic!(\"{at}\") }
}
macro_rules! makes { ($($name:ident)*) => { $(pub fn $name() {})* } }
makes!(one two);
";

    fn stay(program: &str) -> Vec<String> {
        let named = |item: &Item| words(&item.text[before(item.text)..]).take(4).collect::<Vec<_>>().join(" ");
        items_of(&needed(program, &[], SOME).1).iter().map(named).filter(|name| !name.is_empty()).collect()
    }

    #[test]
    fn a_name_brings_all_that_it_needs() {
        let shelf = ["pub struct Shelf usize", "impl Shelf fn put", "impl Clone for Shelf"];
        assert_eq!(stay("fn main() {}"), [""; 0]);
        assert_eq!(stay("nz::Shelf(1)"), shelf);
        assert_eq!(stay("read(x)")[..2], ["pub fn read x", "fn look x Shelf"]);
        assert_eq!(stay("read(x)")[2..], shelf);
        assert_eq!(stay("x.paint()"), ["pub trait Paint fn", "impl T Paint for"]);
        assert_eq!(stay("nz::Shelf(1).paint()").len(), 6);
    }

    #[test]
    fn the_runtime_and_the_library_need_each_other() {
        let runtime = "pub fn draw() { crate::string_push() }\npub fn write() {}\n";
        let code = ["fn main() { nz::draw() }\n", "fn string_push() { nz::write() }\n", "fn string_pop() {}\n"];
        let second = code[0].len() + code[1].len();
        let library = [code[0].len()..second, second..second + code[2].len()];
        assert_eq!(needed(&code.concat(), &library, runtime), (vec![true, false], runtime.into()));
    }

    #[test]
    fn a_number_that_nothing_names_is_in_no_list() {
        let runtime = "ints!(i8 i16 i32);\natomic_ints!(i8 AtomicI8 i16 AtomicI16 i32 AtomicI32);\n";
        let without = "ints!(i32);\natomic_ints!(i32 AtomicI32);\n";
        assert_eq!(without_rare_numbers("", runtime), without);
        let with_i8 = "ints!(i8 i32);\natomic_ints!(i8 AtomicI8 i32 AtomicI32);\n";
        assert_eq!(without_rare_numbers("5_i8", runtime), with_i8);
        let port = "fn port() -> i8 { 5 }\n";
        assert_eq!(without_rare_numbers("", &format!("{runtime}{port}")), format!("{with_i8}{port}"));

        let floats = "floats!(f32 f64);\nimpl Float for f32 { }\nfn to_f32(self) -> f32;\n";
        assert_eq!(without_rare_numbers("", floats), "floats!(f64);\nfn to_f32(self) -> f32;\n");
        assert_eq!(without_rare_numbers("x: f32", floats), floats);
    }

    #[test]
    fn a_macro_can_make_functions() {
        assert_eq!(stay("nz::two()")[1], "makes one two");
        assert_eq!(stay("nz::stop()")[1], "stops pub fn stop");
    }

    #[test]
    fn items_of_the_runtime_are_whole() {
        for source in super::super::RUNTIME_SOURCES {
            let items = items_of(source);
            assert_eq!(items.iter().map(|item| item.text).collect::<String>(), source);

            for item in items {
                let code = without_texts(item.text);
                let count = |signs: [char; 3]| code.matches(signs).count();
                assert_eq!(count(['(', '[', '{']), count([')', ']', '}']), "{}", item.text);
            }
        }
    }

    fn without_texts(code: &str) -> String {
        let mut out = String::new();

        for line in code.lines().map(|line| line.split("// ").next().unwrap_or(line)) {
            let mut rest = line.replace("\\\\", "").replace("\\\"", "").replace("'\"'", "");

            while let Some((before, (_, after))) = rest.split_once('"').and_then(|(a, b)| Some((a, b.split_once('"')?)))
            {
                rest = format!("{before}{after}");
            }

            let signs = ["'{'", "'}'", "'('", "')'", "'['", "']'"];
            out += &signs.iter().fold(rest, |rest, sign| rest.replace(sign, ""));
        }

        out
    }
}
