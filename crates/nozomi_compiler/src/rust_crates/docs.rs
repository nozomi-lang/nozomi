//! One crate as `rustdoc` describes it: its items by number, and the public
//! path of each.

use crate::json::{parse_nested, Json};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};

pub type Id = u64;

/// The newest version of `rustdoc`'s JSON that the tests passed with.
const NEWEST_FORMAT: f64 = 61.0;

/// How deep the JSON can be. Rust allows 128 types in each other, and each takes 6 or 7
/// levels here.
pub const MAX_DEPTH: usize = 1024;

/// Marks a type parameter whose values a program can see, in a field or a variant.
pub const SEEN: &str = "is_seen";

/// Goes up when `slim` writes something else, so that what older versions wrote isn't used.
pub const SLIM_VERSION: u32 = 9;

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
    /// The impls here for types of other crates, by the type.
    for_others: HashMap<Id, Vec<Id>>,
    /// The items at each public path.
    at: HashMap<String, Vec<Id>>,
    /// The same for paths with something hidden in them, which no message suggests.
    hidden_at: HashMap<String, Vec<Id>>,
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

    for (key, value) in parse_nested(text, MAX_DEPTH)?.fields() {
        match key.as_str() {
            "index" => {
                let items = value.fields().into_iter().filter(|(_, item)| is_useful(item));
                let keep = |item: Json| {
                    let kept = |f: &(String, Json)| matches!(f.0.as_str(), "name" | "inner" | "attrs");
                    Json::Object(item.fields().into_iter().filter(kept).collect())
                };
                let mut items: Vec<_> = items.map(|(id, item)| (id, keep(item))).collect();
                complete_paths(&mut items);
                out.push((key, Json::Object(items)));
            }
            "root" | "paths" | "format_version" => out.push((key, value)),
            _ => {}
        }
    }

    let mut slim = String::new();
    Json::Object(out).write(&mut slim);
    Some(slim)
}

/// The type parameter, the trait and what is in the trait's brackets, for each bound that
/// has something there.
type Asked = Vec<(String, Id, Json)>;

/// In `fn open<R: Reader<File>>() -> R::Error`, `rustdoc` leaves out that the `Error` is
/// the one of `Reader<File>`: only the bound says so.
fn complete_paths(items: &mut [(String, Json)]) {
    let mut around: HashMap<Id, Asked> = HashMap::new();

    for (_, item) in items.iter() {
        let (kind, data) = inner(item);

        if matches!(kind, "impl" | "trait") {
            let asked = asked_of(data);

            if !asked.is_empty() {
                around.extend(ids(data.get("items")).into_iter().map(|id| (id, asked.clone())));
            }
        }
    }

    for (number, item) in items {
        let mut asked = asked_of(inner(item).1);
        asked.extend(number.parse().ok().and_then(|id| around.remove(&id)).unwrap_or_default());

        if !asked.is_empty() {
            complete(item, &asked);
        }
    }
}
fn asked_of(data: &Json) -> Asked {
    let mut out = Vec::new();

    for (own, bounds) in super::import::bounds_of(data) {
        for tr in bounds.into_iter().filter_map(super::import::trait_of) {
            if let (Some(id), Some(args)) = (tr.get("id").and_then(id), tr.has("args")) {
                out.push((own.clone(), id, args.clone()));
            }
        }
    }

    out
}
fn complete(json: &mut Json, asked: &Asked) {
    let fields = match json {
        Json::Array(items) => return items.iter_mut().for_each(|j| complete(j, asked)),
        Json::Object(fields) => fields,
        _ => return,
    };

    for (key, value) in fields {
        complete(value, asked);

        if key != "qualified_path" {
            continue;
        }

        let own = value.get("self_type").and_then(|t| t.get("generic")).and_then(Json::str);
        let tr = value.has("trait").filter(|t| t.has("args").is_none()).and_then(|t| t.get("id")).and_then(id);
        let bound = asked.iter().find(|(name, id, _)| own == Some(name) && tr == Some(*id));

        if let (Some((_, _, args)), Some(place)) = (bound, value.at_mut(&["trait", "args"])) {
            *place = args.clone();
        }
    }
}

/// Does the crate say with `#[doc(hidden)]` that this isn't for everybody?
fn is_hidden(item: &Json) -> bool {
    let attributes = item.get("attrs").map(|a| a.items()).unwrap_or_default();
    attributes.iter().any(|a| a.get("other").and_then(Json::str) == Some("#[doc(hidden)]"))
}

