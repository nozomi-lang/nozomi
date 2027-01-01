//! What a crate has: its items by number, and the public path of each. `rustdoc.rs` wrote it.

use super::rustdoc::Shown;
use crate::json::{parse_nested, Json};
use nozomi_syntax::table::{HashMap, New, Quick};
use std::cell::OnceCell;
use std::hash::{Hash, Hasher};
use std::ops::Range;

pub type Id = u64;

/// The newest version of `rustdoc`'s JSON that the tests passed with.
const NEWEST_FORMAT: f64 = 61.0;

/// How deep the JSON can be. Rust allows 128 types in each other, and each takes 6 or 7
/// levels here.
pub const MAX_DEPTH: usize = 1024;

/// Marks a type parameter whose values a program can see, in a field or a variant.
pub const SEEN: &str = "is_seen";

pub struct Docs {
    pub name: String,
    /// The version of the JSON, if it is newer than any that Nozomi knows.
    pub newer_format: Option<f64>,
    text: String,
    items: HashMap<Id, Item>,
    /// Where each item was declared, those of other crates included.
    declared: HashMap<Id, Declared>,
    /// The hashes of those paths in order, each with the place in `declared` and the item.
    by_path: OnceCell<Vec<(u64, usize, Id)>>,
    /// The shortest public path of each item: `regex::Regex`.
    public: HashMap<Id, String>,
    /// The impls of operators, with the operator's key and a type: without that one, the operator
    /// isn't for the program.
    pub operators: Vec<(Id, &'static str, Id)>,
    /// The impls here for types of other crates, by the type.
    for_others: HashMap<Id, Vec<Id>>,
    /// The impls here of traits of other crates, without those of Rust's library: the trait, the impl,
    /// and the types in the brackets of the trait, as `types_asked` says them.
    of_others: Vec<(Id, Id, Vec<Id>)>,
    conversions: Vec<Id>,
    aliases: Vec<(Id, Id)>,
    /// Those with a private type in their brackets, and the type behind all the names.
    hiding: Vec<(Id, Id)>,
    /// The items at each public path.
    at: HashMap<String, Vec<Id>>,
    /// The same for paths with something hidden in them, which no message suggests.
    hidden_at: HashMap<String, Vec<Id>>,
    /// `pub use clap_builder::*`: a path, and the module of another crate that is
    /// seen there.
    pub whole: Vec<(String, String)>,
}

/// Where the JSON of an item is, and what is in it. A program needs few of them.
struct Item {
    place: Range<usize>,
    json: OnceCell<Option<Json>>,
}

pub struct Declared {
    /// `["core", "str", "traits", "FromStr"]`
    pub path: Vec<String>,
    pub kind: String,
    /// Is it an item of this crate?
    pub own: bool,
}

/// What an item is, and the rest `rustdoc` says about it.
pub fn inner(item: &Json) -> (&str, &Json) {
    item.get("inner").and_then(Json::only).unwrap_or(("", &Json::Null))
}
pub fn name(item: &Json) -> &str {
    item.get("name").and_then(Json::str).unwrap_or("")
}
pub fn id(x: &Json) -> Option<Id> {
    x.number().map(|n| n as Id)
}
pub fn ids(list: Option<&Json>) -> Vec<Id> {
    list.map(|l| l.items().iter().filter_map(id).collect()).unwrap_or_default()
}

/// Why Nozomi can't read what `rustdoc` wrote.
pub fn unknown_format() -> String {
    let version = super::cargo::rust().map(|r| r.version).unwrap_or_default();
    format!("Nozomi doesn't know the JSON that `rustdoc` writes in `{version}`: try an older Rust")
}

/// Is this the trait `From` or `Into`, and does it convert into the type that has it?
pub fn converts(tr: &[String]) -> Option<bool> {
    match (tr.get(1)?.as_str(), tr.last()?.as_str()) {
        ("convert", "From") => Some(true),
        ("convert", "Into") => Some(false),
        _ => None,
    }
}

/// Stands for a type that isn't simply a struct or an enum.
const ANY: Id = Id::MAX;

/// The structs and enums in the brackets of a trait.
pub fn types_asked(args: Option<&Json>, declared: &HashMap<Id, Declared>) -> Vec<Id> {
    let all = args.and_then(|a| a.get("angle_bracketed")?.get("args")).map(|a| a.items()).unwrap_or_default();
    let known = |t: &Json| {
        let of = t.get("type")?.get("resolved_path")?.get("id").and_then(id)?;
        declared.get(&of).is_some_and(|d| matches!(d.kind.as_str(), "struct" | "enum" | "union")).then_some(of)
    };
    all.iter().map(|t| known(t).unwrap_or(ANY)).collect()
}

/// The lines of the text, and where the next one is.
struct Lines<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Lines<'a> {
    fn next(&mut self) -> Option<&'a str> {
        let line = self.text[self.at..].split_once('\n')?.0;
        self.at += line.len() + 1;
        Some(line)
    }

    /// The parts of this one line.
    fn value(&mut self, name: &str) -> Option<&'a str> {
        self.next()?.strip_prefix(name)?.strip_prefix(' ')
    }

    /// The lines of a table, each with the number in front of it.
    fn table(&mut self, name: &str, mut row: impl FnMut(Id, &'a str, usize) -> Option<()>) -> Option<()> {
        for _ in 0..self.value(name)?.parse::<usize>().ok()? {
            let line = self.next()?;
            let (id, rest) = line.split_once(' ').unwrap_or((line, ""));
            row(id.parse().ok()?, rest, self.at - 1)?;
        }

        Some(())
    }
}

