//! What `rustdoc` says about a crate: its items by number. This finds all that takes a look at each
//! of them, such as their public paths, once, and writes it for `docs.rs`.

use super::docs::{id, ids, inner, name, Declared, Id, MAX_DEPTH, SEEN};
use super::import::{is_any_type, right_of, type_behind};
use super::places::Note;
use crate::json::{parse_nested, Json};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::fmt::Write;

/// How a program can see an item at a path.
#[derive(Clone, Copy, PartialEq)]
pub enum Shown {
    ToAll,
    /// Something in the path is hidden, and no message suggests it.
    Hidden,
    /// The path is only a name for the item, and doesn't lead to it.
    InName,
}

pub struct Rustdoc {
    name: String,
    format: f64,
    index: HashMap<Id, Json>,
    /// Where each item was declared, those of other crates included.
    declared: HashMap<Id, Declared>,
    /// The numbers of those, as `rustdoc` has them.
    order: Vec<Id>,
    /// The public paths, the shortest one of an item first: `regex::Regex`.
    paths: Vec<(Id, Shown, String)>,
    /// `pub use clap_builder::*`: a path, and the module of another crate that is seen there.
    whole: Vec<(Id, String)>,
    /// What only the editor needs.
    notes: HashMap<Id, Note>,
    /// The crate itself, as a module.
    root: Id,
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
pub(super) fn is_hidden(item: &Json) -> bool {
    let attributes = item.get("attrs").map(|a| a.items()).unwrap_or_default();
    attributes.iter().any(|a| a.get("other").and_then(Json::str) == Some("#[doc(hidden)]"))
}

/// For what this was compiled, and the file and line that say so: `#[attr = CfgTrace(…)]`.
fn is_cfg(attribute: &Json) -> bool {
    attribute.get("other").and_then(Json::str).is_some_and(|text| text.starts_with("#[attr = Cfg"))
}

fn is_useful(item: &Json) -> bool {
    // Only a nightly compiler has the unstable parts of `std`.
    let level = item.has("stability").and_then(|s| s.get("level"));
    let (kind, data) = inner(item);
    let flag = |key: &str| data.get(key).is_some_and(Json::is_true);
    // `impl Cursor` counts as unstable, because `core::io` is. Each function in it says for itself.
    let is_own = kind == "impl" && data.has("trait").is_none();
    // Nobody has to give a hidden field, or an arm for a hidden variant.
    let is_left_out = matches!(kind, "struct_field" | "variant") && is_hidden(item);
    // The docs with everything private have these since Rust 1.101. Paths through the `use super::*`
    // of private modules would lead round in circles.
    let is_private_use = kind == "use" && item.get("visibility").and_then(Json::str) != Some("public");
    (level.and_then(Json::str) != Some("unstable") || is_own)
        && !is_left_out
        && !is_private_use
        && !(kind == "impl" && (flag("is_synthetic") || flag("is_negative")) && !is_about_type(data))
}
/// `rustdoc` works out itself for which types these are. What isn't `Freeze` has a `Cell` in it.
fn is_about_type(imp: &Json) -> bool {
    let path = imp.has("trait").and_then(|t| t.get("path")).and_then(Json::str).unwrap_or("");
    let is_negative = imp.get("is_negative").is_some_and(Json::is_true);
    let name = path.rsplit("::").next();
    matches!(name, Some("Send" | "Sync")) || name == Some("Freeze") && is_negative
}

/// What `core` has for processors: one function for each instruction of every one, and their types.
fn is_of_processor(item: &Json) -> bool {
    let file = item.has("span").and_then(|s| s.get("filename")).and_then(Json::str).unwrap_or("");
    file.contains("/stdarch/")
}

/// Leaves that out, and the general `impl`s that `rustdoc` repeats for each of those types. So it
/// doesn't matter for how many processors `core` was read.
fn without_processors(items: Vec<(String, Json)>) -> (Vec<(String, Json)>, HashSet<Id>) {
    let (theirs, mut items): (Vec<_>, Vec<_>) = items.into_iter().partition(|(_, item)| is_of_processor(item));
    let theirs: HashSet<Id> = theirs.iter().filter_map(|(number, _)| number.parse().ok()).collect();

    if !theirs.is_empty() {
        let is_one = |t: &Json| t.get("id").and_then(id).is_some_and(|id| theirs.contains(&id));
        let is_for_one = |item: &Json| {
            let (kind, imp) = inner(item);
            kind == "impl" && ["for", "trait"].iter().any(|key| imp.has(key).is_some_and(|t| t.any(&is_one)))
        };
        items.retain(|(_, item)| !is_for_one(item));
    }

    (items, theirs)
}

impl Rustdoc {
    /// `name` is what the program calls the crate. Leaves out what the compiler never reads, such
    /// as the comments: nine tenths or more.
    pub fn read(name: &str, text: &str) -> Option<Rustdoc> {
        let (mut root, mut format, mut items) = (None, 0.0, Vec::new());
        let (mut declared, mut order) = (HashMap::new(), Vec::new());
        let mut left_out = HashSet::new();
        let mut notes = HashMap::new();

        for (key, value) in parse_nested(text, MAX_DEPTH)?.fields() {
            match key.as_str() {
                "root" => root = id(&value),
                "format_version" => format = value.number().unwrap_or(0.0),
                "index" => {
                    let kept = |f: &(String, Json)| matches!(f.0.as_str(), "name" | "inner" | "attrs");
                    let keep = |item: Json| {
                        let mut item = Json::Object(item.fields().into_iter().filter(kept).collect());

                        if let Some(Json::Array(attributes)) = item.at_mut(&["attrs"]) {
                            attributes.retain(|a| !is_cfg(a));
                        }

                        item
                    };
                    let (all, of_processors) = without_processors(value.fields());
                    left_out = of_processors;
                    let useful = all.into_iter().filter(|(_, item)| is_useful(item));
                    items = Vec::new();

                    for (id, item) in useful {
                        notes.extend(id.parse::<Id>().ok().zip(Note::of(&item)));
                        items.push((id, keep(item)));
                    }

                    complete_paths(&mut items);
                }
                "paths" => {
                    for (id, p) in value.fields().into_iter().filter_map(|(k, v)| Some((k.parse::<Id>().ok()?, v))) {
                        let path = p.get("path")?.items().iter().filter_map(|s| s.str().map(String::from)).collect();
                        let kind = p.get("kind")?.str()?.to_string();
                        declared.insert(id, Declared { path, kind, own: p.get("crate_id")?.number()? == 0.0 });
                        order.push(id);
                    }
                }
                _ => {}
            }
        }

        declared.retain(|id, _| !left_out.contains(id));
        order.retain(|id| !left_out.contains(id));
        let index = items.into_iter().filter_map(|(k, v)| Some((k.parse::<Id>().ok()?, v))).collect();
        let (paths, whole) = (Vec::new(), Vec::new());
        let (root, name) = (root?, name.to_string());
        let mut docs = Rustdoc { name, format, index, declared, order, paths, whole, notes, root };
        docs.name_unstable();
        docs.mark_seen();
        // An item gets a path that the crate shows, if it has one.
        let mut shown = HashSet::new();
        docs.find_paths(root, false, &mut shown);
        docs.find_paths(root, true, &mut shown);
        Some(docs)
    }