fn is_useful(item: &Json) -> bool {
    // Only a nightly compiler has the unstable parts of `std`.
    let level = item.has("stability").and_then(|s| s.get("level"));
    // One function for each instruction of every processor.
    let file = item.has("span").and_then(|s| s.get("filename")).and_then(Json::str).unwrap_or("");
    let (kind, data) = inner(item);
    let flag = |key: &str| data.get(key).is_some_and(Json::is_true);
    // `impl Cursor` counts as unstable, because `core::io` is. Each function in it says for itself.
    let is_own = kind == "impl" && data.has("trait").is_none();
    // Nobody has to give a hidden field, or an arm for a hidden variant.
    let is_left_out = matches!(kind, "struct_field" | "variant") && is_hidden(item);
    (level.and_then(Json::str) != Some("unstable") || is_own)
        && !is_left_out
        && !file.contains("/stdarch/")
        && !(kind == "impl" && (flag("is_synthetic") || flag("is_negative")) && !is_about_threads(data))
}
/// `rustdoc` works out itself for which types these are.
fn is_about_threads(imp: &Json) -> bool {
    let path = imp.has("trait").and_then(|t| t.get("path")).and_then(Json::str).unwrap_or("");
    matches!(path.rsplit("::").next(), Some("Send" | "Sync"))
}

impl Docs {
    /// `name` is what the program calls the crate, and `called` says it for the name that
    /// another crate gives itself.
    pub fn read(name: &str, text: &str, called: &dyn Fn(&str) -> Option<String>) -> Option<Docs> {
        let (mut root, mut newer_format) = (None, None);
        let (mut index, mut declared) = (HashMap::new(), HashMap::new());
        let mut names: HashMap<String, Option<String>> = HashMap::new();

        for (key, value) in parse_nested(text, MAX_DEPTH)?.fields() {
            let numbered = |v: Json| v.fields().into_iter().filter_map(|(k, v)| Some((k.parse::<Id>().ok()?, v)));

            match key.as_str() {
                "root" => root = id(&value),
                "format_version" => newer_format = value.number().filter(|n| *n > NEWEST_FORMAT),
                "index" => index = numbered(value).collect(),
                "paths" => {
                    for (id, p) in numbered(value) {
                        let mut path: Vec<String> =
                            p.get("path")?.items().iter().filter_map(|s| s.str().map(String::from)).collect();

                        if let Some(first) = path.first_mut() {
                            if let Some(name) = names.entry(first.clone()).or_insert_with(|| called(first)) {
                                first.clone_from(name);
                            }
                        }

                        let kind = p.get("kind")?.str()?.to_string();
                        declared.insert(id, Declared { path, kind, own: p.get("crate_id")?.number()? == 0.0 });
                    }
                }
                _ => {}
            }
        }

        let (public, at, hidden_at, operators) = (HashMap::new(), HashMap::new(), HashMap::new(), Vec::new());
        let mut docs = Docs {
            name: name.into(),
            newer_format,
            index,
            declared,
            public,
            operators,
            for_others: HashMap::new(),
            at,
            hidden_at,
            whole: Vec::new(),
        };
        docs.name_unstable();
        docs.mark_seen();
        // An item gets a path that the crate shows, if it has one.
        docs.find_paths(root?, false);
        docs.find_paths(root?, true);
        docs.operators = docs.find_operators();
        docs.for_others = docs.find_for_others();
        Some(docs)
    }

