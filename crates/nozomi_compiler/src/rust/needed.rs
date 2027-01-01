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
const RARE: [&str; 7] = ["i8", "i16", "u16", "f32", "i128", "u128", "isize"];
/// Those of them that the runtime itself only works with as Rust does.
const PLAIN: [&str; 3] = ["i128", "u128", "isize"];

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
    /// The same for a module, or for a `use` of a module or function.
    WithModule(&'a str),
    /// A trait: if the code that stays has its name, or calls one of its functions.
    WithCall(&'a str, Vec<(&'a str, Needs)>),
    /// `impl`s that a macro makes: if one of these traits stays.
    WithTrait(Vec<&'a str>),
    /// If all of these stay that are names of items.
    WithAll(Vec<&'a str>),
    /// Functions in a trait or an `impl`: if the item with this number stays, and any code there
    /// has one of these names.
    In(usize, Vec<&'a str>),
    /// An `impl` in a macro: if the item with this number stays, and this trait.
    ImplIn(usize, &'a str),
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
    /// `x::y`, or the name alone
    Module,
}

/// How code uses a word.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Use {
    Name,
    Method,
    Path,
    /// `fn x`
    Written,
    /// `x::y`
    Module,
}

impl Needs {
    fn has(self, found: Use) -> bool {
        match self {
            Needs::Name => matches!(found, Use::Name | Use::Path),
            Needs::Method => matches!(found, Use::Method | Use::Path),
            Needs::Path => found == Use::Path,
            Needs::Word => found != Use::Module,
            Needs::Module => matches!(found, Use::Module | Use::Name | Use::Path),
        }
    }
}

/// Which parts of the library the program doesn't need, and which part of the runtime it does. The
/// library's `types` are in `code`, and after them its `functions`, each one after another.
pub(super) fn needed(code: &str, types: &[Span], functions: &[Span], runtime: &str) -> (Vec<Span>, String) {
    let mut items: Vec<Item> = functions.iter().map(|at| function(&code[at.clone()])).collect();

    let mut implemented = HashSet::new();

    for at in types {
        add_items_of(&code[at.clone()], &mut items, &mut implemented);
    }

    let of_runtime = items.len();
    add_items_of(runtime, &mut items, &mut implemented);

    for item in &mut items {
        match &mut item.stays {
            // It is for types of the program, which name it.
            Stays::WithCall(name, functions) if !implemented.contains(name) => functions.clear(),
            _ => {}
        }
    }

    let mut named: HashMap<&str, Vec<(Needs, usize)>> = HashMap::new();
    let mut inside = vec![Vec::new(); items.len()];

    for (i, item) in items.iter().enumerate() {
        let mut add = |name, needs| named.entry(name).or_default().push((needs, i));

        match &item.stays {
            Stays::WithOne(names) => names.iter().for_each(|name| add(name, Needs::Name)),
            Stays::WithModule(name) => add(name, Needs::Module),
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
    let mut read = |text: &str, left: &mut Vec<usize>, is_item: bool| {
        let text = without_texts(text);
        let own = if is_item { own_names(&text) } else { HashSet::new() };

        for word in words(&text) {
            let Some((name, items)) = named.get_key_value(word) else { continue };
            let Some(found_as) = use_of(&text, word, &own) else { continue };

            if found.insert((*name, found_as)) {
                left.extend(items.iter().filter(|(needs, _)| needs.has(found_as)).map(|(_, i)| i));
            }
        }
    };
    let mut end = 0;

    for at in types.iter().chain(functions) {
        read(&code[end..at.start], &mut left, false);
        end = at.end;
    }

    read(&code[end..], &mut left, false);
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

            let text = items[i].text.concat();

            // Rust's own names are no names of items.
            if !text[before(&text)..].starts_with("use std::") {
                read(&text, &mut left, true);
            }
        }

        let is_item =
            |name: &str| named.get(name).is_some_and(|items| items.iter().any(|(needs, _)| *needs == Needs::Name));
        let is_there = |name: &&str| there.contains(name) || !is_item(name);
        let is_next = |i: &usize| match &items[*i].stays {
            Stays::WithAll(names) => !stays[*i] && names.iter().all(is_there),
            Stays::WithTrait(names) => !stays[*i] && names.iter().any(is_there),
            Stays::ImplIn(around, name) => !stays[*i] && stays[*around] && is_there(name),
            _ => false,
        };
        left.extend((0..items.len()).filter(is_next));
    }

    let in_order = |from: usize, to: usize, which: bool| {
        let items = items[from..to].iter().zip(&stays[from..to]).filter(|(_, stays)| **stays == which);
        let mut texts: Vec<&str> = items.flat_map(|(item, _)| item.text.iter().copied()).collect();
        texts.sort_unstable_by_key(|text| text.as_ptr());
        texts
    };
    let span = |text: &str| {
        let start = text.as_ptr() as usize - code.as_ptr() as usize;
        start..start + text.len()
    };
    let unneeded = in_order(0, of_runtime, false).into_iter().filter(|text| !text.is_empty()).map(span).collect();
    (unneeded, without_gaps(&in_order(of_runtime, items.len(), true).concat()))
}

/// One empty line where there are several, from before and after what is left out.
fn without_gaps(code: &str) -> String {
    let mut out = String::with_capacity(code.len());

    for line in code.split_inclusive('\n') {
        if !line.trim().is_empty() || !out.ends_with("\n\n") {
            out += line;
        }
    }

    out
}

/// Is this one of the types that every program gets? Types of the program have a number in their
/// names.
pub(super) fn is_core(definition: &str) -> bool {
    let names = ["String", "Vector", "Block", "Items"];
    words(definition).skip_while(|word| *word != "struct").nth(1).is_some_and(|name| names.contains(&name))
}

/// How `text` uses this word of it. These are no uses: a field, as in `x.size`, a name that gets a
/// type or a value, as in `size: 5`, the `$size` of a macro, and a variable of the function, which
/// is one of its `own` names.
fn use_of(text: &str, word: &str, own: &HashSet<&str>) -> Option<Use> {
    let start = word.as_ptr() as usize - text.as_ptr() as usize;
    let (before, after) = (&text[..start], text[start + word.len()..].trim_start());

    if before.ends_with('.') && !before.ends_with("..") {
        return (after.starts_with('(') || after.starts_with("::")).then_some(Use::Method);
    }

    let gets_some = after.starts_with(':') && !after.starts_with("::");

    if before.ends_with('$') || gets_some || ["fn ", "mod "].iter().any(|what| before.ends_with(what)) {
        return before.ends_with("fn ").then_some(Use::Written);
    }

    if after.starts_with("::") && !after.starts_with("::<") && word.starts_with(|c: char| c.is_ascii_lowercase()) {
        return Some(Use::Module);
    }

    if before.ends_with("::") {
        return Some(Use::Path);
    }

    let is_own = own.contains(word) && !after.starts_with(['(', '!']) && !after.starts_with("::");
    (!is_own).then_some(Use::Name)
}

/// The parameters and variables of an item.
fn own_names(text: &str) -> HashSet<&str> {
    let mut names = HashSet::new();
    let mut add = |pattern| names.extend(words(pattern).filter(|w| !w.starts_with(|c: char| c.is_ascii_uppercase())));

    for (at, _) in text.match_indices("let ") {
        add(text[at + 4..].split(['=', ':', ';']).next().unwrap_or_default());
    }

    for word in words(text) {
        let start = word.as_ptr() as usize - text.as_ptr() as usize;
        let after = text[start + word.len()..].trim_start();

        if after.starts_with(':') && !after.starts_with("::") && !text[..start].ends_with('$') {
            add(word);
        }
    }

    names
}

/// Spaces in place of comments and of what is in quotes, but for the names there, as in `"{size}"`.
fn without_texts(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut rest = code;

    while let Some(at) = rest.find(['"', '/', '\'']) {
        let (before, here) = rest.split_at(at);
        out += before;

        if here.starts_with("//") {
            rest = &here[here.find('\n').unwrap_or(here.len())..];
            continue;
        }

        // A character, or a lifetime.
        if let Some(after) = here.strip_prefix('\'') {
            let length = match after.strip_prefix('\\') {
                Some(escaped) => escaped.get(1..).and_then(|rest| rest.find('\'')).map(|at| at + 3),
                None => {
                    after.chars().next().filter(|c| after[c.len_utf8()..].starts_with('\'')).map(|c| c.len_utf8() + 1)
                }
            };
            out.push(' ');
            rest = &after[length.unwrap_or(0)..];
            continue;
        }

        let Some(after) = here.strip_prefix('"') else {
            out.push('/');
            rest = &here[1..];
            continue;
        };
        // `r#"…"#`
        let signs = before.len() - before.trim_end_matches('#').len();
        let is_raw = before[..before.len() - signs].ends_with('r')
            && !before[..before.len() - signs - 1].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let end = match is_raw {
            true => after.find(&format!("\"{}", "#".repeat(signs))),
            false => {
                let mut is_escaped = false;
                after.bytes().position(|b| {
                    let ends = b == b'"' && !is_escaped;
                    is_escaped = b == b'\\' && !is_escaped;
                    ends
                })
            }
        };
        let text = &after[..end.unwrap_or(after.len())];

        for part in text.split('{').skip(1) {
            let name = part.split(['}', ':']).next().unwrap_or_default();
            out.push(' ');
            out += if words(name).next() == Some(name) { name } else { "" };
        }

        out.push(' ');
        rest = after.get(text.len() + 1..).unwrap_or_default();
    }

    out + rest
}

/// The runtime without the numbers that nothing in the program names, in lists such as
/// `ints!(i8 i16 i32);`.
pub(super) fn without_rare_numbers(code: &str, runtime: &str) -> String {
    // Every number can become an `f32`.
    let others = |line: &&str| !is_list(line) && !is_for_f32(line) && !line.contains("to_f32");
    let others = without_texts(&runtime.lines().filter(others).collect::<Vec<_>>().join("\n"));
    // `x as i8` is for a function of Rust or the processor.
    let needs = |word: &str| !others[..word.as_ptr() as usize - others.as_ptr() as usize].ends_with(" as ");
    let named: HashSet<&str> = words(&others).filter(|word| RARE.contains(word) && needs(word)).collect();
    let is_named = |rare: &str| code.contains(rare) || named.contains(rare) && !PLAIN.contains(&rare);
    let unneeded: Vec<&str> = RARE.into_iter().filter(|rare| !is_named(rare)).collect();
    let mut out = String::with_capacity(runtime.len());

    for line in runtime.split_inclusive('\n').filter(|line| !is_for_f32(line) || !unneeded.contains(&"f32")) {
        if !is_list(line) {
            out += line;
            continue;
        }

        // The last one has no space after it.
        let without = |line: String, number: &&str| {
            let atomic = format!("{number} Atomic{}{}", number[..1].to_uppercase(), &number[1..]);
            [atomic.as_str(), number]
                .iter()
                .fold(line, |line, name| line.replace(&format!("{name} "), "").replace(&format!("{name})"), ")"))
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

/// And their traits to `implemented`.
fn add_items_of<'a>(runtime: &'a str, items: &mut Vec<Item<'a>>, implemented: &mut HashSet<&'a str>) {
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
    implemented.extend(found.iter().flat_map(|(text, _)| traits(text)));
    let declared = found.iter().filter_map(|(_, stays)| match stays {
        Stays::WithCall(name, _) => Some(*name),
        _ => None,
    });
    let declared: HashSet<&str> = declared.collect();

    for (text, stays) in found {
        add_item(text, stays, &declared, items);
    }
}

/// The functions of a trait or an `impl` are items too, if it could do without some of them: not
/// where it implements a trait of Rust. In a macro, each `impl` is one. All these are indented.
fn add_item<'a>(item: &'a str, stays: Stays<'a>, declared: &HashSet<&str>, items: &mut Vec<Item<'a>>) {
    let whole = items.len();
    items.push(Item { text: Vec::new(), stays });
    let mut lines = item.split_inclusive('\n').peekable();
    // The item that is around this line, and how far its functions are indented, if there can be
    // any here.
    let (mut around, mut level) = (whole, None);
    // All that is before `start` is in one of the items, and a function can start there.
    let (mut start, mut end) = (0, 0);

    while let Some(line) = lines.next() {
        end += line.len();
        let code = line.trim_start();
        let indent = line.len() - code.len();
        let mut ends = false;

        if level != Some(indent) {
            if code.starts_with('}') && level == Some(indent + 4) {
                ends = true;
                level = None;
            } else if level.is_none() && has_functions(code, declared) {
                level = Some(indent + 4);

                let closes = |line: &&str| line.len() - line.trim_start().len() == indent && !line.trim().is_empty();
                // The line that closes it can close the macro too.
                let is_alone = lines.clone().find(closes).is_some_and(|line| line.trim() == "}");

                if let (1.., true, Some(name)) = (indent, is_alone, traits(code).next()) {
                    around = items.len();
                    items.push(Item { text: Vec::new(), stays: Stays::ImplIn(whole, name) });
                }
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

            let text = &item[start..end];
            let names = words(text).zip(words(text).skip(1)).filter(|(word, _)| *word == "fn").map(|(_, name)| name);
            items.push(Item { text: vec![text], stays: Stays::In(around, names.collect()) });
            start = end;
            continue;
        }

        items[around].text.push(&item[start..end]);
        start = end;
        around = if ends { whole } else { around };
    }

    items[whole].text.push(&item[start..]);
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
        (Some("impl"), _) => Stays::WithAll(names(head)),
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
        (Some("const" | "static"), Some("_")) => Stays::WithAll(names(item)),
        (Some("static"), Some("mut")) => Stays::WithOne(after("mut").take(1).collect()),
        (Some("mod"), Some(name)) => Stays::WithModule(name),
        (Some("fn" | "struct" | "enum" | "type" | "const" | "static"), Some(name)) => Stays::WithOne(vec![name]),
        // `pub use decimals::nearest;`: a trait of Rust can be used without its name, but not a function.
        (Some("use"), from) if !item.contains(['{', '*']) => match words(item).last() {
            Some(name) if name.starts_with(|c: char| c.is_ascii_lowercase()) => Stays::WithModule(name),
            Some(name) if from != Some("std") => Stays::WithOne(vec![name]),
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

/// All words of it but those of modules.
fn names(code: &str) -> Vec<&str> {
    let is_module = |word: &&str| {
        let end = word.as_ptr() as usize - code.as_ptr() as usize + word.len();
        code[end..].starts_with("::") && word.starts_with(|c: char| c.is_ascii_lowercase())
    };
    words(code).filter(|word| !is_module(word)).collect()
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

    fn items_of(runtime: &str) -> Vec<Item<'_>> {
        let mut items = Vec::new();
        add_items_of(runtime, &mut items, &mut HashSet::new());
        items
    }

    fn stay(program: &str) -> Vec<String> {
        // Each item with the functions that are taken out of it.
        let runtime = needed(program, &[], &[], SOME).1;
        let items = items_of(&runtime);
        let whole =
            items.iter().enumerate().filter(|(_, item)| !matches!(item.stays, Stays::In(..) | Stays::ImplIn(..)));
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
        assert_eq!(needed(&code.concat(), &[], &library, runtime), (vec![library[1].clone()], runtime.into()));
    }

    #[test]
    fn a_number_that_nothing_names_is_in_no_list() {
        let runtime = "ints!(i8 i16 i32);\natomic_ints!(i8 AtomicI8 i16 AtomicI16 i32 AtomicI32 isize AtomicIsize);\n";
        let without = "ints!(i32);\natomic_ints!(i32 AtomicI32 );\n";
        assert_eq!(without_rare_numbers("", runtime), without);
        let with_i8 = "ints!(i8 i32);\natomic_ints!(i8 AtomicI8 i32 AtomicI32 );\n";
        assert_eq!(without_rare_numbers("5_i8", runtime), with_i8);
        let port = "fn port() -> i8 { 5 }\n";
        assert_eq!(without_rare_numbers("", &format!("{runtime}{port}")), format!("{with_i8}{port}"));

        // The runtime can work with these, and have a smaller one for the processor.
        let wide = "ints!(i8 i128 u128 isize);\nfn narrow(n: i128) -> Option<Self>;\nfn all(x: u8) { set(x as i8) }\n";
        assert_eq!(without_rare_numbers("", wide), wide.replace("i8 i128 u128 isize", ""));
        assert_eq!(without_rare_numbers("5_u128", wide), wide.replace("i8 i128 u128 isize", "u128 "));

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
            let mut all: Vec<&str> = items.iter().flat_map(|item| item.text.iter().copied()).collect();
            all.sort_by_key(|text| text.as_ptr());
            assert_eq!(all.concat(), source);

            for text in items.iter().map(|item| item.text.concat()) {
                let code = without_signs_in_texts(&text);
                let count = |signs: [char; 3]| code.matches(signs).count();
                assert_eq!(count(['(', '[', '{']), count([')', ']', '}']), "{text}");

                // A second one in it would stay with the first.
                let starts = text[before(&text)..].lines().filter(|line| line.starts_with(|c: char| c.is_alphabetic()));
                assert!(starts.count() <= 1 || text.starts_with("pub mod") || text.starts_with("mod"), "{text}");
            }
        }
    }

    fn without_signs_in_texts(code: &str) -> String {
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
        let all = needed("x.none::<Shelf>(); x.all(); x.put()", &[], &[], METHODS).1;
        assert_eq!(all, METHODS.replace("    fn twice(self) -> usize { 2 * self.all() }\n", ""));

        let twice = needed("8_u8.twice()", &[], &[], METHODS).1;
        assert!(twice.contains("    /// Each of them.\n    fn all(\n        self,\n    ) -> usize;\n"), "{twice}");
        assert!(twice.contains("        ) -> usize {\n            if self > 0"), "{twice}");
        assert!(
            twice.contains("const NAME: &'static str = stringify!($t);\n    }\n)* } }\ncounts!(u8 u16);\n"),
            "{twice}"
        );
        assert!(!["none", "Nothing", "nothing", "inline", "Shelf"].iter().any(|name| twice.contains(name)), "{twice}");

        // What a trait of Rust asks for stays, and so does what the program has for a trait.
        let shelf = needed("nz::Shelf(1).0", &[], &[], METHODS).1;
        assert!(shelf.contains("fn write_str") && !shelf.contains("fn put") && !shelf.contains("none"), "{shelf}");
        let own = needed("impl nz::Count for Mine { fn none() -> Mine { Mine } }", &[], &[], METHODS).1;
        assert!(own.contains("    fn none() -> Self;") && !own.contains("fn all"), "{own}");
    }

    #[test]
    fn an_impl_in_a_macro_needs_its_trait() {
        let runtime = "\
pub trait Count { fn count(&self); }
pub trait Paint { fn paint(&self); }
macro_rules! both { ($($t:ident)*) => { $(
    impl Count for $t {
        fn count(&self) {}
    }
    impl Paint for $t {
        fn paint(&self) { draw() }
    }
)* } }
both!(u8);
fn draw() {}
";
        let count = needed("1.count()", &[], &[], runtime).1;
        assert!(count.contains("    }\n)* } }\nboth!(u8);\n") && count.contains("impl Count for $t"), "{count}");
        assert!(!count.contains("Paint") && !count.contains("draw"), "{count}");
        assert_eq!(needed("1.count(); 1.paint()", &[], &[], runtime).1, runtime);
    }

    #[test]
    fn a_type_of_the_library_is_only_there_with_its_name() {
        let code = [
            "fn main() {}\n",
            "#[derive()]\nstruct Text {\n    bytes: u8,\n}\nimpl nz::Show for Text {\n    fn show(&self) {}\n}\n",
        ];
        let types = [code[0].len()..code.concat().len()];
        let runtime = "pub trait Show { fn show(&self); }\n";
        let unneeded = |main: &str| {
            let first = main.len();
            let spans = needed(&(main.to_string() + code[1]), &[first..first + code[1].len()], &[], runtime).0;
            spans.iter().map(|at| at.len()).sum::<usize>()
        };
        assert_eq!(unneeded(code[0]), types[0].len());
        assert_eq!(
            unneeded("fn main() { Text { bytes: 0 }; }\n"),
            code[1].find("impl").map(|at| code[1].len() - at).unwrap()
        );
        assert_eq!(unneeded("fn main() { Text { bytes: 0 }.show() }\n"), 0);
    }

    #[test]
    fn only_code_uses_a_name() {
        let code = r##"let a = "list {of} {width:>5} {} \" list"; // list
let b = r#"list "list" list"#; '"' list '\'' 'a list::<'b> / 2 "{{list}}""##;
        let list: Vec<&str> = code.match_indices("list").map(|(_, word)| word).collect();
        assert_eq!(list.len(), 9);
        // What is in `{{}}` is no name, but it does no harm to keep it.
        let left = without_texts(code);
        assert_eq!(
            words(&left).collect::<Vec<_>>(),
            ["let", "a", "of", "width", "let", "b", "r", "list", "a", "list", "b", "2", "list"]
        );

        for none in ["measure: 5", "x.measure", "$measure", "\"measure\"", "// measure()"] {
            assert_eq!(stay(none), [""; 0], "{none}");
        }

        let runtime =
            |function: &str| format!("fn all() {{ {function} }}\nfn of() {{}}\nmod of {{\n    fn a() {{}}\n}}\n");
        let has = |function: &str| {
            let runtime = needed("all()", &[], &[], &runtime(function)).1;
            [runtime.contains("fn of"), runtime.contains("mod of")]
        };
        assert_eq!(has("let of = 5; f(of)"), [false; 2]);
        assert_eq!(has("let of = of()"), [true, true]);
        assert_eq!(has("one!(of $of:ident)"), [true, true]);
        assert_eq!(has("let x: u8 = 5; f(of)"), [true, true]);
        assert_eq!(has("of::a()"), [false, true]);
    }

    #[test]
    fn an_impl_that_closes_its_macro_stays_in_it() {
        let runtime = "pub trait Count { fn count(&self); }\nmacro_rules! one { ($t:ident) => {\n    impl Count for $t {\n        fn count(&self) {}\n    } } }\none!(u8);\n";
        let items = items_of(runtime);
        assert!(!items.iter().any(|item| matches!(item.stays, Stays::ImplIn(..))), "{items:?}");
    }

    #[test]
    fn a_use_can_name_a_module_too() {
        let runtime =
            "use crate::decimals;\nuse std::fs;\nuse std::fmt::Write;\nfn show() { decimals::write(); fs::read() }\n";
        assert_eq!(needed("show()", &[], &[], runtime).1, runtime);
        assert_eq!(needed("", &[], &[], runtime).1, "use std::fmt::Write;\n");
    }

    #[test]
    fn what_is_left_out_leaves_no_gap() {
        let runtime = "fn one() {}\n\nfn two() {}\n\nfn three() {}\n\nfn four() {}\n";
        assert_eq!(needed("one(); four()", &[], &[], runtime).1, "fn one() {}\n\nfn four() {}\n");
    }
}