    pub fn item(&self, id: Id) -> Option<&Json> {
        self.index.get(&id)
    }
    pub fn declared(&self, id: Id) -> Option<&Declared> {
        self.declared.get(&id)
    }
    pub fn kind(&self, id: Id) -> &str {
        self.declared(id).map(|d| d.kind.as_str()).unwrap_or("")
    }
    /// The shortest public path of this item.
    pub fn public(&self, id: Id) -> Option<&str> {
        self.paths.iter().find(|(of, ..)| *of == id).map(|(.., path)| path.as_str())
    }

    /// The crate, and then all public paths, the shortest one of an item first.
    pub fn paths(&self) -> impl Iterator<Item = (Id, &str)> {
        let inside = self.paths.iter().map(|(id, _, path)| (*id, path.as_str()));
        std::iter::once((self.root, self.name.as_str())).chain(inside)
    }
    pub fn whole(&self) -> impl Iterator<Item = (Id, &str)> {
        self.whole.iter().map(|(id, path)| (*id, path.as_str()))
    }
    pub fn note(&self, id: Id) -> Option<&Note> {
        self.notes.get(&id)
    }

    pub fn items(&self) -> impl Iterator<Item = (Id, &Json)> {
        self.index.iter().map(|(id, item)| (*id, item))
    }
    pub fn all_declared(&self) -> impl Iterator<Item = (Id, &Declared)> {
        self.declared.iter().map(|(id, declared)| (*id, declared))
    }

