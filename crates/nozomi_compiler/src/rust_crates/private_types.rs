//! Types that only their crate can name. `rustdoc` leaves out what such a type can do, unless it
//! shows everything that is private. From there we take what a program can see of it:
//!
//! - what `await` gives for a future, such as the `Read` of `tokio`'s
//!   `fn read(…) -> Read<'_, Self>`
//! - the associated types of one in a public `type` line, such as the `CounterVecBuilder` of
//!   `prometheus`' `type CounterVec = MetricVec<CounterVecBuilder>`

use super::docs::{id, ids, inner, name, Docs, Id, MAX_DEPTH};
use super::import::{future_impl, STD};
use crate::json::{parse_nested, Json};
use std::collections::BTreeSet;

/// `text` is the JSON of a crate. `with_private` makes the one that shows everything.
pub fn with_private_types(name: &str, text: String, with_private: &dyn Fn() -> Option<String>) -> String {
    let Some(docs) = Docs::read(name, &text, &|_| None) else { return text };
    let (futures, hidden) = (futures(&docs), docs.hidden_in_aliases());

    if futures.is_empty() && hidden.is_empty() {
        return text;
    }

    let whole = with_private().and_then(|whole| Docs::read(name, &whole, &|_| None));
    whole.and_then(|whole| add(&docs, &whole, &futures, &hidden, &text)).unwrap_or(text)
}

/// The private types that a function gives, if this crate has futures at all.
fn futures(docs: &Docs) -> BTreeSet<Id> {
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

/// The JSON with what each of these gives. In the other JSON, everything has another number.
fn add(docs: &Docs, whole: &Docs, futures: &BTreeSet<Id>, hidden: &BTreeSet<Id>, text: &str) -> Option<String> {
    let mut all = parse_nested(text, MAX_DEPTH)?;
    let numbers = docs.items().map(|(id, _)| id).chain(docs.all_declared().map(|(id, _)| id));
    let mut last = numbers.max()?;

    let renumber = |json: &mut Json| {
        each_id(json, &mut |number| {
            let Some(declared) = whole.declared(*number) else { return };
            let known = docs.all_declared().find(|(_, d)| d.path == declared.path && d.kind == declared.kind);

            *number = known.map_or(NOWHERE, |(id, _)| id);
        })
    };

    for own in futures.union(hidden) {
        let Some(it) = docs.declared(*own) else { continue };
        let same = whole.all_declared().find(|(_, d)| d.own && d.kind == it.kind && d.path == it.path);
        let Some((there, about)) = same.and_then(|(id, _)| Some((id, inner(whole.item(id)?).1))) else { continue };

        let future = future_impl(whole, there, about).filter(|_| futures.contains(own));
        let others = ids(about.get("impls")).into_iter().filter_map(|i| own_impl(whole, i));
        let imps = future.into_iter().chain(others.filter(|_| hidden.contains(own)));

        for imp in imps {
            let types = ids(imp.get("items")).into_iter().filter_map(|id| whole.item(id));
            let is_seen = |i: &&Json| inner(i).0 == "assoc_type" && (hidden.contains(own) || name(i) == "Output");
            let types: Vec<&Json> = types.filter(is_seen).collect();

            if types.is_empty() {
                continue;
            }

            let mut imp = imp.clone();
            renumber(&mut imp);
            let tr = imp.get("trait").and_then(|t| t.get("id")).and_then(id);
            let mut own_types = Vec::new();

            for t in types {
                let mut t = t.clone();
                renumber(&mut t);
                last += 1;
                own_types.push(Json::Int(last as i64));
                add_item(&mut all, last, t)?;
            }

            last += 1;
            *imp.at_mut(&["items"])? = Json::Array(own_types);
            let imp = Json::Object(vec![("impl".into(), imp)]);
            add_item(&mut all, last, Json::Object(vec![("name".into(), Json::Null), ("inner".into(), imp)]))?;

            let to_type = Some((*own, "impls"));
            let to_trait = tr.filter(|_| hidden.contains(own)).map(|tr| (tr, "implementations"));

            for (of, list) in to_type.into_iter().chain(to_trait) {
                let of = all.at_mut(&["index", &of.to_string(), "inner"]).and_then(Json::only_mut);

                if let Some(Json::Array(impls)) = of.and_then(|of| of.at_mut(&[list])) {
                    impls.push(Json::Int(last as i64));
                }
            }
        }
    }

    let mut out = String::new();
    all.write(&mut out);
    Some(out)
}
/// An `impl` of a trait of this crate for one type.
fn own_impl(whole: &Docs, imp: Id) -> Option<&Json> {
    let imp = inner(whole.item(imp)?).1;
    let tr = imp.has("trait")?.get("id").and_then(id)?;
    (whole.declared(tr)?.own && imp.has("blanket_impl").is_none()).then_some(imp)
}
fn add_item(all: &mut Json, id: Id, item: Json) -> Option<()> {
    let Json::Object(items) = all.at_mut(&["index"])? else { return None };
    items.push((id.to_string(), item));
    Some(())
}

/// The number of a type that the first JSON says nothing about.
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