    /// `AtomicUsize` is a name for an `Atomic<usize>`, which is unstable itself and so isn't
    /// here. Such a name is a type of its own for a program, with the methods of that one.
    fn name_unstable(&mut self) {
        if !super::import::STD.contains(&self.name.as_str()) {
            return;
        }

        let is_unstable = |of: Id| self.declared(of).is_some_and(|d| d.own) && !self.index.contains_key(&of);
        let names: Vec<(Id, Id)> = self.aliases().filter(|(_, of)| is_unstable(*of)).collect();

        if names.is_empty() {
            return;
        }

        let mut impls_for: HashMap<Id, Vec<Id>> = HashMap::new();

        for (at, item) in &self.index {
            if let ("impl", imp) = inner(item) {
                let path = imp.get("for").and_then(|t| t.has("resolved_path"));

                if let Some(of) = path.and_then(|p| p.get("id")).and_then(id) {
                    impls_for.entry(of).or_default().push(*at);
                }
            }
        }

        let mut next = self.declared.keys().chain(self.index.keys()).max().map_or(0, |id| id + 1);

        for (alias, of) in names {
            let Some(is) = self.index.get(&alias).map(|item| inner(item).1) else { continue };
            let (Some(meant), Some(generics)) = (is.get("type"), is.get("generics")) else { continue };

            // An `AtomicPtr<T>` has a pointer in it.
            if generics.get("params").is_none_or(|params| !params.items().is_empty()) {
                continue;
            }

            let is_its = |imp: &Json| {
                let is_own = imp.has("trait").is_none() && imp.get("for") == Some(meant);
                is_own || is_about_threads(imp)
            };
            let mut impls = impls_for.get(&alias).cloned().unwrap_or_default();
            let all = impls_for.get(&of).into_iter().flatten().map(|id| (*id, &self.index[id]));
            let mut its: Vec<_> =
                all.filter(|(_, item)| is_its(inner(item).1)).map(|(id, i)| (id, i.clone())).collect();

            let generics = generics.clone();
            let path = Json::Object(vec![("id".into(), Json::Int(alias as i64)), ("args".into(), Json::Null)]);
            its.sort_by_key(|(id, _)| *id);

            for (_, mut item) in its {
                if let Some(of) = item.at_mut(&["inner", "impl", "for", "resolved_path"]) {
                    *of = path.clone();
                }

                self.index.insert(next, item);
                impls.push(next);
                next += 1;
            }

            impls.sort();
            let impls = Json::Array(impls.into_iter().map(|id| Json::Int(id as i64)).collect());
            let about = Json::Object(vec![("generics".into(), generics), ("impls".into(), impls)]);

            if let Some(is) = self.index.get_mut(&alias).and_then(|item| item.at_mut(&["inner"])) {
                *is = Json::Object(vec![("struct".into(), about)]);
            }
            if let Some(declared) = self.declared.get_mut(&alias) {
                declared.kind = "struct".into();
            }
        }
    }

    fn mark_seen(&mut self) {
        let seen: Vec<(Id, String)> = self.index.iter().flat_map(|(id, item)| self.seen_in(*id, item)).collect();

        for (id, param) in seen {
            let item = self.index.get_mut(&id).and_then(|item| item.at_mut(&["inner"])?.only_mut());
            let params = item.and_then(|data| data.at_mut(&["generics", "params"]));

            if let Some(Json::Array(params)) = params {
                for p in params.iter_mut().filter(|p| name(p) == param) {
                    if let Some(Json::Object(about)) = p.at_mut(&["kind", "type"]) {
                        about.push((SEEN.into(), Json::Bool(true)));
                    }
                }
            }
        }
    }
    /// The type parameters with a default that a field or a variant of this type has.
    fn seen_in(&self, of: Id, item: &Json) -> Vec<(Id, String)> {
        let (kind, data) = inner(item);

        if !matches!(kind, "struct" | "enum") {
            return vec![];
        }

        let params = data.get("generics").and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default();
        // Rust can't name the `Global` of an `Entry<K, V, A = Global>` yet.
        let is_unstable = |default: &Json| {
            let of = default.get("resolved_path").and_then(|t| t.get("id")).and_then(id);
            of.and_then(|of| self.declared(of)).is_some_and(|d| d.path == ["alloc", "alloc", "Global"])
        };
        let has_default = |p: &&Json| {
            let about = p.get("kind").and_then(|k| k.get("type"));
            about.and_then(|t| t.has("default")).is_some_and(|t| !is_unstable(t))
        };
        let params: Vec<&str> = params.iter().filter(has_default).map(name).collect();

        if params.is_empty() {
            return vec![];
        }

        let fields = |shape: Option<&Json>| -> Vec<Id> {
            let plain = |k: &Json| k.get("plain").or(k.get("struct")).map(|s| ids(s.get("fields")));
            shape.map(|k| plain(k).unwrap_or_else(|| ids(k.get("tuple")))).unwrap_or_default()
        };
        let variants = ids(data.get("variants")).into_iter().filter_map(|v| self.index.get(&v));
        let mut all = fields(data.get("kind"));
        all.extend(variants.flat_map(|v| fields(inner(v).1.get("kind"))));
        let types: Vec<&Json> = all.iter().filter_map(|f| Some(inner(self.index.get(f)?).1)).collect();
        let is_seen = |p: &&str| {
            let is_it = |t: &Json| t.get("generic").and_then(Json::str) == Some(p);
            types.iter().any(|t| t.any(&is_it))
        };
        params.into_iter().filter(is_seen).map(|p| (of, p.to_string())).collect()
    }