    /// Gives the item a number that nothing has.
    pub fn add(&mut self, item: Json) -> Id {
        let new = self.free_number();
        self.index.insert(new, item);
        new
    }
    fn free_number(&self) -> Id {
        self.declared.keys().chain(self.index.keys()).max().map_or(0, |last| last + 1)
    }
    /// Adds an `impl` for this type of the crate.
    pub fn add_impl(&mut self, of: Id, imp: Json) -> Id {
        let new = self.add(imp);
        self.add_to(of, "impls", new);
        new
    }
    /// Adds a number to this list of a type or a trait.
    pub fn add_to(&mut self, of: Id, list: &str, new: Id) {
        let of = self.index.get_mut(&of).and_then(|item| item.at_mut(&["inner"])?.only_mut());

        if let Some(Json::Array(all)) = of.and_then(|data| data.at_mut(&[list])) {
            all.push(Json::Int(new as i64));
        }
    }

    /// Adds a mark that `rustdoc` doesn't have to what it says about a type.
    pub fn mark(&mut self, of: Id, mark: &str) {
        let of = self.index.get_mut(&of).and_then(|item| item.at_mut(&["inner"])?.only_mut());

        if let Some(Json::Object(about)) = of {
            about.push((mark.into(), Json::Bool(true)));
        }
    }

