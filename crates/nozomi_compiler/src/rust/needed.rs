//! Leaves out what a program doesn't need of the runtime and of the library's functions. `rustc`
//! makes machine code only for what `main` reaches, but it checks all the rest too, and in a small
//! program that takes longest.
//!
//! An item stays if its name is anywhere in the code that stays, also in a text, and a trait if
//! one of its methods is called. An `impl` stays if its trait and its type do: nobody can need it
//! without them. Of a trait of the runtime, and of a type's own functions, only those stay whose
//! name is there. So there may be more than a program needs, but never less.
//!
//! In the runtime's files each item starts at the start of a line, and what is in it doesn't.

use super::needs::words;
use crate::ast::Span;
use nozomi_syntax::table::{HashMap, HashSet, New};

/// The numbers that few programs have. The runtime makes code for each kind of number.
const RARE: [&str; 4] = ["i8", "i16", "u16", "f32"];

#[derive(Debug)]
struct Item<'a> {
    /// With the comments and attributes before it, but without the functions that are items
    /// themselves. Those are between these parts.
    text: Vec<&'a str>,
    stays: Stays<'a>,
}

#[derive(Debug)]
enum Stays<'a> {
    Always,
    /// If the code that stays has one of these names.
    WithOne(Vec<&'a str>),
    /// A trait: if the code that stays has its name, or calls one of its functions.
    WithCall(&'a str, Vec<(&'a str, Needs)>),
    /// `impl`s that a macro makes: if one of these traits stays.
    WithTrait(Vec<&'a str>),
    /// If all of these stay that are names of items.
    WithAll(Vec<&'a str>),
    /// Functions in a trait or an `impl`: if the item with this number stays, and any code there
    /// has one of these names.
    In(usize, Vec<&'a str>),
}

/// Which use of its name an item needs to stay.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Needs {
    /// `x` or `nz::x`
    Name,
    /// `a.x()` or `T::x`
    Method,
    /// `T::x`, for a function of a trait without `self`
    Path,
    /// Any of these, or `fn x`: an `impl` has to have what its trait has.
    Word,
}

/// How code uses a word.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Use {
    Name,
    Method,
    Path,
    /// `fn x`
    Written,
}

impl Needs {
    fn has(self, found: Use) -> bool {
        match self {
            Needs::Name => matches!(found, Use::Name | Use::Path),
            Needs::Method => matches!(found, Use::Method | Use::Path),
            Needs::Path => found == Use::Path,
            Needs::Word => true,
        }
    }
}

/// Which functions of the library the program needs, and the part of the runtime. The functions
/// are at `library` in `code`, one after another.
pub(super) fn needed(code: &str, library: &[Span], runtime: &str) -> (Vec<bool>, String) {
    let mut items: Vec<Item> = library.iter().map(|at| function(&code[at.clone()])).collect();
    items.extend(items_of(runtime, library.len()));
    let mut named: HashMap<&str, Vec<(Needs, usize)>> = HashMap::new();
    let mut inside = vec![Vec::new(); items.len()];

    for (i, item) in items.iter().enumerate() {
        let mut add = |name, needs| named.entry(name).or_default().push((needs, i));

        match &item.stays {
            Stays::WithOne(names) => names.iter().for_each(|name| add(name, Needs::Name)),
            Stays::WithCall(name, functions) => {
                add(name, Needs::Name);
                functions.iter().for_each(|(name, needs)| add(name, *needs));
            }
            Stays::In(around, names) => {
                inside[*around].push(i);
                names.iter().for_each(|name| add(name, Needs::Word));
            }
            _ => {}
        }
    }

    let mut stays = vec![false; items.len()];
    // Names that the code that stays has, and those of the items that do.
    let (mut found, mut there) = (HashSet::new(), HashSet::<&str>::new());
    // Functions whose name is there, before what is around them.
    let mut is_named = vec![false; items.len()];
    let mut left: Vec<usize> = Vec::new();
    let mut read = |text, left: &mut Vec<usize>| {
        for word in words(text) {
            let (Some(items), Some(found_as)) = (named.get(word), use_of(text, word)) else { continue };

            if found.insert((word, found_as)) {
                left.extend(items.iter().filter(|(needs, _)| needs.has(found_as)).map(|(_, i)| i));
            }
        }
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
            is_named[i] = true;

            if stays[i] || matches!(items[i].stays, Stays::In(around, _) if !stays[around]) {
                continue;
            }

            stays[i] = true;
            left.extend(inside[i].iter().filter(|i| is_named[**i]));

            match &items[i].stays {
                Stays::WithOne(names) => there.extend(names),
                Stays::WithCall(name, _) => _ = there.insert(name),
                _ => {}
            }

            let lines = items[i].text.iter().flat_map(|text| text.lines());
            lines.filter(|line| !line.trim_start().starts_with("//")).for_each(|line| read(line, &mut left));
        }

        let is_item =
            |name: &str| named.get(name).is_some_and(|items| items.iter().any(|(needs, _)| *needs == Needs::Name));
        let is_there = |name: &&str| there.contains(name) || !is_item(name);
        let is_next = |i: &usize| match &items[*i].stays {
            Stays::WithAll(names) => !stays[*i] && names.iter().all(is_there),
            Stays::WithTrait(names) => !stays[*i] && names.iter().any(is_there),
            _ => false,
        };
        left.extend((0..items.len()).filter(is_next));
    }

    let of_runtime = items.iter().zip(&stays).skip(library.len()).filter(|(_, stays)| **stays);
    let mut texts: Vec<&str> = of_runtime.flat_map(|(item, _)| item.text.iter().copied()).collect();
    texts.sort_unstable_by_key(|text| text.as_ptr());
    stays.truncate(library.len());
    (stays, texts.concat())
}

