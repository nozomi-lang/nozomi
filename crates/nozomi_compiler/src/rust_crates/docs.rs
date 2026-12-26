//! One crate as `rustdoc` describes it: its items by number, and the public
//! path of each.

use crate::json::{parse, Json};
use std::collections::{HashMap, HashSet, VecDeque};

pub type Id = u64;

/// The newest version of `rustdoc`'s JSON that the tests passed with.
const NEWEST_FORMAT: f64 = 61.0;

pub struct Docs {
    pub name: String,
    /// The version of the JSON, if it is newer than any that Nozomi knows.
    pub newer_format: Option<f64>,
    index: HashMap<Id, Json>,
    /// Where each item was declared, those of other crates included.
    declared: HashMap<Id, Declared>,
    /// The shortest public path of each item: `regex::Regex`.
    public: HashMap<Id, String>,
    /// The impls of operators, with the operator's key.
    pub operators: Vec<(Id, &'static str)>,
    /// The items at each public path.
    at: HashMap<String, Vec<Id>>,
    /// `pub use clap_builder::*`: a path, and the module of another crate that is
    /// seen there.
    pub whole: Vec<(String, String)>,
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

/// `rustdoc`'s JSON without what the compiler never reads, such as the
/// comments: a tenth of it or less.
pub fn slim(text: &str) -> Option<String> {
    let mut out = Vec::new();

    for (key, value) in parse(text)?.fields() {
        match key.as_str() {
            "index" => {
                let items = value.fields().into_iter().filter(|(_, item)| is_useful(item));
                let keep = |item: Json| {
                    let kept = |f: &(String, Json)| matches!(f.0.as_str(), "name" | "inner" | "attrs");
                    Json::Object(item.fields().into_iter().filter(kept).collect())
                };
                out.push((key, Json::Object(items.map(|(id, item)| (id, keep(item))).collect())));
            }
            "root" | "paths" | "format_version" => out.push((key, value)),
            _ => {}
        }
    }

    let mut slim = String::new();
    Json::Object(out).write(&mut slim);
    Some(slim)
}
fn is_useful(item: &Json) -> bool {
    // Only a nightly compiler has the unstable parts of `std`.
    let level = item.has("stability").and_then(|s| s.get("level"));
    // One function for each instruction of every processor.
    let file = item.has("span").and_then(|s| s.get("filename")).and_then(Json::str).unwrap_or("");
    let (kind, data) = inner(item);
    let flag = |key: &str| data.get(key).is_some_and(Json::is_true);
    level.and_then(Json::str) != Some("unstable")
        && !file.contains("/stdarch/")
        && !(kind == "impl" && (flag("is_synthetic") || flag("is_negative")))
}

impl Docs {
    /// `name` is what the program calls the crate.
    pub fn read(name: &str, text: &str) -> Option<Docs> {
        let (mut root, mut newer_format) = (None, None);
        let (mut index, mut declared) = (HashMap::new(), HashMap::new());

        for (key, value) in parse(text)?.fields() {
            let numbered = |v: Json| v.fields().into_iter().filter_map(|(k, v)| Some((k.parse::<Id>().ok()?, v)));

            match key.as_str() {
                "root" => root = id(&value),
                "format_version" => newer_format = value.number().filter(|n| *n > NEWEST_FORMAT),
                "index" => index = numbered(value).collect(),
                "paths" => {
                    for (id, p) in numbered(value) {
                        let path = p.get("path")?.items().iter().filter_map(|s| s.str().map(String::from)).collect();
                        let kind = p.get("kind")?.str()?.to_string();
                        declared.insert(id, Declared { path, kind, own: p.get("crate_id")?.number()? == 0.0 });
                    }
                }
                _ => {}
            }
        }

        let (public, at, operators) = (HashMap::new(), HashMap::new(), Vec::new());
        let mut docs =
            Docs { name: name.into(), newer_format, index, declared, public, operators, at, whole: Vec::new() };
        docs.find_paths(root?);
        docs.operators = docs.find_operators();
        Some(docs)
    }

    fn find_paths(&mut self, root: Id) {
        let mut modules = VecDeque::from([(root, self.name.clone())]);
        let mut seen = HashSet::new();

        while let Some((module, path)) = modules.pop_front() {
            if !seen.insert((module, path.clone())) || path.matches("::").count() > 8 {
                continue;
            }

            let Some(item) = self.index.get(&module) else { continue };

            for child in ids(inner(item).1.get("items")) {
                let Some(item) = self.index.get(&child) else { continue };
                let (kind, data) = inner(item);

                let (target, short) = if kind == "use" {
                    let Some(target) = data.has("id").and_then(id) else { continue };

                    if data.get("is_glob").is_some_and(Json::is_true) {
                        if let Some(other) = self.declared.get(&target).filter(|d| !d.own && d.kind == "module") {
                            self.whole.push((path.clone(), other.path.join("::")));
                        }

                        modules.push_back((target, path.clone()));
                        continue;
                    }

                    (target, data.get("name").and_then(Json::str).unwrap_or(""))
                } else {
                    (child, name(item))
                };

                let full = format!("{path}::{short}");

                if self.index.get(&target).is_some_and(|t| inner(t).0 == "module") {
                    modules.push_back((target, full.clone()));
                }

                if let Some(other) = self.declared.get(&target).filter(|d| !d.own && d.kind == "module") {
                    self.whole.push((full.clone(), other.path.join("::")));
                }

                self.public.entry(target).or_insert(full.clone());
                self.at.entry(full).or_default().push(target);
            }
        }
    }

    pub fn item(&self, id: Id) -> Option<&Json> {
        self.index.get(&id)
    }
    pub fn declared(&self, id: Id) -> Option<&Declared> {
        self.declared.get(&id)
    }
    pub fn public(&self, id: Id) -> Option<&str> {
        self.public.get(&id).map(|p| p.as_str())
    }
    /// The items called `path`, as in `regex::Regex`.
    pub fn at(&self, path: &str) -> &[Id] {
        self.at.get(path).map(|v| v.as_slice()).unwrap_or_default()
    }
    /// The one that a program can name, if there are a macro and something else.
    pub fn first_at(&self, path: &str) -> Option<Id> {
        let ids = self.at(path);
        ids.iter().find(|id| self.kind(**id) != "macro").or(ids.first()).copied()
    }
    pub fn kind(&self, id: Id) -> &str {
        self.declared(id).map(|d| d.kind.as_str()).unwrap_or("")
    }
    /// What `items` or a module directly in this one is called like.
    pub fn names_in(&self, path: &str) -> impl Iterator<Item = &str> {
        let prefix = format!("{path}::");
        self.at.keys().filter_map(move |p| p.strip_prefix(&prefix)).filter(|n| !n.contains("::"))
    }
    fn find_operators(&self) -> Vec<(Id, &'static str)> {
        let key = |item: &Json| {
            let tr = inner(item).1.has("trait")?;
            let declared = self.declared(tr.get("id").and_then(id)?)?;
            let is_std = matches!(&declared.path[..], [krate, ops, ..] if krate == "core" && ops == "ops");
            super::OPERATORS.iter().find(|o| is_std && declared.path.last().is_some_and(|n| n == o.0)).map(|o| o.1)
        };
        let impls = self.index.iter().filter(|(_, item)| inner(item).0 == "impl");
        let mut out: Vec<_> = impls.filter_map(|(id, item)| Some((*id, key(item)?))).collect();
        out.sort();
        out
    }
    /// A public name here for an item declared in another crate.
    pub fn reexport(&self, path: &[String]) -> Option<&str> {
        self.declared.iter().find_map(|(id, d)| (d.path == path).then(|| self.public(*id)).flatten())
    }
    /// The item of this crate that was declared at `path`.
    pub fn find(&self, path: &[String]) -> Option<Id> {
        self.declared.iter().find(|(_, d)| d.own && d.path == path).map(|(id, _)| *id)
    }
}
