//! Two traits can give one type a method of the same name:
//!
//! ```text
//! impl Heat for Kettle
//!   let level &self = 90
//!
//! impl Water for Kettle
//!   let level &self = 2
//! ```
//!
//! Then the `level` of each trait gets a name of its own, `level#Heat` and `level#Water`, where
//! the trait declares it and where a type implements it. The checker finds out which one a
//! `kettle.level` means, or that nothing says so, and `choose` writes its name there. So what
//! comes after that knows nothing about it. `Heat.level kettle` is `kettle.level#Heat` here.

use super::each_expr::in_items;
use super::*;
use crate::check::{FLOATS, INTS};
use crate::eval::type_last_name;

/// The methods of each trait of the program and of crates, by its name.
type Traits = HashMap<String, Vec<Method>>;

struct Method {
    name: String,
    receiver: Option<Receiver>,
    /// How many arguments come after the `self`.
    count: usize,
}

/// Is it a `level#Heat`?
pub fn is_of_trait(name: &str) -> bool {
    name.split_once('#').is_some_and(|(_, tr)| tr.starts_with(char::is_uppercase))
}

/// Without the traits in it: `level` for `level#Heat`.
pub fn without_traits(text: &str) -> String {
    let mut parts = text.split('#');
    let mut all = parts.next().unwrap_or_default().to_string();

    for part in parts {
        let is_name = |c: char| c.is_alphanumeric() || c == '_';

        if all.ends_with(is_name) && part.starts_with(char::is_uppercase) {
            all.push_str(&part[length_of_trait(part)..]);
        } else {
            all.push('#');
            all.push_str(part);
        }
    }

    all
}

/// Of the `Heat` or the `Rust.pots.warm.Heat` that this text starts with.
fn length_of_trait(text: &str) -> usize {
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    let word = |from: usize| text[from..].find(|c| !is_name(c)).unwrap_or(text.len() - from);
    let mut end = word(0);
    let mut is_in_path = &text[..end] == "Rust";

    while let Some(next) = text[end..].strip_prefix('.').filter(|n| n.starts_with(is_name)) {
        let is_type = next.starts_with(char::is_uppercase);

        if !is_type && !is_in_path {
            break;
        }

        is_in_path &= !is_type;
        end += 1 + word(end + 1);
    }

    end
}

/// The methods that a type of the language has itself.
pub fn methods_of_built_in(ty: &str) -> impl Iterator<Item = &'static str> {
    built_in_methods(match ty {
        _ if INTS.contains(&ty) => "Integer",
        _ if FLOATS.contains(&ty) => "Float",
        _ => ty,
    })
}

/// Gives the methods that need one a name of their own, and returns those names.
pub(super) fn separate(
    items: &mut [Stmt],
    is_own: impl Fn(&Span) -> bool,
    of_crates: &HashMap<String, TraitMethod>,
    errors: &mut Vec<CheckError>,
) -> HashSet<String> {
    let mut traits = Traits::default();

    for item in items.iter() {
        if let Stmt::Trait(t) = item {
            if is_own(&t.span) {
                let vals = t.items.iter().filter_map(|i| if let Stmt::Val(v) = i { Some(Method::of(v)) } else { None });
                traits.insert(t.name.clone(), vals.collect());
            }
        }
    }

    let of_rust = rust_impls(items);
    let mut shared = same_names(items, &traits, &of_rust);

    if !of_crates.is_empty() {
        add_crates(items, of_crates, &mut traits);
    }

    if traits.is_empty() {
        return shared;
    }

    in_items(items, &mut |e| as_method(e, &traits, &mut shared, errors));
    in_items(items, &mut |e| as_fun(e, &traits, &mut shared, errors));

    for item in items.iter_mut() {
        let (of, items) = match item {
            Stmt::Trait(t) => (Some(t.name.clone()), &mut t.items),
            Stmt::Impl(i) => (trait_of(i, &of_rust), &mut i.items),
            _ => continue,
        };
        let Some(of) = of.filter(|of| traits.contains_key(of)) else { continue };
        let rename = |name: &mut String| {
            let own = format!("{name}#{of}");

            if shared.contains(&own) {
                *name = own;
            }
        };

        for item in items {
            match item {
                Stmt::Val(v) => rename(&mut v.name),
                Stmt::Fns { fns, .. } => fns.iter_mut().for_each(|f| rename(&mut f.name)),
                _ => {}
            }
        }
    }

    shared
}