    fn find_paths(&mut self, root: Id, with_hidden: bool) {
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

                if is_hidden(item) && !with_hidden {
                    continue;
                }

                let (target, short) = if kind == "use" {
                    let Some(target) = data.has("id").and_then(id) else { continue };

                    if data.get("is_glob").is_some_and(Json::is_true) {
                        self.add_whole(target, &path);

                        // What is in it has as short a path as what is here.
                        modules.push_front((target, path.clone()));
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

                self.add_whole(target, &full);
                self.public.entry(target).or_insert(full.clone());

                // `clap` hides its macro `Parser`, and shows the trait with that name.
                let is_macro = self.kind(target).contains("macro") || self.kind(target).starts_with("proc_");

                if !with_hidden {
                    self.at.entry(full).or_default().push(target);
                } else if !is_macro && !self.at.contains_key(&full) {
                    self.hidden_at.entry(full).or_default().push(target);
                }
            }
        }
    }
    /// `path` shows this whole module, if it is one of another crate.
    fn add_whole(&mut self, module: Id, path: &str) {
        if let Some(other) = self.declared.get(&module).filter(|d| !d.own && d.kind == "module") {
            let whole = (path.to_string(), other.path.join("::"));

            if !self.whole.contains(&whole) {
                self.whole.push(whole);
            }
        }
    }

