//! Which types of a crate still use what they borrow when they go away, as a `Box<dyn Fn() + 'a>`
//! in a private field does. `rustdoc` leaves out private fields, so `rustc` has to say it.

use super::ask::{ask, Answer};
use super::docs::{inner, Id};
use super::rustdoc::Rustdoc;
use crate::json::Json;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// Marks such a type.
pub const USES_BORROWS: &str = "uses_borrows_at_end";

/// Marks one that has to borrow for exactly as long as it says, as with a `RefCell<Vec<&'a str>>`
/// in it: what it gets through a `&` can stay in there.
pub const FIXES_BORROWS: &str = "fixes_borrows";

/// What a type parameter can be: anything, an array as for a `SmallVec`, or something to write
/// to as for a `BufWriter`.
const GIVEN: [&str; 3] = ["&'a u8", "[&'a u8; 1]", "&'a mut Vec<u8>"];

/// The types that can borrow, with what stands in their brackets for a borrow of `'a`.
fn questions(docs: &Rustdoc) -> Vec<(Id, String)> {
    let mut found = Vec::new();

    for (id, item) in docs.items() {
        let all = GIVEN.map(|given| question(docs, id, item, given));
        found.extend(all.into_iter().flatten().map(|ty| (id, ty)));
    }

    found.sort_by(|a, b| (&a.1, a.0).cmp(&(&b.1, b.0)));
    found.dedup();
    found
}
/// `given` stands for each type parameter.
fn question(docs: &Rustdoc, id: Id, item: &Json, given: &str) -> Option<String> {
    let (kind, data) = inner(item);

    if !matches!(kind, "struct" | "enum" | "union") {
        return None;
    }

    let path = path(docs, id)?;
    let params = data.get("generics")?.get("params")?.items();
    let mut args = Vec::new();

    for (kind, about) in params.iter().filter_map(|p| p.get("kind")?.only()) {
        match kind {
            "lifetime" => args.push("'a"),
            _ if about.has("default").is_some() => {}
            "type" => args.push(given),
            _ => args.push("1"),
        }
    }

    let can_borrow = args.contains(&"'a") || args.contains(&given);
    can_borrow.then(|| format!("{path}<{}>", args.join(", ")))
}
/// Not everything in `alloc` is stable there: `io::BufWriter` is only a part of `std`.
fn path(docs: &Rustdoc, id: Id) -> Option<String> {
    let declared = docs.declared(id)?.path.as_slice();

    match (docs.public(id), declared) {
        (Some(path), _) if !matches!(path.split("::").next()?, "alloc" | "core") => Some(path.into()),
        (Some(path), _) => Some(format!("std::{}", path.split_once("::")?.1)),
        (None, [krate, module, .., name]) if matches!(krate.as_str(), "alloc" | "core") => {
            Some(format!("std::{module}::{name}"))
        }
        _ => None,
    }
}
/// A program where the value goes away after what it borrows, which is only right if its end
/// doesn't look at that.
fn line(ty: &str) -> String {
    format!(
        "const _: fn() = {{ fn keep<'a>(_: &mut Option<{ty}>, _: &'a u8) {{}} \
         fn test() {{ let mut a = None; let b = 0; keep(&mut a, &b); }} test }};"
    )
}

/// A program where the value would have to borrow for a shorter time than it says.
fn shorter(ty: &str) -> String {
    format!(
        "const _: () = {{ fn keep<'a>(_: &{ty}, _: &'a u8) {{}} \
         fn test<'x>(a: &{}) {{ let b = 0; keep(a, &b); }} }};",
        ty.replace("'a", "'x")
    )
}

/// Marks those that `rustc` finds, which knows where the crate is.
pub fn add_ends(docs: &mut Rustdoc, rustc: &(dyn Fn() -> Command + Sync), work: &Path) {
    let open = questions(docs);
    let lines: Vec<String> = open.iter().flat_map(|(_, ty)| [line(ty), shorter(ty)]).collect();
    let answers = ask(&lines, "E0597", "ends", rustc, work).unwrap_or_default();
    let marks = open.iter().flat_map(|q| [(q.0, USES_BORROWS), (q.0, FIXES_BORROWS)]);
    let found: BTreeSet<_> = marks.zip(answers).filter(|(_, a)| *a == Answer::Mistake).map(|(m, _)| m).collect();
    found.into_iter().for_each(|(id, mark)| docs.mark(id, mark));
}