/// Writes the names that the checker chose.
pub(super) fn choose(file: &mut File) {
    let chosen = crate::check::check_file_typed(file).2.versions;

    in_items(&mut file.items, &mut |e| {
        if let (ExprKind::Field(_, name), Some(own)) = (&mut e.kind, chosen.get(&e.span)) {
            if file.shared_names.contains(own) {
                name.clone_from(own);
            }
        }
    });
}

/// The `impl`s of a crate's traits, by where they start. The default methods that the trait gives
/// the type stand in another `impl` at the same place, which doesn't name the trait.
fn rust_impls(items: &[Stmt]) -> HashMap<usize, String> {
    let of = |item: &Stmt| match item {
        Stmt::Impl(i) => Some((i.span.start, type_last_name(i.trait_name.as_ref()?)?)),
        _ => None,
    };
    items.iter().filter_map(of).filter(|(_, tr)| tr.starts_with("Rust.")).collect()
}

fn trait_of(i: &ImplDef, of_rust: &HashMap<usize, String>) -> Option<String> {
    match &i.trait_name {
        Some(tr) => type_last_name(tr),
        None => of_rust.get(&i.span.start).cloned(),
    }
}

/// The methods whose name something has twice: a type, or a type parameter by its bounds.
fn same_names(items: &[Stmt], traits: &Traits, of_rust: &HashMap<usize, String>) -> HashSet<String> {
    let mut supers: HashMap<&str, &[String]> = HashMap::default();
    // What gives a type its methods: a trait, or nothing for its own ones.
    let mut of_types: HashMap<String, Vec<(Option<String>, Vec<&str>)>> = HashMap::default();
    let mut bounds: Vec<Vec<String>> = Vec::new();

    for item in items {
        match item {
            Stmt::Trait(t) => {
                supers.insert(&t.name, &t.supers);
                bounds.push(vec![t.name.clone()]);
            }
            Stmt::Impl(i) => {
                let Some(ty) = type_last_name(&i.ty) else { continue };
                let of = trait_of(i, of_rust);
                let fns = i.items.iter().filter_map(|i| if let Stmt::Fns { fns, .. } = i { Some(fns) } else { None });
                let names = fns.flatten().map(|f| f.name.as_str()).collect();
                of_types.entry(ty).or_default().push((of, names));
                bounds.extend(i.bounds.iter().map(|b| b.traits.clone()));
                bounds.extend(i.items.iter().flat_map(bounds_of));
            }
            item => bounds.extend(bounds_of(item)),
        }
    }

    for (ty, all) in &mut of_types {
        all.push((None, methods_of_built_in(ty).collect()));
    }

    let mut shared = HashSet::default();
    let mut note = |given: &[(Option<&String>, &str)]| {
        for (i, (of, name)) in given.iter().enumerate() {
            let Some(of) = of.filter(|of| traits.contains_key(*of)) else { continue };
            let is_other =
                |(j, other): (usize, &(Option<&String>, &str))| i != j && other.1 == *name && other.0 != Some(of);

            if given.iter().enumerate().any(is_other) {
                shared.insert(format!("{name}#{of}"));
            }
        }
    };
    let vals = |of: &String| traits.get(of).into_iter().flatten().map(|v| v.name.as_str());

    for all in of_types.values() {
        let written = all.iter().flat_map(|(of, names)| names.iter().map(move |n| (of.as_ref(), *n)));
        let left_out = all.iter().filter_map(|(of, _)| of.as_ref()).flat_map(|of| vals(of).map(move |n| (Some(of), n)));
        note(&written.chain(left_out).collect::<Vec<_>>());
    }

    for mut all in bounds {
        let mut i = 0;

        while let Some(of) = all.get(i) {
            let more = supers.get(of.as_str()).into_iter().copied().flatten().filter(|s| !all.contains(s));
            let more: Vec<String> = more.cloned().collect();
            all.extend(more);
            i += 1;
        }

        note(&all.iter().flat_map(|of| vals(of).map(move |n| (Some(of), n))).collect::<Vec<_>>());
    }

    shared
}