impl Docs {
    /// `name` is what the program calls the crate, and `called` says it for the name that
    /// another crate gives itself.
    pub fn read(name: &str, text: String, called: &dyn Fn(&str) -> Option<String>) -> Option<Docs> {
        let mut lines = Lines { text: &text, at: 0 };
        let format: f64 = lines.value("format")?.parse().ok()?;
        let mut names: HashMap<&str, Option<String>> = HashMap::new();
        let mut declared = HashMap::new();

        lines.table("declared", |id, rest, _| {
            let mut words = rest.splitn(3, ' ');
            let (own, kind, parts) = (words.next()? == "1", words.next()?.to_string(), words.next()?.split("::"));
            let first = parts.clone().next()?;
            let mut path: Vec<String> = parts.map(String::from).collect();

            if let Some(name) = names.entry(first).or_insert_with(|| called(first)) {
                path[0].clone_from(name);
            }

            declared.insert(id, Declared { path, kind, own });
            Some(())
        })?;

        let (mut public, mut at, mut hidden_at) = (HashMap::new(), HashMap::new(), HashMap::new());

        lines.table("paths", |id, rest, _| {
            let (shown, path) = rest.split_once(' ')?;
            public.entry(id).or_insert_with(|| path.to_string());
            let all: &mut HashMap<String, Vec<Id>> = match shown.parse::<u8>().ok()? {
                s if s == Shown::ToAll as u8 => &mut at,
                s if s == Shown::Hidden as u8 => &mut hidden_at,
                _ => return Some(()),
            };
            all.entry(path.to_string()).or_default().push(id);
            Some(())
        })?;

        let (mut whole, mut operators, mut conversions) = (Vec::new(), Vec::new(), Vec::new());
        let (mut for_others, mut of_others) = (HashMap::new(), Vec::new());
        let (mut aliases, mut hiding) = (Vec::new(), Vec::new());

        lines.table("whole", |module, path, _| {
            whole.push((path.to_string(), declared.get(&module)?.path.join("::")));
            Some(())
        })?;
        lines.table("operators", |id, rest, _| {
            let (key, of) = rest.split_once(' ')?;
            operators.push((id, super::OPERATORS.iter().find(|o| o.1 == key)?.1, of.parse().ok()?));
            Some(())
        })?;
        lines.table("others", |of, id, _| {
            for_others.entry(of).or_insert_with(Vec::new).push(id.parse().ok()?);
            Some(())
        })?;
        lines.table("traits", |tr, rest, _| {
            let mut numbers = rest.split(' ').map_while(|n| n.parse().ok());
            of_others.push((tr, numbers.next()?, numbers.collect()));
            Some(())
        })?;
        lines.table("conversions", |id, _, _| {
            conversions.push(id);
            Some(())
        })?;
        lines.table("aliases", |alias, of, _| {
            aliases.push((alias, of.parse().ok()?));
            Some(())
        })?;
        lines.table("hiding", |alias, of, _| {
            hiding.push((alias, of.parse().ok()?));
            Some(())
        })?;

        let mut items = HashMap::new();
        lines.table("items", |id, json, end| {
            items.insert(id, Item { place: end - json.len()..end, json: OnceCell::new() });
            Some(())
        })?;

        Some(Docs {
            name: name.into(),
            newer_format: Some(format).filter(|n| *n > NEWEST_FORMAT),
            text,
            items,
            declared,
            by_path: OnceCell::new(),
            public,
            operators,
            for_others,
            of_others,
            conversions,
            aliases,
            hiding,
            at,
            hidden_at,
            whole,
        })
    }