/// How `text` uses this word of it. A field, as in `x.size`, is no use, and `size::of` is in a
/// module.
fn use_of(text: &str, word: &str) -> Option<Use> {
    let start = word.as_ptr() as usize - text.as_ptr() as usize;
    let (before, after) = (&text[..start], text[start + word.len()..].trim_start());

    if before.ends_with('.') && !before.ends_with("..") {
        return (after.starts_with('(') || after.starts_with("::")).then_some(Use::Method);
    }

    let is_module = after.starts_with("::") && !after.starts_with("::<");

    Some(match before {
        _ if before.ends_with("fn ") => Use::Written,
        _ if before.ends_with("::") && !is_module => Use::Path,
        _ => Use::Name,
    })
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
    Item { text: vec![text], stays: Stays::WithOne(names.collect()) }
}

/// The first one gets the number `first`.
fn items_of(runtime: &str, first: usize) -> Vec<Item<'_>> {
    let mut found = Vec::new();
    let mut lines = runtime.split_inclusive('\n').peekable();
    // Macros that make functions for the words that they get, or only `impl`s of these traits.
    let mut makers = HashMap::new();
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
        found.push((text, stays));
        start = end;
    }

    found.push((&runtime[start..], Stays::Always));
    let implemented: HashSet<&str> = found.iter().flat_map(|(text, _)| traits(text)).collect();
    let declared = found.iter().filter_map(|(_, stays)| match stays {
        Stays::WithCall(name, _) => Some(*name),
        _ => None,
    });
    let declared: HashSet<&str> = declared.collect();
    let mut items = Vec::new();

    for (text, mut stays) in found {
        match &mut stays {
            // It is for types of the program, which name it.
            Stays::WithCall(name, functions) if !implemented.contains(name) => functions.clear(),
            _ => {}
        }

        let (around, functions) = functions_of(text, &declared);
        let number = first + items.len();
        items.push(Item { text: around, stays });
        items.extend(functions.into_iter().map(|text| {
            let names = words(text).zip(words(text).skip(1)).filter(|(word, _)| *word == "fn").map(|(_, name)| name);
            Item { text: vec![text], stays: Stays::In(number, names.collect()) }
        }));
    }

    items
}

/// Takes the functions out of each trait and `impl` in an item that could do without some of them:
/// not where it implements a trait of Rust. In a macro these are indented.
fn functions_of<'a>(item: &'a str, declared: &HashSet<&str>) -> (Vec<&'a str>, Vec<&'a str>) {
    let (mut around, mut functions) = (Vec::new(), Vec::new());
    let mut lines = item.split_inclusive('\n').peekable();
    // How far the functions are indented, if there can be any here.
    let mut level = None;
    // All that is before `start` is in one of the lists, and a function can start there.
    let (mut start, mut end) = (0, 0);

    while let Some(line) = lines.next() {
        end += line.len();
        let code = line.trim_start();
        let indent = line.len() - code.len();

        if level != Some(indent) {
            if code.starts_with('}') {
                level = None;
            } else if has_functions(code, declared) {
                level = Some(indent + 4);
            }
        } else if is_before_item(code) {
            continue;
        } else if is_function(code) {
            let is_inside = |line: &str| line.len() - line.trim_start().len() > indent;
            let mut is_open = lines.peek().is_some_and(|next| is_inside(next)) || !is_whole(line);

            while let Some(line) = lines.next_if(|_| is_open) {
                end += line.len();
                is_open = is_inside(line) || !line.trim_start().starts_with(['}', ')', ']']) || !is_whole(line);
            }

            functions.push(&item[start..end]);
            start = end;
            continue;
        }

        around.push(&item[start..end]);
        start = end;
    }

    around.push(&item[start..]);
    (around, functions)
}

