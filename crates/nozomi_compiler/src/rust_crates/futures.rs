//! Futures that only their crate can name, such as the `Read` of `tokio`'s
//! `fn read(…) -> Read<'_, Self>`. `rustdoc` leaves out what such a type can do, unless it
//! shows everything that is private. From there we take what `await` gives, and nothing else.

use super::docs::{id, ids, inner, name, Docs, Id, MAX_DEPTH};
use super::import::{future_impl, STD};
use crate::json::{parse_nested, Json};
use std::collections::BTreeSet;

/// `text` is the JSON of a crate. `with_private` makes the one that shows everything.
pub fn with_futures(name: &str, text: String, with_private: &dyn Fn() -> Option<String>) -> String {
    let Some(docs) = Docs::read(name, &text, &|_| None) else { return text };
    let unknown = unknown(&docs);

    if unknown.is_empty() {
        return text;
    }

    let whole = with_private().and_then(|whole| Docs::read(name, &whole, &|_| None));
    whole.and_then(|whole| add(&docs, &whole, &unknown, &text)).unwrap_or(text)
}

/// The private types that a function gives, if this crate has futures at all.
fn unknown(docs: &Docs) -> BTreeSet<Id> {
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

/// The JSON with what makes each of these a future. In the other JSON, everything has
/// another number.
fn add(docs: &Docs, whole: &Docs, unknown: &BTreeSet<Id>, text: &str) -> Option<String> {
    let mut all = parse_nested(text, MAX_DEPTH)?;
    let numbers = docs.items().map(|(id, _)| id).chain(docs.all_declared().map(|(id, _)| id));
    let mut last = numbers.max()?;

    for own in unknown {
        let Some(path) = docs.declared(*own).map(|d| &d.path) else { continue };
        let same = whole.all_declared().find(|(_, d)| d.own && d.kind == "struct" && d.path == *path);
        let Some((there, _)) = same else { continue };
        let Some(imp) = whole.item(there).and_then(|t| future_impl(whole, there, inner(t).1)) else { continue };
        let outputs = ids(imp.get("items")).into_iter().filter_map(|id| whole.item(id));
        let Some(output) = outputs.into_iter().find(|i| name(i) == "Output") else { continue };

        let (mut imp, mut output) = (imp.clone(), output.clone());
        let renumber = |json: &mut Json| {
            each_id(json, &mut |number| {
                let Some(declared) = whole.declared(*number) else { return };
                let known = docs.all_declared().find(|(_, d)| d.path == declared.path && d.kind == declared.kind);

                *number = known.map_or(NOWHERE, |(id, _)| id);
            })
        };
        renumber(&mut imp);
        renumber(&mut output);

        *imp.at_mut(&["items"])? = Json::Array(vec![Json::Int(last as i64 + 1)]);
        let imp = Json::Object(vec![("impl".into(), imp)]);
        let imp = Json::Object(vec![("name".into(), Json::Null), ("inner".into(), imp)]);

        let Json::Object(items) = all.at_mut(&["index"])? else { return None };
        items.push(((last + 1).to_string(), output));
        items.push(((last + 2).to_string(), imp));
        let of = all.at_mut(&["index", &own.to_string(), "inner"])?.only_mut()?;

        if let Some(Json::Array(impls)) = of.at_mut(&["impls"]) {
            impls.push(Json::Int(last as i64 + 2));
        }

        last += 2;
    }

    let mut out = String::new();
    all.write(&mut out);
    Some(out)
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