    pub fn item(&self, id: Id) -> Option<&Json> {
        let Item { place, json } = self.items.get(&id)?;
        json.get_or_init(|| parse_nested(&self.text[place.clone()], MAX_DEPTH)).as_ref()
    }
    pub fn declared(&self, id: Id) -> Option<&Declared> {
        self.declared.get(&id)
    }
    pub fn all_declared(&self) -> impl Iterator<Item = (Id, &Declared)> {
        self.declared.iter().map(|(id, declared)| (*id, declared))
    }
    pub fn public(&self, id: Id) -> Option<&str> {
        self.public.get(&id).map(|p| p.as_str())
    }
    /// Has it nothing that a program can use?
    pub fn is_empty(&self) -> bool {
        self.public.is_empty() && self.whole.is_empty()
    }
    /// The items called `path`, as in `regex::Regex`.
    pub fn at(&self, path: &str) -> &[Id] {
        self.at.get(path).or_else(|| self.hidden_at.get(path)).map(|v| v.as_slice()).unwrap_or_default()
    }
    /// The one that a program means, if there are a macro and something else, or a module and
    /// something else.
    pub fn first_at(&self, path: &str) -> Option<Id> {
        let rank = |id: &&Id| match self.kind(**id) {
            // `std::str` is also a module, which has the names.
            "primitive" => 3,
            // A derive that comes from a crate of macros has no kind here.
            "macro" | "proc_derive" | "" => 2,
            "module" => 1,
            _ => 0,
        };
        self.at(path).iter().min_by_key(rank).copied()
    }
    pub fn module_at(&self, path: &str) -> Option<Id> {
        self.at(path).iter().find(|id| self.kind(**id) == "module").copied()
    }
    pub fn kind(&self, id: Id) -> &str {
        self.declared(id).map(|d| d.kind.as_str()).unwrap_or("")
    }
    /// What `items` or a module directly in this one is called like.
    pub fn names_in(&self, path: &str) -> impl Iterator<Item = &str> {
        let prefix = format!("{path}::");
        self.at.keys().filter_map(move |p| p.strip_prefix(&prefix)).filter(|n| !n.contains("::"))
    }
    fn places_of<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a String> {
        self.at.keys().filter(move |path| path.rsplit_once("::").is_some_and(|(_, last)| last == name))
    }
    pub fn has(&self, name: &str) -> bool {
        self.places_of(name).next().is_some()
    }
    /// Where this crate has the only item with this name, if it has just one.
    pub fn place_of<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        let first = self.places_of(name).min_by_key(|path| (path.matches("::").count(), path.as_str()))?;
        self.places_of(name).all(|path| self.at(path) == self.at(first)).then_some(first)
    }
    /// The impls of `From` and `Into`: what is made into what, and the impl.
    pub fn conversions(&self) -> impl Iterator<Item = (&Json, &Json, &Json)> {
        self.conversions.iter().filter_map(|imp| {
            let imp = inner(self.item(*imp)?).1;
            let tr = imp.has("trait")?;
            let is_into = converts(&self.declared(tr.get("id").and_then(id)?)?.path)?;
            let (of, arg) = (imp.get("for")?, super::import::only_type_arg(tr.has("args"))?);
            Some(if is_into { (arg, of, imp) } else { (of, arg, imp) })
        })
    }
    /// The impls of `From` and `Into` that say this somewhere.
    pub fn conversions_with<'a>(&'a self, says: &'a impl Fn(&Json) -> bool) -> impl Iterator<Item = Id> + 'a {
        self.conversions.iter().copied().filter(move |imp| self.item(*imp).is_some_and(|i| i.any(says)))
    }
    /// The impls of this crate for a type of another one.
    pub fn impls_for(&self, other: Id) -> &[Id] {
        self.for_others.get(&other).map(|v| v.as_slice()).unwrap_or_default()
    }
    /// All that was declared at `path`.
    fn declared_at<'a>(&'a self, path: &'a [String]) -> impl Iterator<Item = (Id, &'a Declared)> {
        let hash = |path: &[String]| {
            let mut hasher = Quick::default();
            path.hash(&mut hasher);
            hasher.finish()
        };
        let all = self.by_path.get_or_init(|| {
            let mut all: Vec<_> =
                self.declared.iter().enumerate().map(|(place, (id, d))| (hash(&d.path), place, *id)).collect();
            all.sort();
            all
        });
        let wanted = hash(path);
        let same = all[all.partition_point(|one| one.0 < wanted)..].iter().take_while(move |one| one.0 == wanted);
        same.map(|one| (one.2, &self.declared[&one.2])).filter(move |(_, d)| d.path == path)
    }
    /// The traits of this crate with this method.
    pub fn traits_with(&self, method: &str) -> Vec<Id> {
        if !self.text.contains(&format!("\"name\":\"{method}\"")) {
            return vec![];
        }

        let is_it = |id: &Id| self.item(*id).is_some_and(|item| name(item) == method);
        let all = self.declared.iter().filter(|(_, d)| d.own && d.kind == "trait").map(|(id, _)| *id);
        all.filter(|id| self.item(*id).is_some_and(|tr| ids(inner(tr).1.get("items")).iter().any(is_it))).collect()
    }
    /// The impls here for a trait of another crate, which has this number here, without those that
    /// surely have other types in the brackets of the trait.
    pub fn impls_of(&self, tr: Id, args: Option<&Json>) -> impl Iterator<Item = &Json> {
        let asked = types_asked(args, &self.declared);
        let is_other = |(a, b): (&Id, &Id)| *a != ANY && *b != ANY && self.declared[a].path != self.declared[b].path;
        let all =
            self.of_others.iter().filter(move |(of, _, types)| *of == tr && !types.iter().zip(&asked).any(is_other));
        all.filter_map(|(_, id, _)| Some(inner(self.item(*id)?).1))
    }
    /// Does an impl for a type of another crate say this word?
    pub fn says_for_others(&self, word: &str) -> bool {
        let all = self.for_others.values().flatten().filter_map(|id| self.items.get(id));
        all.into_iter().any(|item| self.text[item.place.clone()].contains(word))
    }
    /// A public name here for an item declared in another crate.
    pub fn reexport(&self, path: &[String]) -> Option<&str> {
        self.declared_at(path).find_map(|(id, _)| self.public(id))
    }
    /// The number that an item of any crate has here.
    pub fn seen_as(&self, path: &[String]) -> Option<Id> {
        self.declared_at(path).next().map(|(id, _)| id)
    }
    /// The other names of this type.
    pub fn aliases_of(&self, of: Id) -> Vec<Id> {
        self.aliases.iter().filter(|a| a.1 == of).map(|a| a.0).collect()
    }
    /// The `type` line that this path leads to, if it is one of this crate.
    pub fn alias(&self, path: &Json) -> Option<&Json> {
        let item = self.item(path.get("id").and_then(id)?)?;
        (inner(item).0 == "type_alias").then(|| inner(item).1)
    }
    /// The other names of this type that have a private type in their brackets, directly or behind
    /// one more name.
    pub fn aliases_that_hide(&self, of: Id) -> Vec<Id> {
        self.hiding.iter().filter(|a| a.1 == of).map(|a| a.0).collect()
    }
    /// The item of this crate that was declared at `path`. `Ord` is a trait there, and a derive.
    pub fn find(&self, path: &[String]) -> Option<Id> {
        let mut all = self.declared_at(path).filter(|(_, d)| d.own);
        let first = all.next()?;
        let is_macro = |d: &Declared| d.kind.contains("macro") || d.kind.starts_with("proc_");
        let found = if is_macro(first.1) { all.find(|(_, d)| !is_macro(d)).unwrap_or(first) } else { first };
        Some(found.0)
    }
}
