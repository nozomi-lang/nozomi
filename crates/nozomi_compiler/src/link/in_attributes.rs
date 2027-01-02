//! `#[serde(default = "usual_port")]`: an attribute can name a function of the program.
//!
//! For each such name there is one more function, which has the types that Rust asks for and calls
//! the one of the program. So that is checked, counted as used and renamed as anywhere else:
//!
//! ```text
//! let _attribute_120 () : u16 = usual_port
//! ```

use super::*;
use crate::rust_crates::{Asks, AttributeFn};

/// How the name of each such function starts.
const START: &str = "_attribute_";

/// Is this one that only Rust calls?
pub(crate) fn is_for_rust(function: &str) -> bool {
    short_name(function).starts_with(START)
}

/// A type with a Rust derive.
pub(super) struct Derived<'t> {
    pub(super) name: &'t str,
    pub(super) generics: &'t [String],
    pub(super) deriving: &'t [String],
    pub(super) attributes: &'t [Attribute],
    /// The fields of a struct, and those with a name of each variant: `Circle.size`.
    pub(super) members: Vec<(String, &'t Type)>,
    pub(super) span: &'t Span,
}

/// What an attribute gives as `key = value`, and where the value is, without the `"` around it.
struct Given<'t> {
    key: &'t str,
    value: &'t str,
    at: usize,
}

impl Linker {
    /// The functions of the program that this attribute names, each with the one that Rust calls.
    pub(super) fn functions_in(&mut self, of: &Derived, a: &Attribute) -> Vec<(AttributeFn, FnDef)> {
        let text = self.sources.text(&a.span).trim_end().to_string();
        let mut found = Vec::new();

        for given in given_in(&text) {
            let Some((asks, looks_into)) = asked(&text, given.key) else { continue };
            let member = of.members.iter().find(|m| m.0 == a.member).map(|m| m.1.clone());
            let itself = || Type::Path {
                segments: vec![of.name.to_string()],
                args: of.generics.iter().map(|g| path_to(&[g])).collect(),
            };
            let Some(mut ty) = member.or_else(|| a.member.is_empty().then(itself)) else { continue };
            let Some(callee) = self.callee(&given) else { continue };
            let mut layers = 0;

            while let Some(inside) = inside(&ty, asks).filter(|_| layers < looks_into) {
                (ty, layers) = (inside, layers + 1);
            }

            let start = a.span.start + given.at;
            let span = start..start + given.value.len();
            let Some(def) = self.function_for(of, asks, ty, callee, span.clone()) else { continue };
            let name = def.name.clone();
            found.push((AttributeFn { member: a.member.clone(), asks, layers, span, name }, def));
        }

        found
    }

