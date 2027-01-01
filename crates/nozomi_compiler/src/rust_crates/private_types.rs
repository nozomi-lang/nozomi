//! Types that only their crate can name. `rustdoc` leaves out what such a type can do, unless it
//! shows everything that is private. From there we take what a program can see of it:
//!
//! - what `await` gives for a future, such as the `Read` of `tokio`'s
//!   `fn read(…) -> Read<'_, Self>`
//! - the associated types of one in a public `type` line, such as the `CounterVecBuilder` of
//!   `prometheus`' `type CounterVec = MetricVec<CounterVecBuilder>`
//! - the traits of one that a constant has or that a trait makes of another type, such as the
//!   `SchemaFlagList` of `tantivy`'s `STORED`. A program can keep such a value in a name.

use super::docs::{id, ids, inner, name, Docs, Id};
use super::import::{future_impl, STD};
use super::rustdoc::Rustdoc;
use crate::json::Json;
use std::collections::BTreeSet;

/// Marks a private type whose values a program can keep.
pub const IS_VALUE: &str = "is_private_value";

/// `with_private` makes the docs of the crate that show everything.
pub fn add_private_types(docs: &mut Rustdoc, with_private: &dyn Fn() -> Option<Docs>) {
    let (futures, hidden, kept) = (futures(docs), docs.hidden_in_aliases(), docs.private_values());

    if futures.is_empty() && hidden.is_empty() && kept.is_empty() {
        return;
    }

    if let Some(whole) = with_private() {
        for ty in futures.union(&hidden) {
            add(docs, &whole, *ty, futures.contains(ty), hidden.contains(ty));
        }

        add_values(docs, &whole, &kept);
    }
}

/// The private types that a function gives, if this crate has futures at all.
fn futures(docs: &Rustdoc) -> BTreeSet<Id> {
    let is_future = |d: &super::docs::Declared| {
        STD.contains(&d.path[0].as_str()) && d.path.last().is_some_and(|n| n == "Future" || n == "IntoFuture")
    };

    if !docs.all_declared().any(|(_, d)| is_future(d)) {
        return BTreeSet::new();
    }

    let given = docs.items().filter_map(|(_, item)| {
        let ("function", data) = inner(item) else { return None };
        data.get("sig")?.has("output")?.get("resolved_path")?.get("id").and_then(id)
    });
    let is_empty = |ty: &Id| {
        let of = docs.item(*ty).map(inner);
        of.is_some_and(|(kind, data)| kind == "struct" && data.get("impls").is_some_and(|i| i.items().is_empty()))
    };
    given.filter(is_empty).collect()
}