    /// What `Docs::read` reads: a table for each thing that it doesn't look for, and the items, a
    /// line for each. It parses only those that a program needs.
    pub fn write(&self) -> String {
        let mut out = format!("format {}\n", self.format);
        let mut table = |name: &str, lines: Vec<String>| {
            _ = writeln!(out, "{name} {}", lines.len());
            lines.iter().for_each(|line| _ = writeln!(out, "{line}"));
        };

        let declared = self.order.iter().map(|id| {
            let Declared { path, kind, own } = &self.declared[id];
            format!("{id} {} {kind} {}", u8::from(*own), path.join("::"))
        });
        table("declared", declared.collect());

        let paths = self.paths.iter().map(|(id, shown, path)| format!("{id} {} {path}", *shown as u8));
        table("paths", paths.collect());
        table("whole", self.whole.iter().map(|(module, path)| format!("{module} {path}")).collect());
        table(
            "operators",
            self.find_operators().into_iter().map(|(.., id, key, of)| format!("{id} {key} {of}")).collect(),
        );
        table("others", self.find_for_others().into_iter().map(|(of, id)| format!("{of} {id}")).collect());
        table("traits", self.find_of_others());
        table("conversions", self.conversions().map(|id| id.to_string()).collect());
        table("aliases", self.aliases().map(|(alias, of)| format!("{alias} {of}")).collect());
        table("hiding", self.hiding().into_iter().map(|(alias, of)| format!("{alias} {of}")).collect());

        let mut items: Vec<_> = self.index.iter().collect();
        items.sort_by_key(|(id, _)| **id);
        _ = writeln!(out, "items {}", items.len());

        for (id, item) in items {
            _ = write!(out, "{id} ");
            item.write(&mut out);
            out.push('\n');
        }

        out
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

        let mut next = self.free_number();

        for (alias, of) in names {
            let Some(is) = self.index.get(&alias).map(|item| inner(item).1) else { continue };
            let (Some(meant), Some(generics)) = (is.get("type"), is.get("generics")) else { continue };

            // An `AtomicPtr<T>` has a pointer in it.
            if generics.get("params").is_none_or(|params| !params.items().is_empty()) {
                continue;
            }

            let is_its = |imp: &Json| {
                let is_own = imp.has("trait").is_none() && imp.get("for") == Some(meant);
                is_own || is_about_type(imp)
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
        params.into_iter().filter(|p| is_seen(p) || self.is_open(of, data, p)).map(|p| (of, p.to_string())).collect()
    }
    /// Does Rust ask what this parameter is, as the `T = f64` of a `Polygon.new`? A method for
    /// only the usual one settles it, as `IndexMap.new` does with the hasher.
    fn is_open(&self, of: Id, data: &Json, param: &str) -> bool {
        let params = data.get("generics").and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default();
        let is_type = |p: &&Json| p.get("kind").is_some_and(|k| k.get("lifetime").is_none());
        let Some((at, p)) = params.iter().filter(is_type).enumerate().find(|(_, p)| name(p) == param) else {
            return false;
        };
        let default = p.get("kind").and_then(|k| k.get("type")?.has("default"));

        // Others are an own type of the crate that programs leave alone, and it can be private.
        if !default.is_some_and(|t| t.get("primitive").is_some() || t.any(&|t| t.get("dyn_trait").is_some())) {
            return false;
        }

        let own = ids(data.get("impls")).into_iter().filter_map(|i| Some(inner(self.index.get(&i)?).1));
        let mut own = own.filter(|i| i.has("trait").is_none()).filter_map(|i| i.get("for")).peekable();
        let is_for_all = |t: &Json| {
            let path = t.get("resolved_path").filter(|p| p.get("id").and_then(id) == Some(of));
            let args = path.and_then(|p| p.get("args")?.get("angle_bracketed")?.get("args")).map(|a| a.items());
            let is = args.unwrap_or_default().iter().filter(|a| a.get("lifetime").is_none()).nth(at);
            is.is_some_and(|t| t.any(&|t| t.get("generic").is_some()))
        };
        own.peek().is_some() && own.all(is_for_all)
    }

    fn find_paths(&mut self, root: Id, with_hidden: bool, all_shown: &mut HashSet<String>) {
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

                // `pub use util::InitExt as _` in a prelude lends the methods, and no name.
                if short == "_" {
                    continue;
                }

                let full = format!("{path}::{short}");

                if self.index.get(&target).is_some_and(|t| inner(t).0 == "module") {
                    modules.push_back((target, full.clone()));
                }

                self.add_whole(target, &full);

                // `clap` hides its macro `Parser`, and shows the trait with that name.
                let is_macro = self.kind(target).contains("macro") || self.kind(target).starts_with("proc_");

                let shown = if !with_hidden {
                    all_shown.insert(full.clone());
                    Shown::ToAll
                } else if !is_macro && !all_shown.contains(&full) {
                    Shown::Hidden
                } else {
                    Shown::InName
                };
                self.paths.push((target, shown, full));
            }
        }
    }
    /// `path` shows this whole module, if it is one of another crate.
    fn add_whole(&mut self, module: Id, path: &str) {
        let is_module = self.declared(module).is_some_and(|d| !d.own && d.kind == "module");
        let whole = (module, path.to_string());

        if is_module && !self.whole.contains(&whole) {
            self.whole.push(whole);
        }
    }