    /// The names of a function or constant of the program, unless the value is something of Rust.
    fn callee<'t>(&self, given: &Given<'t>) -> Option<Vec<&'t str>> {
        let is_value = given.key == "default_value_t";
        let path = given.value.strip_suffix("()").filter(|_| is_value).unwrap_or(given.value);
        let names: Vec<&str> = path.split("::").collect();

        let is_name = |name: &&str| {
            name.starts_with(|c: char| c.is_alphabetic() || c == '_') && name.chars().all(is_of_word) && *name != "Self"
        };

        if !names.iter().all(|name| is_name(name)) {
            return None;
        }

        let used = || match self.uses.get(names[0]) {
            Some(Target::Item(full, _)) => !full.starts_with("Rust."),
            Some(Target::Module(_)) => true,
            _ => false,
        };
        let is_own = self.modules[self.at].declared.contains_key(names[0]) || used();

        let is_ours = match names[..] {
            // Nothing else has a name without a path there.
            [name] if !is_value => !name.starts_with(char::is_uppercase) || is_own,
            [_] => is_own,
            // `Format::Text` is a variant, and each type of Rust can have a `default`.
            _ => is_own && !names.last()?.starts_with(char::is_uppercase) && names.last() != Some(&"default"),
        };
        is_ours.then_some(names)
    }

    fn function_for(&mut self, of: &Derived, asks: Asks, ty: Type, callee: Vec<&str>, span: Span) -> Option<FnDef> {
        let expr = |kind| Expr { kind, span: span.clone() };
        // No function here can have the same name as what it is given.
        let given = if callee[0] == "given" { "value" } else { "given" };
        let name = |name: &str| expr(ExprKind::Name(name.into()));
        let mut end = span.start + callee[0].len();
        let mut target = Expr { kind: ExprKind::Name(callee[0].into()), span: span.start..end };

        for name in &callee[1..] {
            end += "::".len() + name.len();
            target = Expr { kind: ExprKind::Field(Box::new(target), name.to_string()), span: span.start..end };
        }

        let arg = |value| vec![Arg { label: None, value }];
        let called = || expr(ExprKind::Call(Box::new(target.clone()), arg(name(given))));
        let result = |error| Type::Path { segments: vec!["Result".into()], args: vec![Type::Tuple(vec![]), error] };

        let (param, ret, mut body) = match asks {
            Asks::Value => (None, ty.clone(), target.clone()),
            Asks::Test => (Some(ty.clone()), path_to(&["bool"]), called()),
            Asks::Check => {
                let krate = of.deriving.iter().find_map(|d| d.strip_suffix(".Validate"))?;
                let mut error = Type::Path {
                    segments: krate.split('.').chain(["ValidationError"]).map(String::from).collect(),
                    args: vec![],
                };
                self.ty(&mut error, &[], &span);
                (Some(ty.clone()), result(error), called())
            }
            Asks::Parser => {
                let ret = Type::Path { segments: vec!["Result".into()], args: vec![ty.clone(), path_to(&["String"])] };
                (Some(path_to(&["String"])), ret, called())
            }
        };

        self.locals.push(HashSet::from_iter([given.to_string()]));
        self.expr(&mut body);
        self.locals.pop();

        if asks == Asks::Parser {
            let made = Type::Path { segments: vec!["Result".into()], args: vec![ty.clone(), Type::Infer] };
            body = with_text(body, made, &span);
        }

        let pat = Pat { kind: PatKind::Bind { name: given.into(), mutable: false }, span: span.clone() };
        let params = param.map(|t| Param {
            pat,
            label: None,
            default: None,
            ty: Some(Type::Ref { mutable: false, inner: Box::new(t) }),
        });
        let params: Vec<Param> = params.into_iter().collect();
        let full = self.modules[self.at].full(&format!("{START}{}", span.start));
        let wanted = wanted(asks, &ty);
        self.sources.in_attributes.push((span, wanted));
        Some(FnDef {
            generics: of.generics.to_vec(),
            unit_param: params.is_empty(),
            params,
            ret: Some(ret),
            ..super::function(&full, body)
        })
    }
}

fn path_to(names: &[impl ToString]) -> Type {
    Type::Path { segments: names.iter().map(|n| n.to_string()).collect(), args: vec![] }
}

fn is_of_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// What Rust asks of a function that this attribute has after `key`, and into how many Options and
/// lists it looks for the value.
fn asked(attribute: &str, key: &str) -> Option<(Asks, usize)> {
    let of = attribute.trim_start_matches("#[").split(|c| !is_of_word(c)).next()?;

    match (of, key) {
        ("serde" | "schemars", "default") => Some((Asks::Value, 0)),
        ("serde" | "schemars", "skip_serializing_if") => Some((Asks::Test, 0)),
        ("arg" | "clap", "value_parser") => Some((Asks::Parser, 2)),
        ("arg" | "clap", "default_value_t") => Some((Asks::Value, 2)),
        // With a context it has one more parameter.
        ("validate", "function") if !attribute.contains("use_context") => Some((Asks::Check, 2)),
        _ => None,
    }
}

/// What an Option is of, and a list for `clap`.
fn inside(t: &Type, asks: Asks) -> Option<Type> {
    match t {
        Type::Option(t) => Some((**t).clone()),
        Type::Path { segments, args } if *segments == ["Vector"] && asks != Asks::Check => args.first().cloned(),
        _ => None,
    }
}