/// Adds what this type gives.
fn add(docs: &mut Rustdoc, whole: &Docs, own: Id, is_future: bool, is_hidden: bool) -> Option<()> {
    let it = docs.declared(own)?;
    let (there, _) = whole.all_declared().find(|(_, d)| d.own && d.kind == it.kind && d.path == it.path)?;
    let about = inner(whole.item(there)?).1;

    let future = future_impl(whole, there, about).filter(|_| is_future);
    let others = ids(about.get("impls")).into_iter().filter_map(|i| own_impl(whole, i));

    for imp in future.into_iter().chain(others.filter(|_| is_hidden)) {
        let types = ids(imp.get("items")).into_iter().filter_map(|id| whole.item(id));
        let is_seen = |i: &&Json| inner(i).0 == "assoc_type" && (is_hidden || name(i) == "Output");
        let types: Vec<Json> = types.filter(is_seen).map(|t| renumbered(t, docs, whole)).collect();

        if types.is_empty() {
            continue;
        }

        let mut imp = renumbered(imp, docs, whole);
        let tr = imp.get("trait").and_then(|t| t.get("id")).and_then(id);
        *imp.at_mut(&["items"])? = Json::Array(types.into_iter().map(|t| Json::Int(docs.add(t) as i64)).collect());

        let imp = Json::Object(vec![("impl".into(), imp)]);
        let new = docs.add_impl(own, Json::Object(vec![("name".into(), Json::Null), ("inner".into(), imp)]));

        if let Some(tr) = tr.filter(|_| is_hidden) {
            docs.add_to(tr, "implementations", new);
        }
    }

    Some(())
}
/// Adds the traits of these types, and what can be made from one.
fn add_values(docs: &mut Rustdoc, whole: &Docs, kept: &BTreeSet<Id>) {
    let paths: Vec<Vec<String>> = kept.iter().filter_map(|ty| Some(docs.declared(*ty)?.path.clone())).collect();
    let there: BTreeSet<Id> = whole.all_declared().filter(|(_, d)| paths.contains(&d.path)).map(|(id, _)| id).collect();
    let own = there.iter().filter_map(|ty| whole.item(*ty)).flat_map(|item| ids(inner(item).1.get("impls")));
    let is_it = |t: &Json| t.get("id").and_then(id).is_some_and(|id| there.contains(&id));
    let all: BTreeSet<Id> = own.chain(whole.conversions_with(&is_it)).collect();

    for imp in all.into_iter().filter_map(|i| Some(inner(whole.item(i)?).1)) {
        let is_written = imp.has("blanket_impl").is_none() && !imp.get("is_synthetic").is_some_and(Json::is_true);
        let Some(tr) = imp.has("trait").filter(|_| is_written) else { continue };
        let items = ids(imp.get("items")).into_iter().filter_map(|id| whole.item(id));
        let items: Vec<Json> = items.map(|item| renumbered(item, docs, whole)).collect();
        let (mut new, tr) = (renumbered(imp, docs, whole), renumbered(tr, docs, whole));
        let items = items.into_iter().map(|item| Json::Int(docs.add(item) as i64)).collect();
        let of = new.get("for").and_then(|t| t.get("resolved_path")?.get("id")).and_then(id);
        let (Some(of), Some(list)) = (of, new.at_mut(&["items"])) else { continue };
        *list = Json::Array(items);

        let new = Json::Object(vec![("impl".into(), new)]);
        let new = docs.add_impl(of, Json::Object(vec![("name".into(), Json::Null), ("inner".into(), new)]));
        tr.get("id").and_then(id).into_iter().for_each(|tr| docs.add_to(tr, "implementations", new));
    }

    kept.iter().for_each(|ty| docs.mark(*ty, IS_VALUE));
}
/// An `impl` of a trait of this crate for one type.
fn own_impl(whole: &Docs, imp: Id) -> Option<&Json> {
    let imp = inner(whole.item(imp)?).1;
    let tr = imp.has("trait")?.get("id").and_then(id)?;
    (whole.declared(tr)?.own && imp.has("blanket_impl").is_none()).then_some(imp)
}

/// In the docs that show everything, everything has another number.
fn renumbered(json: &Json, docs: &Rustdoc, whole: &Docs) -> Json {
    let mut json = json.clone();

    each_id(&mut json, &mut |number| {
        let Some(declared) = whole.declared(*number) else { return };
        let known = docs.all_declared().find(|(_, d)| d.path == declared.path && d.kind == declared.kind);

        *number = known.map_or(NOWHERE, |(id, _)| id);
    });

    json
}

/// The number of a type that the first docs say nothing about.
const NOWHERE: Id = u32::MAX as Id;

fn each_id(json: &mut Json, change: &mut dyn FnMut(&mut Id)) {
    match json {
        Json::Array(items) => items.iter_mut().for_each(|j| each_id(j, change)),
        Json::Object(fields) => {
            for (key, value) in fields {
                match (key.as_str(), id(value)) {
                    ("id", Some(mut number)) => {
                        change(&mut number);
                        *value = Json::Int(number as i64);
                    }
                    _ => each_id(value, change),
                }
            }
        }
        _ => {}
    }
}