    /// `&path / "name"` comes before `&mut path / "name"`, for a type that has both.
    fn find_operators(&self) -> Vec<(bool, Id, &'static str, Id)> {
        let key = |item: &Json| {
            let tr = inner(item).1.has("trait")?;
            let declared = self.declared(tr.get("id").and_then(id)?)?;
            let is_std = matches!(&declared.path[..], [krate, module, ..]
                if krate == "core" && ["ops", "cmp", "convert"].contains(&module.as_str()));
            super::OPERATORS.iter().find(|o| is_std && declared.path.last().is_some_and(|n| n == o.0)).map(|o| o.1)
        };
        let impls = self.index.iter().filter(|(_, item)| inner(item).0 == "impl");
        let about = |(id, item): (&Id, &Json)| {
            let (key, imp) = (key(item)?, inner(item).1);
            let (left, right) = (imp.get("for")?, right_of(imp));

            // Two values of one type are compared without a function of the crate.
            if key == super::EQ && right.is_none_or(|right| right == left || is_any_type(right)) {
                return None;
            }

            // `2.0 * vector`, and `[1, 2] == hash`
            let is_of_rust = |t: &Json| ["primitive", "array", "slice"].iter().any(|kind| t.get(kind).is_some());
            let is_left = key != super::FROM && is_of_rust(left);
            let of = type_behind(left).or_else(|| type_behind(right.filter(|_| is_left)?))?;
            let is_changing = left.get("borrowed_ref").and_then(|t| t.get("is_mutable")).is_some_and(Json::is_true);
            Some((is_changing, *id, key, of))
        };
        let mut out: Vec<_> = impls.filter_map(about).collect();
        out.sort();
        out
    }
    /// The impls here for types of other crates, after the type.
    fn find_for_others(&self) -> Vec<(Id, Id)> {
        let of = |item: &Json| {
            let (kind, data) = inner(item);
            let of = data.get("for").and_then(|f| f.get("resolved_path")?.get("id")).and_then(id)?;
            (kind == "impl" && self.declared(of).is_some_and(|d| !d.own)).then_some(of)
        };
        let mut out: Vec<_> = self.index.iter().filter_map(|(id, item)| Some((of(item)?, *id))).collect();
        out.sort();
        out
    }
    /// The impls for traits of other crates, without those of Rust's library: the trait, the impl, and
    /// the types in the brackets of the trait.
    fn find_of_others(&self) -> Vec<String> {
        let of = |item: &Json| {
            let (kind, imp) = inner(item);
            let tr = imp.has("trait").filter(|_| kind == "impl" && imp.has("blanket_impl").is_none())?;
            let (tr, args) = (tr.get("id").and_then(id)?, tr.has("args"));
            let declared = self.declared(tr).filter(|d| !d.own)?;
            let is_std = super::import::STD.contains(&declared.path[0].as_str());
            (!is_std).then(|| (tr, super::docs::types_asked(args, &self.declared)))
        };
        let all = self.index.iter().filter_map(|(id, item)| of(item).map(|(tr, types)| (tr, *id, types)));
        let mut all: Vec<_> = all.collect();
        all.sort();
        let line = |(tr, id, types): &(Id, Id, Vec<Id>)| {
            types.iter().fold(format!("{tr} {id}"), |line, of| format!("{line} {of}"))
        };
        all.iter().map(line).collect()
    }
    /// The impls of `From` and `Into`.
    fn conversions(&self) -> impl Iterator<Item = Id> + '_ {
        let is_one = |item: &Json| {
            let (kind, imp) = inner(item);
            let tr = imp.has("trait").and_then(|t| t.get("id")).and_then(id);
            // Each type has the `impl<T> From<T> for T` of Rust's library.
            let path =
                tr.filter(|_| kind == "impl" && imp.has("blanket_impl").is_none()).and_then(|t| self.declared(t));
            path.is_some_and(|d| super::docs::converts(&d.path).is_some())
        };
        self.index.iter().filter(move |(_, item)| is_one(item)).map(|(id, _)| *id)
    }
    /// The `type` lines that give a type of a crate another name, and which type that is.
    pub fn aliases(&self) -> impl Iterator<Item = (Id, Id)> + '_ {
        self.index.iter().filter(|(_, item)| inner(item).0 == "type_alias").filter_map(|(alias, item)| {
            let of = inner(item).1.get("type")?.get("resolved_path")?.get("id").and_then(id)?;
            Some((*alias, of))
        })
    }
    /// The aliases with a private type in their brackets, directly or behind one more name, and the
    /// type behind all the names.
    fn hiding(&self) -> Vec<(Id, Id)> {
        let public = self.all_public();
        let of = |alias: Id| {
            let paths = self.behind(alias);
            let hides = paths.iter().any(|path| !self.private_in(path, &public).is_empty());
            paths.last().filter(|_| hides)?.get("id").and_then(id)
        };
        self.aliases().filter_map(|(alias, _)| Some((alias, of(alias)?))).collect()
    }
    /// The private types that a public `type` line has in its brackets.
    pub fn hidden_in_aliases(&self) -> BTreeSet<Id> {
        let public = self.all_public();
        let aliases = self.aliases().map(|a| a.0).filter(|alias| public.contains(alias));
        aliases.flat_map(|alias| self.behind(alias)).flat_map(|path| self.private_in(path, &public)).collect()
    }
    /// The private types of the values that a constant is, or that a trait makes of any other one,
    /// as the `type Tokenizer<T> = …` of a filter does. Most crates have none, and looking at all
    /// that is private takes time.
    pub fn private_values(&self) -> BTreeSet<Id> {
        let public = self.all_public();
        let is_around = |about: &Json| {
            let params = about.get("generics").and_then(|g| g.get("params")).map(|p| p.items()).unwrap_or_default();
            params.iter().any(|p| p.get("kind").is_some_and(|k| k.get("type").is_some()))
        };
        let mut types: Vec<&Json> = Vec::new();

        for (at, item) in &self.index {
            match inner(item) {
                ("constant", about) if public.contains(at) => types.extend(about.get("type")),
                ("assoc_type", about) if is_around(about) => types.extend(about.has("type")),
                _ => {}
            }
        }

        types.into_iter().flat_map(|t| self.private_in(t, &public)).collect()
    }
    fn all_public(&self) -> HashSet<Id> {
        self.paths.iter().map(|(id, ..)| *id).collect()
    }
    /// What an alias stands for, through all the aliases in between.
    fn behind(&self, alias: Id) -> Vec<&Json> {
        let mut about = self.item(alias).map(|i| inner(i).1);
        let mut paths = Vec::new();

        // A `type` line can't lead back to itself.
        while let Some(path) = about.and_then(|a| a.get("type")?.get("resolved_path")) {
            paths.push(path);
            let next = path.get("id").and_then(id).and_then(|id| self.item(id)).map(inner);
            about = next.filter(|(kind, _)| *kind == "type_alias").map(|(_, about)| about);
        }

        paths
    }
    fn private_in(&self, path: &Json, public: &HashSet<Id>) -> BTreeSet<Id> {
        let found = RefCell::new(BTreeSet::new());

        path.any(&|t| {
            let own = t.get("resolved_path").and_then(|p| p.get("id")).and_then(id);
            let is_type = |id: &Id| matches!(self.kind(*id), "struct" | "enum");
            let is_private = |id: &Id| self.item(*id).is_some() && !public.contains(id);
            found.borrow_mut().extend(own.filter(is_type).filter(is_private));
            false
        });
        found.into_inner()
    }
}