fn bounds_of(item: &Stmt) -> Vec<Vec<String>> {
    let bounds: Vec<&Bound> = match item {
        Stmt::Fns { fns, .. } => fns.iter().flat_map(|f| &f.bounds).collect(),
        Stmt::Val(v) => v.bounds.iter().collect(),
        _ => Vec::new(),
    };
    bounds.into_iter().map(|b| b.traits.clone()).collect()
}

impl Method {
    fn of(v: &ValDef) -> Method {
        // `&self -> () -> u32` has none either.
        let is_unit = |p: &&ValParam| matches!(&p.ty, Type::Tuple(parts) if parts.is_empty());
        let count = v.params.iter().filter(|p| !is_unit(p)).count();
        Method { name: v.name.clone(), receiver: v.receiver, count }
    }
}

/// The methods that types have from the traits of crates.
fn add_crates(items: &[Stmt], of_crates: &HashMap<String, TraitMethod>, traits: &mut Traits) {
    let mut add = |full: &str, name: &str, receiver, count| {
        let Some(tr) = of_crates.get(full) else { return };
        let known = traits.entry(tr.name.clone()).or_default();

        if !known.iter().any(|m| m.name == name) {
            known.push(Method { name: name.into(), receiver, count });
        }
    };

    for item in items {
        match item {
            Stmt::Impl(i) => {
                let Some(ty) = type_last_name(&i.ty).filter(|ty| ty.starts_with("Rust.")) else { continue };

                for item in &i.items {
                    let Stmt::Fns { fns, .. } = item else { continue };

                    for f in fns {
                        let name = f.name.split('#').next().unwrap_or_default();
                        add(&format!("{ty}.{}", f.name), name, f.receiver, f.params.len());
                    }
                }
            }
            // `Rust.(level).0` is for a type of the language, which is its first parameter.
            Stmt::Fns { fns, .. } => {
                for f in fns {
                    let Some(name) = crate::rust_crates::trait_method(&f.name) else { continue };
                    let Some(itself) = f.params.first() else { continue };

                    let receiver = match &itself.ty {
                        Some(Type::Ref { mutable: true, .. }) => Receiver::RefMut,
                        Some(Type::Ref { .. }) => Receiver::Ref,
                        _ => Receiver::Value,
                    };

                    add(&f.name, name, Some(receiver), f.params.len() - 1);
                }
            }
            _ => {}
        }
    }
}

/// The trait and the method of a `Heat.level`, if it has a `self`.
fn method_of_trait<'t>(e: &Expr, traits: &'t Traits) -> Option<(String, &'t Method)> {
    let ExprKind::Field(of, name) = &e.kind else { return None };
    let ExprKind::Name(of) = &of.kind else { return None };
    let val = traits.get(of)?.iter().find(|v| v.name == *name && v.receiver.is_some())?;
    Some((format!("{name}#{of}"), val))
}

