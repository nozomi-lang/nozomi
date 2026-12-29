//! What a trait of a Rust crate asks of a type that the program gives it, and of the borrows
//! that Rust lends its methods.

use super::threads::{stays, Need};
use crate::check::CheckError;
use crate::core::{Program, RustImpl, RustMethod, TypeDef};
use crate::link::short_name;

pub fn check(p: &Program) -> Vec<CheckError> {
    let impls = p.types.iter().flat_map(|t| t.rust_impls.iter().map(move |i| (t, i)));
    impls
        .flat_map(|(t, i)| of_type(p, t, i).into_iter().chain(i.methods.iter().filter_map(|m| of_method(p, i, m))))
        .collect()
}

fn of_type(p: &Program, t: &TypeDef, i: &RustImpl) -> Option<CheckError> {
    let (tr, short) = (&p.crates.traits[&i.tr], short_name(&i.tr));
    let refused = |why: String, help: &str| {
        let mut e =
            CheckError::new("missing-impl", &i.span, format!("`{}` can't have the trait `{short}`: {why}", t.ty));
        e.help = Some(help.into());
        Some(e)
    };

    if tr.is_static && p.holds(&t.ty) {
        let why =
            "Rust can keep it for as long as it wants, and there is a borrow in it, or a function, which can have one";
        return refused(why.into(), "let it have the value itself, or a copy made with `.clone`");
    }

    let [send, sync] = tr.on_threads;
    let on_one = send.then(|| stays(p, &t.ty, Need::Send)).flatten();
    let shared = || sync.then(|| stays(p, &t.ty, Need::Sync)).flatten();
    let found = on_one.or_else(shared)?;
    let why = format!("other threads can use it, and the `{found}` in it has to stay on one");
    refused(why, "for a shared value that changes, use a `Mutex`")
}

fn of_method(p: &Program, i: &RustImpl, m: &RustMethod) -> Option<CheckError> {
    let f = p.fns.get(&m.core)?;
    let shown = &p.crates.traits[&i.tr].shown[&m.name][0];
    let name = |i: usize| match f.params.get(i) {
        // `title_2`, where the number makes it unlike other names.
        Some((name, _)) => format!("`{}`", name.rsplit_once('_').map_or(name.as_str(), |n| n.0)),
        None => "an argument".into(),
    };
    let refused = |what: String, help: &str| {
        let mut e = CheckError::new("borrow-outlives-value", &m.span, what);
        e.help = Some(format!("in Rust the method is `{shown}`: {help}"));
        Some(e)
    };

    if let Some(k) = f.lending.kept.first() {
        let what = format!("`{}` keeps a borrow of {} in {}", m.name, name(k.from), name(k.into));
        return refused(what, "Rust lends the value only for the call, so keep a copy, made with `.clone`");
    }

    let is_other = |r: &&(usize, bool)| m.gives.holds_borrow() && !m.lends.contains(&r.0);
    let (from, _) = f.lending.returned.iter().find(is_other)?;
    refused(format!("`{}` returns a borrow of {}", m.name, name(*from)), "its result borrows from something else")
}