/// Is this the first line of a trait, or of an `impl` that isn't for a trait of Rust?
fn has_functions(line: &str, declared: &HashSet<&str>) -> bool {
    let mut words = words(line).skip_while(|word| ["pub", "super", "unsafe"].contains(word));
    let is_own = || !line.contains(" for ") || traits(line).next().is_some_and(|name| declared.contains(name));
    line.trim_end().ends_with('{')
        && match words.next() {
            Some("trait") => true,
            Some("impl") => is_own(),
            _ => false,
        }
}

/// Does a function start in this line? It can have `#[inline]` before it.
fn is_function(mut line: &str) -> bool {
    while let Some((_, after)) = line.strip_prefix("#[").and_then(|line| line.split_once(']')) {
        line = after.trim_start();
    }

    let before = ["pub", "super", "crate", "unsafe", "async", "const"];
    words(line).find(|word| !before.contains(word)) == Some("fn")
}

/// The traits that this code implements: `Show` in `impl<T: Show> nz::Show for Vector<T>`.
fn traits(code: &str) -> impl Iterator<Item = &str> {
    let heads = code.split("impl").skip(1).filter_map(|rest| rest.split('{').next()?.split_once(" for "));
    heads.filter_map(|(head, _)| words(head.rsplit("> ").next()?.split('<').next()?).last())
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

fn stays<'a>(item: &'a str, makers: &mut HashMap<&'a str, Vec<&'a str>>) -> Stays<'a> {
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
        (Some("trait"), Some(name)) => {
            let functions = item.split("fn ").skip(1).filter_map(|function| {
                let mut head = words(function.split(['{', ';']).next()?);
                let name = head.next()?;
                Some((name, if head.any(|word| word == "self") { Needs::Method } else { Needs::Path }))
            });
            Stays::WithCall(name, functions.collect())
        }
        (Some("macro_rules"), Some(name)) => {
            if item.contains("fn $") {
                makers.insert(name, Vec::new());
            } else if traits(item).next().is_some() {
                // It can call another one of these.
                let of_others = words(item).filter_map(|word| makers.get(word)).flatten().copied();
                let all = traits(item).chain(of_others).collect();
                makers.insert(name, all);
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
        // `pub use decimals::nearest;`: a trait can be used without its name, but not a function.
        (Some("use"), _) if !item.contains(['{', '*']) => match words(item).last() {
            Some(name) if name.starts_with(|c: char| c.is_ascii_lowercase()) => Stays::WithOne(vec![name]),
            _ => Stays::Always,
        },
        (Some(name), _) if makers.get(name).is_some_and(|traits| !traits.is_empty()) => {
            Stays::WithTrait(makers[name].clone())
        }
        (Some(name), _) if makers.contains_key(name) => {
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
pub trait Sized { fn size<A, B>(&self) -> usize; fn least() -> usize { 0 } }
macro_rules! sized { ($($t:ident)*) => { $(impl Sized for $t { fn size(&self) -> usize { measure() } })* } }
sized! { u8 u64 }
fn measure() -> usize { 8 }
pub trait Whole { fn half(&self) -> Self; }
macro_rules! whole { ($($t:ident)*) => { $(sized!($t); impl Whole for $t { fn half(&self) -> Self { self / 2 } })* } }
whole! { u16 }
/// Only programs have such types.
pub trait Length { fn nanos(&self) -> u64; }
impl<T> Paint for Box<T> { fn paint(&self) {} }
macro_rules! stops { ($(pub fn $f:ident $x:tt $body:block)*) => { $(pub fn $f $x $body)* } }
stops! {
    pub fn stop(at: &str) { panic!(\"{at}\") }
}
macro_rules! makes { ($($name:ident)*) => { $(pub fn $name() {})* } }
makes!(one two);
";

    fn stay(program: &str) -> Vec<String> {
        // Each item with the functions that are taken out of it.
        let runtime = needed(program, &[], SOME).1;
        let items = items_of(&runtime, 0);
        let whole = items.iter().enumerate().filter(|(_, item)| !matches!(item.stays, Stays::In(..)));
        let named = whole.map(|(i, item)| {
            let inside = items.iter().filter(|other| matches!(other.stays, Stays::In(around, _) if around == i));
            let text: String = item.text.iter().copied().chain(inside.flat_map(|other| other.text.clone())).collect();
            words(&text[before(&text)..]).take(4).collect::<Vec<_>>().join(" ")
        });
        named.filter(|name| !name.is_empty()).collect()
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

    /// A word can be a variable, a field or a module too.
    #[test]
    fn only_a_call_needs_a_method_and_never_a_function() {
        let sized = [
            "pub trait Sized fn",
            "macro_rules sized t ident",
            "sized u8 u64",
            "fn measure usize 8",
            // Its macro makes `Sized` for `u16` too.
            "pub trait Whole fn",
            "macro_rules whole t ident",
            "whole u16",
        ];
        assert_eq!(stay("8_u64.size()"), sized);
        assert_eq!(stay("8_u64.size::<u8>()"), sized);
        assert_eq!(stay("sizes.map(nz::Sized::size)"), sized);
        assert_eq!(stay("lens.map(T::size)"), sized);
        assert_eq!(stay("T::least()"), sized);

        for other in [
            "let size = 5",
            "x.least()",
            "fn measure(x: u8)",
            "x.size",
            "size::of()",
            "std::size::Of",
            "x.measure()",
            "a.read(b)",
            "x.nanos()",
        ] {
            assert_eq!(stay(other), [""; 0], "{other}");
        }

        assert_eq!(stay("0..measure()"), ["fn measure usize 8"]);
        assert_eq!(stay("impl nz::Length for Duration {}"), ["pub trait Length fn"]);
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
            let items = items_of(source, 0);
            let mut all: Vec<&str> = items.iter().flat_map(|item| item.text.iter().copied()).collect();
            all.sort_by_key(|text| text.as_ptr());
            assert_eq!(all.concat(), source);

            for text in items.iter().map(|item| item.text.concat()) {
                let code = without_texts(&text);
                let count = |signs: [char; 3]| code.matches(signs).count();
                assert_eq!(count(['(', '[', '{']), count([')', ']', '}']), "{text}");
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

    const METHODS: &str = "
pub trait Count: Copy {
    /// Each of them.
    fn all(
        self,
    ) -> usize;
    fn twice(self) -> usize { 2 * self.all() }
    #[inline]
    fn none() -> Self;
    const NAME: &'static str;
}
macro_rules! counts { ($($t:ident)*) => { $(
    impl Count for $t {
        fn all(
            self,
        ) -> usize {
            if self > 0 { self as usize } else { 0 }
        }
        // Nothing.
        #[inline(always)] fn none() -> Self { nothing() as $t }
        const NAME: &'static str = stringify!($t);
    }
)* } }
counts!(u8 u16);
fn nothing() -> u8 { 0 }
pub struct Shelf(usize);
impl Shelf {
    pub fn put(&mut self) { self.0 += 1 }

    pub const fn none() -> Self { Shelf(0) }
}
impl std::fmt::Write for Shelf {
    fn write_str(&mut self, text: &str) -> std::fmt::Result { Ok(()) }
}
";

    #[test]
    fn only_the_functions_stay_whose_names_are_there() {
        let all = needed("x.none::<Shelf>(); x.all(); x.put()", &[], METHODS).1;
        assert_eq!(all, METHODS.replace("    fn twice(self) -> usize { 2 * self.all() }\n", ""));

        let twice = needed("8_u8.twice()", &[], METHODS).1;
        assert!(twice.contains("    /// Each of them.\n    fn all(\n        self,\n    ) -> usize;\n"), "{twice}");
        assert!(twice.contains("        ) -> usize {\n            if self > 0"), "{twice}");
        assert!(
            twice.contains("const NAME: &'static str = stringify!($t);\n    }\n)* } }\ncounts!(u8 u16);\n"),
            "{twice}"
        );
        assert!(!["none", "Nothing", "nothing", "inline", "Shelf"].iter().any(|name| twice.contains(name)), "{twice}");

        // What a trait of Rust asks for stays, and so does what the program has for a trait.
        let shelf = needed("nz::Shelf(1).0", &[], METHODS).1;
        assert!(shelf.contains("fn write_str") && !shelf.contains("fn put") && !shelf.contains("none"), "{shelf}");
        let own = needed("impl nz::Count for Mine { fn none() -> Mine { Mine } }", &[], METHODS).1;
        assert!(own.contains("    fn none() -> Self;") && !own.contains("fn all"), "{own}");
    }
}