#[test]
fn deep_types_fit_in_a_small_stack() {
    let nested = |depth: usize| {
        let (start, end) = (r#"{"a":["#.repeat(depth / 2 - 2), "]}".repeat(depth / 2 - 2));
        format!(r#"{{"root":1,"paths":{{}},"index":{{"1":{{"inner":{start}1{end}}}}}}}"#)
    };
    let read = move || {
        let deep = Rustdoc::read("deep", &nested(MAX_DEPTH)).map(|docs| docs.write());
        let deep = deep.and_then(|text| super::docs::Docs::read("deep", text, &|_| None));
        assert!(deep.is_some_and(|docs| docs.item(1).is_some()));
        assert!(Rustdoc::read("deep", &nested(MAX_DEPTH * 100)).is_none());
    };
    std::thread::Builder::new().stack_size(1 << 20).spawn(read).unwrap().join().unwrap();
}

/// Two private modules with `use super::*`, as Rust 1.101 writes them for `--document-private-items`.
#[test]
fn a_private_use_leads_nowhere() {
    let module = |name: &str, visibility: &str, items: &str| {
        format!(r#"{{"name":"{name}","visibility":{visibility},"inner":{{"module":{{"items":[{items}]}}}}}}"#)
    };
    let above = |module: &str| {
        let visibility = format!(r#"{{"restricted":{{"parent":1,"path":"::{module}"}}}}"#);
        format!(
            r#"{{"name":null,"visibility":{visibility},"inner":{{"use":{{"name":"super","id":0,"is_glob":true}}}}}}"#
        )
    };
    let one = r#"{"name":"One","visibility":"public","inner":{"struct":{}}}"#;
    let shown = r#"{"name":null,"visibility":"public","inner":{"use":{"name":"One","id":5,"is_glob":false}}}"#;
    let items = [
        module("two", r#""public""#, "1,2,6"),
        module("first", r#""crate""#, "3,5"),
        module("second", r#""crate""#, "4"),
        above("first"),
        above("second"),
        one.into(),
        shown.into(),
    ];
    let index: Vec<String> = items.iter().enumerate().map(|(id, item)| format!(r#""{id}":{item}"#)).collect();
    let docs = Rustdoc::read("two", &format!(r#"{{"root":0,"paths":{{}},"index":{{{}}}}}"#, index.join(",")));
    let mut paths: Vec<String> = docs.unwrap().paths.into_iter().map(|(_, _, path)| path).collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths, ["two::One", "two::first", "two::first::One", "two::second"]);
}