    pub fn item(&self, id: Id) -> Option<&Json> {
        self.index.get(&id)
    }
    pub fn items(&self) -> impl Iterator<Item = (Id, &Json)> {
        self.index.iter().map(|(id, item)| (*id, item))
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
    /// The impls of `From` and `Into`: what is made into what, and the impl.
    pub fn conversions(&self) -> impl Iterator<Item = (&Json, &Json, &Json)> {
        let all = self.index.values().map(inner).filter(|(kind, _)| *kind == "impl");

        all.filter_map(|(_, imp)| {
            // Each type has the `impl<T> From<T> for T` of Rust's library.
            let tr = imp.has("trait").filter(|_| imp.has("blanket_impl").is_none())?;
            let path = &self.declared(tr.get("id").and_then(id)?)?.path;
            let (of, arg) = (imp.get("for")?, super::import::only_type_arg(tr.has("args"))?);

            match (path.get(1)?.as_str(), path.last()?.as_str()) {
                ("convert", "From") => Some((arg, of, imp)),
                ("convert", "Into") => Some((of, arg, imp)),
                _ => None,
            }
        })
    }
    fn find_operators(&self) -> Vec<(Id, &'static str)> {
        let key = |item: &Json| {
            let tr = inner(item).1.has("trait")?;
            let declared = self.declared(tr.get("id").and_then(id)?)?;
            let is_std = matches!(&declared.path[..], [krate, module, ..]
                if krate == "core" && ["ops", "cmp", "convert"].contains(&module.as_str()));
            super::OPERATORS.iter().find(|o| is_std && declared.path.last().is_some_and(|n| n == o.0)).map(|o| o.1)
        };
        let impls = self.index.iter().filter(|(_, item)| inner(item).0 == "impl");
        let mut out: Vec<_> = impls.filter_map(|(id, item)| Some((*id, key(item)?))).collect();
        out.sort();
        out
    }
    fn find_for_others(&self) -> HashMap<Id, Vec<Id>> {
        let mut out: HashMap<Id, Vec<Id>> = HashMap::new();

        for (id, item) in &self.index {
            let (kind, data) = inner(item);
            let of = data.get("for").and_then(|f| f.get("resolved_path")?.get("id")).and_then(self::id);

            if let Some(of) = of.filter(|of| kind == "impl" && self.declared(*of).is_some_and(|d| !d.own)) {
                out.entry(of).or_default().push(*id);
            }
        }

        out.values_mut().for_each(|impls| impls.sort());
        out
    }
    /// The impls of this crate for a type of another one.
    pub fn impls_for(&self, other: Id) -> &[Id] {
        self.for_others.get(&other).map(|v| v.as_slice()).unwrap_or_default()
    }
    /// A public name here for an item declared in another crate.
    pub fn reexport(&self, path: &[String]) -> Option<&str> {
        self.declared.iter().find_map(|(id, d)| (d.path == path).then(|| self.public(*id)).flatten())
    }
    /// The number that an item of any crate has here.
    pub fn seen_as(&self, path: &[String]) -> Option<Id> {
        self.declared.iter().find(|(_, d)| d.path == path).map(|(id, _)| *id)
    }
    /// The `type` lines that give a type of a crate another name, and which type that is.
    pub fn aliases(&self) -> impl Iterator<Item = (Id, Id)> + '_ {
        self.index.iter().filter(|(_, item)| inner(item).0 == "type_alias").filter_map(|(alias, item)| {
            let of = inner(item).1.get("type")?.get("resolved_path")?.get("id").and_then(id)?;
            Some((*alias, of))
        })
    }
    /// The other names of this type.
    pub fn aliases_of(&self, of: Id) -> Vec<Id> {
        self.aliases().filter(|a| a.1 == of).map(|a| a.0).collect()
    }
    /// The `type` line that this path leads to, if it is one of this crate.
    pub fn alias(&self, path: &Json) -> Option<&Json> {
        let item = self.item(path.get("id").and_then(id)?)?;
        (inner(item).0 == "type_alias").then(|| inner(item).1)
    }
    /// The other names of this type that have a private type in their brackets, directly or behind
    /// one more name.
    pub fn aliases_that_hide(&self, of: Id) -> Vec<Id> {
        let hides = |alias: &Id| {
            let paths = self.behind(*alias);
            let is_it = paths.last().and_then(|path| path.get("id")).and_then(id) == Some(of);
            is_it && paths.iter().any(|path| !self.private_in(path).is_empty())
        };
        self.aliases().map(|a| a.0).filter(hides).collect()
    }
    /// The private types that a public `type` line has in its brackets.
    pub fn hidden_in_aliases(&self) -> BTreeSet<Id> {
        let public = self.aliases().map(|a| a.0).filter(|alias| self.public(*alias).is_some());
        public.flat_map(|alias| self.behind(alias)).flat_map(|path| self.private_in(path)).collect()
    }
    /// What an alias stands for, through all the aliases in between.
    fn behind(&self, alias: Id) -> Vec<&Json> {
        let mut about = self.item(alias).map(|i| inner(i).1);
        let mut paths = Vec::new();

        // A `type` line can't lead back to itself.
        while let Some(path) = about.and_then(|a| a.get("type")?.get("resolved_path")) {
            paths.push(path);
            about = self.alias(path);
        }

        paths
    }
    fn private_in(&self, path: &Json) -> BTreeSet<Id> {
        let found = RefCell::new(BTreeSet::new());

        path.any(&|t| {
            let own = t.get("resolved_path").and_then(|p| p.get("id")).and_then(id);
            let is_type = |id: &Id| matches!(self.kind(*id), "struct" | "enum");
            let is_private = |id: &Id| self.item(*id).is_some() && self.public(*id).is_none();
            found.borrow_mut().extend(own.filter(is_type).filter(is_private));
            false
        });
        found.into_inner()
    }
    /// The item of this crate that was declared at `path`. `Ord` is a trait there, and a derive.
    pub fn find(&self, path: &[String]) -> Option<Id> {
        let mut all = self.declared.iter().filter(|(_, d)| d.own && d.path == path);
        let first = all.next()?;
        let is_macro = |d: &Declared| d.kind.contains("macro") || d.kind.starts_with("proc_");
        let found = if is_macro(first.1) { all.find(|(_, d)| !is_macro(d)).unwrap_or(first) } else { first };
        Some(*found.0)
    }
}

#[test]
fn deep_types_fit_in_a_small_stack() {
    let nested = |depth: usize| {
        let (start, end) = (r#"{"a":["#.repeat(depth / 2 - 2), "]}".repeat(depth / 2 - 2));
        format!(r#"{{"root":1,"paths":{{}},"index":{{"1":{{"inner":{start}1{end}}}}}}}"#)
    };
    let read = move || {
        assert!(slim(&nested(MAX_DEPTH)).is_some_and(|text| Docs::read("deep", &text, &|_| None).is_some()));
        assert!(slim(&nested(MAX_DEPTH * 100)).is_none());
    };
    std::thread::Builder::new().stack_size(1 << 20).spawn(read).unwrap().join().unwrap();
}