/// Each `key = value` of an attribute, where the value is a path or a call, also in a text.
fn given_in(attribute: &str) -> Vec<Given<'_>> {
    let is_outside = |at: usize| attribute[..at].matches('"').count() % 2 == 0;
    let equals = attribute.match_indices('=').filter(|(at, _)| is_outside(*at));

    let given = equals.filter_map(|(at, _)| {
        let key = attribute[..at].trim_end().rsplit(|c| !is_of_word(c)).next()?;
        let after = attribute[at + 1..].trim_start();
        let (start, value) = match after.strip_prefix('"') {
            Some(text) => (text, text.split('"').next()?),
            None => {
                let end = after.find(|c: char| !is_of_word(c) && c != ':')?;
                let end = end + if after[end..].starts_with("()") { 2 } else { 0 };
                after[end..].trim_start().starts_with([',', ')']).then_some((after, &after[..end]))?
            }
        };
        Some(Given { key, value, at: attribute.len() - start.len() })
    });
    given.collect()
}

/// ```text
/// let result: Result<u16, _> = f given
/// match move result with | Ok made -> Ok made | Err error -> Err "#{error}"
/// ```
fn with_text(result: Expr, ty: Type, span: &Span) -> Expr {
    let expr = |kind| Expr { kind, span: span.clone() };
    let name = |name: &str| expr(ExprKind::Name(name.into()));
    let named = |name: &str| Pat { kind: PatKind::Bind { name: name.into(), mutable: false }, span: span.clone() };
    let text = expr(ExprKind::Str(vec![StrPart::Hole { expr: name("error"), spec: None }]));

    let arm = |variant: &str, part: &str, value: Expr| {
        let kind = PatKind::Variant { path: vec![], name: variant.into(), args: vec![named(part)], record: None };
        let body = expr(ExprKind::Call(Box::new(name(variant)), vec![Arg { label: None, value }]));
        Arm { pat: Pat { kind, span: span.clone() }, guard: None, body }
    };

    let arms = vec![arm("Ok", "made", name("made")), arm("Err", "error", text)];
    let start = Stmt::Let { pat: named("result"), ty: Some(ty), value: result, else_: None, span: span.clone() };
    let moved = expr(ExprKind::Move(Box::new(name("result"))));
    let end = Stmt::Expr(expr(ExprKind::Match { scrutinee: Box::new(moved), arms }));
    expr(ExprKind::Block(vec![start, end]))
}

/// What a function has to be for its place, as a help says it.
fn wanted(asks: Asks, ty: &Type) -> String {
    let ty = crate::print::ty(ty);

    match asks {
        Asks::Value => format!("Rust calls it here with nothing, for a value of the type `{ty}`"),
        Asks::Test => format!("Rust calls it here with a `&{ty}`, for a `bool`"),
        Asks::Parser => format!("Rust calls it here with a `&String`, for a `Result<{ty}, String>`"),
        Asks::Check => format!("Rust calls it here with a `&{ty}`, for a `Result<(), ValidationError>`"),
    }
}

/// An edit for an expression would write code of Nozomi into an attribute. What Rust asks for says
/// what to change.
pub fn explain(errors: &mut [CheckError], sources: &Sources) {
    for e in errors.iter_mut().filter(|_| !sources.in_attributes.is_empty()) {
        let is_there = |at: &Span| at.start <= e.span.start && e.span.end <= at.end;
        let Some((_, wanted)) = sources.in_attributes.iter().find(|(at, _)| is_there(at)) else { continue };
        let is_name = |f: &Fix| e.code == "unknown-name" && f.edits.iter().all(|e| !e.new.contains([' ', '.']));
        let fix = e.fix.take().filter(is_name);

        if fix.is_none() && e.code != "unknown-name" {
            e.help = Some(wanted.clone());
        }

        if e.code == "move-out-of-borrow" {
            e.message = format!("`{}` takes the value, and Rust only lends it", sources.text(&e.span));
            e.label = None;
        }

        e.fix = fix;
    }
}
