//! `dyn Shape` as a type with methods. The linker gives each one an `impl` of
//! its trait and of those it builds on, with types and no bodies: what a
//! method does depends on the value.

use crate::ast::*;
use crate::check::CheckError;
use nozomi_syntax::table::HashMap;

const DYN: &str = "dyn ";

pub fn dyn_type(name: &str) -> String {
    format!("{DYN}{name}")
}
pub fn is_dyn(ty: &str) -> bool {
    ty.starts_with(DYN)
}

/// The `impl`s for the traits that the program has a `dyn` of.
pub fn impls(items: &[Stmt], used: &[(String, Span)]) -> Result<Vec<Stmt>, Vec<CheckError>> {
    let traits = items.iter().filter_map(|i| if let Stmt::Trait(t) = i { Some((t.name.as_str(), t)) } else { None });
    let traits: HashMap<&str, &TraitDef> = traits.collect();
    let (mut impls, mut errors) = (Vec::new(), Vec::new());

    for (name, span) in used {
        let mut all = vec![name.as_str()];
        let mut i = 0;

        while let Some(of) = all.get(i).copied() {
            i += 1;

            match methods(of, &traits) {
                Ok(vals) => impls.push(Stmt::Impl(ImplDef {
                    trait_name: Some(path(of)),
                    ty: path(&dyn_type(name)),
                    bounds: Vec::new(),
                    items: vals.iter().map(|v| Stmt::Fns { rec: false, fns: vec![stub(v)] }).collect(),
                    span: span.clone(),
                })),
                Err(why) => {
                    let mut e = CheckError::new("no-dyn", span, format!("there can't be a `dyn {name}`: {why}"));
                    e.help = Some(format!("write a function for every type instead: `<T: {name}>`"));
                    errors.push(e);
                    break;
                }
            }

            let supers = traits.get(of).map_or(&[][..], |t| &t.supers).iter().map(|s| s.as_str());
            supers.for_each(|s| all.extend((!all.contains(&s)).then_some(s)));
        }
    }

    if errors.is_empty() {
        Ok(impls)
    } else {
        Err(errors)
    }
}

/// The methods of a trait, or why a `dyn` can't have them.
fn methods(name: &str, traits: &HashMap<&str, &TraitDef>) -> Result<Vec<ValDef>, String> {
    let Some(def) = traits.get(name) else {
        return match name {
            "Debug" => Ok(vec![]),
            "Display" => Ok(vec![ValDef {
                is_unsafe: false,
                name: "fmt".into(),
                bounds: vec![],
                default: false,
                in_package: false,
                is_ignorable: false,
                receiver: Some(Receiver::Ref),
                listed_self: None,
                params: vec![],
                ret: path("String"),
                span: 0..0,
            }]),
            _ => Err(format!("`{name}` isn't a trait of the program")),
        };
    };
    let mut vals = Vec::new();

    for item in &def.items {
        match item {
            Stmt::Type(t) => return Err(format!("the type `{}` of `{name}` is different for every value", t.name)),
            Stmt::Val(v) => {
                let types = v.params.iter().map(|p| &p.ty).chain([&v.ret]);

                let why = match v.receiver {
                    None => "has no `self`",
                    Some(Receiver::Value) => "takes its `self` by value",
                    _ if !v.bounds.is_empty() => "has type parameters",
                    _ if v.ret.is_async() => "is `async`",
                    _ if types.into_iter().any(has_self) => "has another `Self` in its type",
                    _ => {
                        vals.push(v.clone());
                        continue;
                    }
                };

                return Err(format!("`{}` {why}", v.name));
            }
            _ => {}
        }
    }

    Ok(vals)
}

fn has_self(t: &Type) -> bool {
    match t {
        Type::Path { segments, args } => segments[0] == "Self" || args.iter().any(has_self),
        Type::Ref { inner, .. } | Type::Ptr { inner, .. } | Type::Slice(inner) | Type::Option(inner) => has_self(inner),
        Type::Array { elem, .. } => has_self(elem),
        Type::Tuple(ts) => ts.iter().any(has_self),
        Type::Fn { params, ret } => params.iter().any(has_self) || has_self(ret),
        Type::Dyn(_) | Type::Infer => false,
    }
}

fn path(name: &str) -> Type {
    Type::Path { segments: vec![name.to_string()], args: vec![] }
}

/// The function of a `val` line, without a body.
pub(crate) fn stub(v: &ValDef) -> FnDef {
    let is_unit = matches!(&v.params[..], [ValParam { label: None, ty: Type::Tuple(t), .. }] if t.is_empty());
    let params = v.params.iter().filter(|_| !is_unit).enumerate().map(|(i, p)| Param {
        pat: Pat { kind: PatKind::Bind { name: format!("p{i}"), mutable: false }, span: v.span.clone() },
        label: p.label.clone(),
        default: p.default.clone(),
        ty: Some(p.ty.clone()),
    });
    FnDef {
        is_unsafe: v.is_unsafe,
        is_async: false,
        name: v.name.clone(),
        generics: vec![],
        receiver: v.receiver,
        unit_param: is_unit,
        params: params.collect(),
        ret: Some(v.ret.clone()),
        body: Expr { kind: ExprKind::Todo, span: v.span.clone() },
        span: v.span.clone(),
        bounds: vec![],
        listed_self: None,
        is_ignorable: false,
        walks: vec![],
        docs: vec![],
        is_c: false,
        is_const: false,
    }
}