/// `Heat.level kettle` as `kettle.level#Heat`.
fn as_method(e: &mut Expr, traits: &Traits, shared: &mut HashSet<String>, errors: &mut Vec<CheckError>) {
    let (f, args) = match &mut e.kind {
        ExprKind::Call(f, args) if args.first().is_some_and(|a| a.label.is_none()) => (f, std::mem::take(args)),
        ExprKind::Binary(BinOp::Pipe, x, f) if method_of_trait(f, traits).is_some() => {
            let nothing = Expr { kind: ExprKind::Unit, span: x.span.clone() };
            let value = std::mem::replace(&mut **x, nothing);
            (f, vec![Arg { label: None, value }])
        }
        _ => return,
    };
    let Some((own, val)) = method_of_trait(f, traits) else {
        if let ExprKind::Call(_, left) = &mut e.kind {
            *left = args;
        }

        return;
    };
    let mut rest = args.into_iter();
    let on = rest.next().expect("it has one").value;
    let start = on.span.start;

    let on = match (on.kind, val.receiver) {
        (ExprKind::Ref { mutable: false, expr }, Some(Receiver::Ref)) => *expr,
        (ExprKind::Ref { mutable: true, expr }, Some(Receiver::Ref | Receiver::RefMut)) => *expr,
        (kind, receiver) => {
            if receiver == Some(Receiver::RefMut) {
                let message = format!("`{}` changes this argument", without_traits(&own));
                let mut error = CheckError::new("missing-mut-borrow", &on.span, message);
                error.help = Some("say so at the call: write `&mut` before it".into());
                error.fix = Fix::insert(Applies::Machine, start, "&mut ");
                errors.push(error);
            }

            Expr { kind, span: on.span }
        }
    };

    let member = Expr { kind: ExprKind::Field(Box::new(on), own.clone()), span: e.span.clone() };
    let rest: Vec<Arg> = rest.collect();
    shared.insert(own);

    *e = match rest.is_empty() {
        true => member,
        false => Expr { span: e.span.clone(), kind: ExprKind::Call(Box::new(member), rest) },
    };
}

/// `kettles.map Heat.level` as `kettles.map fun x -> x.level#Heat`.
fn as_fun(e: &mut Expr, traits: &Traits, shared: &mut HashSet<String>, errors: &mut Vec<CheckError>) {
    let ExprKind::Field(of, name) = &e.kind else { return };
    let ExprKind::Name(of) = &of.kind else { return };
    let Some(vals) = traits.get(of) else { return };

    let Some((own, val)) = method_of_trait(e, traits) else {
        let shown = short_name(of);

        let (message, help) = if vals.iter().any(|v| v.name == *name) {
            let help = format!("call it on the type, as in `Type.{name}`");
            (format!("nothing says for which type this `{shown}.{name}` is"), help)
        } else {
            let names: Vec<String> = vals.iter().map(|v| format!("`{}`", v.name)).collect();
            (format!("the trait `{shown}` has no `{name}`"), format!("it has {}", names.join(", ")))
        };

        errors.push(CheckError { help: Some(help), ..CheckError::new("unknown-name", &e.span, message) });
        return;
    };

    // The parser makes names with a space up too, so the program has none of them.
    let names: Vec<String> = (0..=val.count).map(|i| format!(" given {i}")).collect();
    let expr = |kind| Expr { kind, span: e.span.clone() };
    let name = |n: &String| expr(ExprKind::Name(n.clone()));
    let member = expr(ExprKind::Field(Box::new(name(&names[0])), own.clone()));
    let args: Vec<Arg> = names[1..].iter().map(|n| Arg { label: None, value: name(n) }).collect();
    let body = if args.is_empty() { member } else { expr(ExprKind::Call(Box::new(member), args)) };
    let bind = |n: &String| Pat { kind: PatKind::Bind { name: n.clone(), mutable: false }, span: e.span.clone() };
    let kind = ExprKind::Closure {
        params: names.iter().map(bind).collect(),
        types: vec![None; names.len()],
        unit: false,
        body: Box::new(body),
    };
    shared.insert(own);
    e.kind = kind;
}
