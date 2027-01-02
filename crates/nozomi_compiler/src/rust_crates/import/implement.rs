//! `impl Rust.my_engine.System for Physics`: a trait of a crate as one of Nozomi, so the
//! checker treats such an `impl` like any other.

use super::*;

/// An `impl` of a Rust trait in the program.
pub struct Implemented {
    /// `Rust.my_engine.System`
    pub tr: String,
    /// The type it is for, by its full name.
    pub of: String,
    pub is_generic: bool,
    /// Does it say what is in the brackets of the trait?
    pub has_args: bool,
    /// The methods it has.
    pub given: Vec<String>,
    pub span: Span,
}

struct TraitMethod {
    val: ValDef,
    f: RustFn,
    /// See `RustTrait::errors`.
    error: Option<[String; 2]>,
    /// The first line of an `impl` of it.
    line: String,
}

/// Traits of Rust's library that Nozomi has too, with their names here.
const OWN_TRAITS: [(&str, &str); 11] = [
    ("Clone", "Clone"),
    ("Copy", "Copy"),
    ("Debug", "Debug"),
    ("Default", "Default"),
    ("Display", "Display"),
    ("Drop", "Drop"),
    ("Hash", "Hash"),
    ("Iterator", "Iterator"),
    ("Ord", "Ord"),
    ("PartialEq", "Eq"),
    ("PartialOrd", "Ord"),
];

/// What one of those is called here.
fn own_trait(path: &str) -> Option<&'static str> {
    let short = path.strip_prefix("std::")?.rsplit("::").next()?;
    let short = if short == "Eq" { "PartialEq" } else { short };
    OWN_TRAITS.iter().find(|t| t.0 == short).map(|t| t.1)
}

/// The parameter for what an `impl` says about an associated type.
fn item(name: &str) -> String {
    format!("Self.{name}")
}

impl Importer {
    /// The trait of this `impl` is read later, when all of them are known.
    pub fn implement(&mut self, imp: Implemented) -> Result<(), Problem> {
        let Some((docs, id)) = self.trait_named(&imp.tr) else {
            return Err((format!("`{}` isn't a trait", imp.tr), None));
        };
        let path = self.trait_path(&docs, id).unwrap_or_default();

        if let Some(own) = own_trait(&path) {
            let help = match own {
                "Copy" | "Debug" | "Hash" => format!("a type gets it with `deriving {own}`"),
                _ => format!("write `impl {own} for …`, and Rust can use it too"),
            };
            return Err((format!("`{}` is `{own}` in Nozomi", imp.tr), Some(help)));
        }

        if imp.has_args {
            let message = "the types in the brackets of a Rust trait can't be written here yet";
            return Err((message.into(), Some("a trait works if Rust has a usual type for each of them".into())));
        }

        self.implemented.push(imp);
        Ok(())
    }

    /// The type behind the `&` of a `&dyn Rust.engine.Named` that the program writes.
    pub fn dyn_named(&mut self, full: &str, is_boxed: bool) -> Result<String, Problem> {
        let short = crate::link::short_name(full);
        let refused = |why: &str| (format!("a `dyn {short}` can't be written here yet: {why}"), None);
        let (docs, id) = self.trait_named(full).ok_or_else(|| (format!("`{full}` isn't a trait"), None))?;
        let public = self.trait_path(&docs, id).ok_or_else(|| refused("a program can't name the trait"))?;
        let about = docs.item(id).map(|i| inner(i).1).ok_or_else(|| refused("rustdoc doesn't describe the trait"))?;

        if about.get("is_dyn_compatible").is_some_and(|b| !b.is_true()) {
            return Err((format!("`{short}` can't be used as a `dyn` in Rust"), None));
        }

        let items = ids(about.get("items")).into_iter().filter_map(|id| docs.item(id));

        if !type_params(about).is_empty() || items.into_iter().any(|i| inner(i).0 == "assoc_type") {
            return Err(refused("the trait has types in its brackets"));
        }

        let held = if is_boxed { Held::Boxed { lent: false } } else { Held::Behind };
        self.object_of(&public, (docs, id), vec![], vec![], &[], held).map_err(|why| refused(&why))
    }

    pub fn has_trait(&self, full: &str) -> bool {
        self.trait_named(full).is_some()
    }

    fn trait_named(&self, full: &str) -> Option<(Rc<Docs>, Id)> {
        let name = full.strip_prefix("Rust.")?.replace('.', "::");
        self.traits.iter().find(|t| t.name == name).map(|t| (t.docs.clone(), t.id))
    }

    /// The declarations of the traits that the program implements.
    pub(super) fn implemented_traits(&mut self, members: &HashSet<String>, own: &Own) {
        let mut done = HashSet::new();

        for imp in std::mem::take(&mut self.implemented) {
            let Some((docs, id)) = self.trait_named(&imp.tr) else { continue };
            self.span = imp.span.clone();

            if done.insert(imp.tr.clone()) {
                if let Err(why) = self.define_trait(&docs, id, &imp.tr, false) {
                    let short = crate::link::short_name(&imp.tr);
                    self.problems.push((imp.span, (format!("`{short}` can't be implemented yet: {why}"), None)));
                    continue;
                }
            }

            let Some(tr) = self.crates.traits.get_mut(&imp.tr) else { continue };
            tr.of.insert(imp.of.clone(), imp.span.clone());

            // One that Rust gives a body, but that can't be written here.
            if let Some(name) = imp.given.iter().find(|n| tr.shown.contains_key(*n) && !tr.fns.contains_key(*n)) {
                let why = &self.refused[&format!("{}.{name}", imp.tr)];
                let message = format!("the method `{name}` can't be written here yet: {why}");
                self.problems.push((imp.span.clone(), (message, Some("leave it out: Rust has a body for it".into()))));
            }

            self.now_has(&docs, id, &imp);
            self.default_methods(&docs, id, &imp, members, own);
        }

        // A function can call those methods of its `T: Count` that have a type here.
        for full in std::mem::take(&mut self.bound_traits) {
            let Some((docs, id)) = self.trait_named(&full).filter(|_| done.insert(full.clone())) else { continue };

            if let Err(why) = self.define_trait(&docs, id, &full, true) {
                self.refused.insert(full, why);
            }
        }
    }

    /// A function that asks for the trait takes this type from now on.
    fn now_has(&mut self, docs: &Rc<Docs>, id: Id, imp: &Implemented) {
        let Some(name) = self.trait_path(docs, id).map(|path| asked_name(&path)) else { return };

        if !self.asked.contains_key(&name) && !name.starts_with(&format!("{ASKED}Rust.std.")) {
            self.asked.insert(name.clone(), vec![]);
            let all = self.impls_of(docs, id);
            self.asked.insert(name.clone(), all);
        }

        if let Some(all) = self.asked.get_mut(&name) {
            all.push(Having::Type(imp.of.clone(), vec![]));
        }
    }

    /// `Rust.my_engine.System` as a `trait`, with a `val` line for each method. Only an `impl` needs
    /// all of them.
    fn define_trait(&mut self, docs: &Rc<Docs>, id: Id, full: &str, is_bound: bool) -> Result<(), Refused> {
        let about = docs.item(id).map(|i| inner(i).1).ok_or("rustdoc doesn't describe it")?;
        let path = self.trait_path(docs, id).ok_or("a program can't name it")?;

        if about.get("is_unsafe").is_some_and(Json::is_true) {
            return Err("it is an `unsafe trait`".into());
        }

        if lifetimes(about) > 0 {
            return Err("it has a lifetime in its brackets".into());
        }

        let itself = RustTy::Param("Self".into());
        let known = self.with_defaults(docs, about, vec![], Some(itself));
        // `ApplicationHandler<T = ()>` is one for `()`.
        let (_, mut scope) = known.map_err(|_| "it has types in its brackets")?;

        let (supers, on_threads, is_static) = self.supers(docs, about, is_bound)?;
        let all: Vec<&Json> = ids(about.get("items")).into_iter().filter_map(|id| docs.item(id)).collect();
        let mut tr = RustTrait {
            path: rust_path(&path),
            family: docs.declared(id).map(|d| format!("Rust.<{}>", d.path.join("."))).unwrap_or_default(),
            types: vec![],
            needs: HashMap::from_iter([("Self".to_string(), supers.clone())]),
            fns: HashMap::new(),
            errors: HashMap::new(),
            shown: HashMap::new(),
            on_threads,
            is_static,
            of: HashMap::new(),
        };
        let mut items = Vec::new();

        for i in &all {
            let n = name(i).to_string();

            match inner(i) {
                ("assoc_type", about) => {
                    if !type_params(about).is_empty() || lifetimes(about) > 0 {
                        return Err(format!("its type `{n}` has parameters"));
                    }

                    let bounds = about.get("bounds").map(|b| b.items()).unwrap_or_default();
                    let bounds = bounds.iter().filter_map(bound);
                    let bounds = bounds.filter_map(|b| own_trait(&self.trait_path(docs, b.id?)?)).map(String::from);
                    let bounds: Vec<String> = bounds.collect();
                    tr.needs.insert(n.clone(), bounds.clone());
                    items.push(Stmt::Type(TypeItem {
                        name: n.clone(),
                        generics: vec![],
                        bounds,
                        is_distinct: false,
                        ty: None,
                        span: self.span.clone(),
                    }));
                    scope.associated.insert(n.clone(), RustTy::Param(item(&n)));
                    tr.types.push(n);
                }
                ("assoc_const", about) if about.has("value").is_none() && about.has("default").is_none() => {
                    return Err(format!("it needs the constant `{n}`"));
                }
                _ => {}
            }
        }

        for i in all {
            let ("function", about) = inner(i) else { continue };
            let n = name(i).to_string();
            let has_body = about.get("has_body").is_some_and(Json::is_true);
            let mut shown = [signature_text(i), String::new()];

            match self.method_of_trait(i, &path, &scope) {
                Ok(TraitMethod { val, f, error, line }) => {
                    shown[1] = line;
                    items.push(Stmt::Val(ValDef { default: has_body, ..val }));
                    tr.errors.extend(error.map(|e| (n.clone(), e)));
                    tr.fns.insert(n, f);
                }
                Err(why) if has_body || is_bound => drop(self.refused.insert(format!("{full}.{n}"), why)),
                Err(why) => return Err(format!("its method `{n}` has no Nozomi type: {why}")),
            }

            tr.shown.insert(name(i).into(), shown);
        }

        let needed = needs_one_of(docs.item(id).ok_or("rustdoc doesn't describe it")?);

        if !is_bound && !needed.iter().any(|n| tr.fns.contains_key(n)) {
            let refused = |n: &String| Some((n.clone(), self.refused.get(&format!("{full}.{n}"))?.clone()));

            if let Some((n, why)) = needed.iter().find_map(refused) {
                return Err(format!("its method `{n}` has no Nozomi type: {why}"));
            }
        }

        self.items.push(Stmt::Trait(TraitDef { name: full.into(), supers, items, span: self.span.clone() }));
        self.crates.traits.insert(full.into(), tr);
        Ok(())
    }

    /// The traits that a type needs for this one, whether it has to be `Send` and `Sync`,
    /// and whether it can't hold a borrow.
    fn supers(
        &mut self,
        docs: &Rc<Docs>,
        about: &Json,
        is_bound: bool,
    ) -> Result<(Vec<String>, [bool; 2], bool), Refused> {
        let mut supers = Vec::new();
        let mut on_threads = [false; 2];
        let bounds = about.get("bounds").map(|b| b.items()).unwrap_or_default();
        let is_static = is_static(&bounds.iter().collect::<Vec<_>>());

        for b in bounds.iter().filter_map(bound) {
            match b.trait_.as_str() {
                "Send" => on_threads[0] = true,
                "Sync" => on_threads[1] = true,
                name if AUTO.contains(&name) || name == "Any" => {}
                name => {
                    let path = b.id.and_then(|id| self.trait_path(docs, id));

                    if is_bound && path.is_none() {
                        continue;
                    }

                    let path = path.ok_or_else(|| format!("it needs the trait `{name}`, which can't be named"))?;

                    supers.push(match own_trait(&path) {
                        Some(own) => own.to_string(),
                        None if path.starts_with("std::") => format!("Rust.{}", path.replace("::", ".")),
                        None => {
                            let asked = self.asked_trait(docs, "Self", &b, true);
                            asked.ok_or_else(|| format!("it needs `{name}` with types in its brackets"))?
                        }
                    });
                }
            }
        }

        supers.dedup();
        Ok((supers, on_threads, is_static))
    }

    fn method_of_trait(&mut self, about: &Json, path: &str, scope: &Scope) -> Result<TraitMethod, Refused> {
        let n = name(about);
        let itself = RustTy::Param("Self".into());
        let path = Path::Method(itself, Some((rust_path(path), vec![])), n.into());
        self.is_called_by_rust = true;
        let found = self.signature(about, n, path, scope);
        self.is_called_by_rust = false;
        let (def, f) = found?;

        if def.is_unsafe {
            return Err("it is `unsafe`".into());
        }

        if !def.generics.is_empty() {
            return Err("it works with any type that has some trait".into());
        }

        let given = &f.params[def.receiver.is_some() as usize..];

        if let Some(why) = given.iter().find_map(not_taken).or_else(|| not_given(&f.ret)) {
            return Err(why.into());
        }

        if f.lends.iter().any(|l| l.1) {
            return Err("its result borrows from what is behind a borrow".into());
        }

        let error = match &f.ret {
            RustTy::Result(_, e) if **e == RustTy::Error => {
                let to = inner(about).1.get("sig").and_then(|s| s.has("output"));
                let known = to.and_then(|to| self.error_of(to, &scope.docs));
                Some(known.ok_or("its error can't be made from a message")?)
            }
            _ => None,
        };

        let line = first_line(&def);
        let params = def.params.into_iter().map(|p| {
            let ty = p.ty.unwrap_or(Type::Infer);
            ValParam { label: None, ty, default: None }
        });
        let val = ValDef {
            is_unsafe: false,
            name: def.name,
            bounds: vec![],
            default: false,
            in_package: false,
            is_ignorable: false,
            receiver: def.receiver,
            listed_self: None,
            params: params.collect(),
            ret: def.ret.unwrap_or(Type::Infer),
            span: def.span,
        };
        Ok(TraitMethod { val, f, error, line })
    }

    /// The error of a `Result<T, Box<dyn Error>>` or an `io::Result<T>`, and what makes one.
    fn error_of(&mut self, to: &Json, docs: &Rc<Docs>) -> Option<[String; 2]> {
        let path = to.get("resolved_path")?;
        let declared = docs.declared(path.get("id").and_then(id)?)?.path.clone();
        let is =
            |t: &[&str]| declared.last().map(String::as_str) == t.last().copied() && declared.iter().any(|p| p == t[0]);

        if is(&["io", "Result"]) {
            return std_error("io");
        }

        if is(&["fmt", "Result"]) {
            return std_error("fmt");
        }

        if !is(&["result", "Result"]) {
            return None;
        }

        let args = path.has("args")?.get("angle_bracketed")?.get("args")?.items();
        let error = args.get(1)?.get("type")?.get("resolved_path")?;

        if let Some(object) = dyn_inside(error) {
            let traits = object.get("traits")?.items();
            let autos = traits.iter().filter_map(bound).filter(|b| AUTO.contains(&b.trait_.as_str()));
            let autos: String = autos.map(|b| format!(" + ::std::marker::{}", b.trait_)).collect();
            let ty = format!("Box<dyn ::std::error::Error{autos}>");
            let made = format!("{{ let e: {ty} = {{0}}; e }}");
            return Some([ty, made]);
        }

        let error = docs.declared(error.get("id").and_then(id)?)?;
        std_error(["io", "fmt"].into_iter().find(|m| error.path.iter().any(|p| p == m))?)
    }

    /// `physics.label`, where the `impl` leaves `label` to Rust.
    fn default_methods(&mut self, docs: &Rc<Docs>, id: Id, imp: &Implemented, members: &HashSet<String>, own: &Own) {
        let Some(about) = docs.item(id).map(|i| inner(i).1) else { return };
        let of = Ty::Named(imp.of.clone(), vec![]);
        let self_ty = if own.derives.contains_key(&imp.of) { RustTy::Twin(of) } else { RustTy::Core(of) };
        let path = self.crates.traits[&imp.tr].path.clone();
        let mut fns = Vec::new();

        for item in ids(about.get("items")).into_iter().filter_map(|id| docs.item(id)) {
            let n = name(item).to_string();
            let full = format!("{}.{n}", imp.of);
            let is_wanted = inner(item).0 == "function" && members.contains(&n) && !imp.given.contains(&n);

            if !is_wanted {
                continue;
            }

            let scope = Scope {
                docs: docs.clone(),
                self_ty: Some(self_ty.clone()),
                types: HashMap::new(),
                associated: HashMap::new(),
                is_result: false,
                lifetimes: vec![],
                asked: vec![],
            };
            let path = Path::Method(self_ty.clone(), Some((path.clone(), vec![])), n.clone());

            match self.signature(item, &n, path, &scope) {
                _ if imp.is_generic => {
                    let why = "Rust has its body, and the type has others in its brackets";
                    self.refused.insert(full, why.into());
                }
                Ok((def, f)) => {
                    // Its name if the type has another `loud`: see `shared_names`.
                    self.crates.fns.insert(format!("{full}#{}", imp.tr), vec![f.clone()]);
                    self.crates.fns.entry(full).or_insert(vec![f]);
                    fns.push(def);
                }
                Err(why) => drop(self.refused.insert(full, why)),
            }
        }

        if !fns.is_empty() {
            self.items.push(Stmt::Impl(ImplDef {
                trait_name: None,
                ty: written_type(&self_ty),
                bounds: vec![],
                items: vec![Stmt::Fns { rec: false, fns }],
                span: self.span.clone(),
            }));
        }
    }
}

/// The methods of which an `impl` has to have one, although Rust has a body for each: that of `read`
/// calls `read_buf`, and the other way round. `rustdoc` says it as
/// `#[attr = RustcMustImplementOneOf {fn_names: [read_buf#0, read#0]}]`.
fn needs_one_of(about: &Json) -> Vec<String> {
    let attributes = about.get("attrs").map(|a| a.items()).unwrap_or_default();
    let names = attributes.iter().filter_map(|a| a.get("other")?.str()?.split_once("MustImplementOneOf {fn_names: ["));
    let names = names.filter_map(|(_, names)| names.split(']').next());
    names.flat_map(|names| names.split(", ")).filter_map(|n| n.split('#').next()).map(String::from).collect()
}

/// Nozomi's own `Iterator`, which is Rust's too for the types that have it.
pub(super) fn iterator(of: &HashMap<String, Span>) -> RustTrait {
    let itself = RustTy::Param("Self".into());
    let next = RustFn {
        path: Path::Method(itself.clone(), None, "next".into()),
        params: vec![RustTy::Ref(true, itself.boxed())],
        ret: RustTy::Option(RustTy::Param(item("Item")).boxed()),
        generics: vec![],
        brackets: vec![],
        is_unsafe: false,
        is_async: false,
        is_value: false,
        is_constant: false,
        lends: vec![],
        keeps: vec![],
        to_threads: vec![],
        walks: vec![],
        boxed: vec![],
        lends_inside: vec![],
        lends_after_await: vec![],
        is_static: false,
        keeps_thread: false,
        asks: vec![],
        same: vec![],
        told: Default::default(),
    };
    let signatures = ["fn next(&mut self) -> Option<Self::Item>".into(), "let next &mut self = …".into()];
    RustTrait {
        path: "::std::iter::Iterator".into(),
        family: String::new(),
        needs: HashMap::new(),
        types: vec!["Item".into()],
        fns: HashMap::from_iter([("next".into(), next)]),
        errors: HashMap::new(),
        shown: HashMap::from_iter([("next".into(), signatures)]),
        on_threads: [false; 2],
        is_static: false,
        of: of.clone(),
    }
}

fn std_error(module: &str) -> Option<[String; 2]> {
    let ty = format!("::std::{module}::Error");
    let made = if module == "io" { "::std::io::Error::other({0})" } else { "{ _ = {0}; ::std::fmt::Error }" };
    Some([ty, made.into()])
}

/// Why a method can't get a value of this type from Rust.
fn not_taken(t: &RustTy) -> Option<&'static str> {
    match t {
        RustTy::Ref(true, t) if matches!(**t, RustTy::Slice(_) | RustTy::Array(..)) => {
            Some("it changes a part of a list")
        }
        RustTy::Ref(_, t) if t.is_unboxed() => None,
        RustTy::Ref(_, t) if t.holds_borrow() || matches!(**t, RustTy::Box(_)) => {
            Some("one of its parameters is a borrow of borrows")
        }
        RustTy::Ref(_, t) => not_taken(t),
        t if t.holds_borrow() && !t.is_same() => Some("one of its parameters has borrowed text or lists in it"),
        t => not_spelled(t),
    }
}

/// Why a method can't give Rust a value of this type.
fn not_given(t: &RustTy) -> Option<&'static str> {
    match t {
        t if t.any(&|t| matches!(t, RustTy::Prim(p) if p == "never")) => Some("it never gives a result"),
        RustTy::Result(t, e) if **e == RustTy::Error && !t.holds_borrow() => not_spelled(t),
        RustTy::Ref(_, t) if t.holds_borrow() => Some("it returns a borrow of borrows"),
        RustTy::Ref(true, t) if !t.is_same() && !matches!(**t, RustTy::Param(_)) => {
            Some("it returns text or a list that Rust can change")
        }
        RustTy::Ref(_, t) if t.is_unboxed() => None,
        RustTy::Ref(_, t) => not_spelled(t),
        RustTy::Option(t) if matches!(**t, RustTy::Ref(..)) => not_given(t),
        t if t.holds_borrow() => Some("its result has borrows in it"),
        t => not_spelled(t),
    }
}

fn not_spelled(t: &RustTy) -> Option<&'static str> {
    let find = |test: &dyn Fn(&RustTy) -> bool| t.any(&|t| test(t));

    if find(&|t| matches!(t, RustTy::Fn(..))) {
        Some("there is a function in its signature")
    } else if find(&|t| matches!(t, RustTy::Iter(_) | RustTy::Impl(_) | RustTy::AnyRange(_))) {
        Some("there is an `impl Trait` in its signature")
    } else if find(&|t| *t == RustTy::Error) {
        Some("there is an error in its signature that is only a message in Nozomi")
    } else if find(&|t| matches!(t, RustTy::Assoc(..))) {
        Some("there is a type of another trait in its signature")
    } else {
        None
    }
}

/// `let step &mut self (dt: f32) = …`
fn first_line(def: &FnDef) -> String {
    let mut line = format!("let {}", def.name);

    line += match def.receiver {
        Some(Receiver::Ref) => " &self",
        Some(Receiver::RefMut) => " &mut self",
        Some(Receiver::Value) => " self",
        None if def.params.is_empty() => " ()",
        None => "",
    };

    for p in &def.params {
        let ty = p.ty.as_ref().map(crate::print::ty).unwrap_or_default();
        line += &format!(" ({}: {ty})", crate::print::pat(&p.pat));
    }

    match &def.ret {
        Some(Type::Tuple(ts)) if ts.is_empty() => line + " = …",
        Some(ret) => format!("{line} : {} = …", crate::print::ty(ret)),
        None => line + " = …",
    }
}

/// `fn step(&mut self, dt: f32)`, as Rust has it.
fn signature_text(item: &Json) -> String {
    let sig = inner(item).1.get("sig");
    let inputs = sig.and_then(|s| s.get("inputs")).map(|i| i.items()).unwrap_or_default();
    let param = |p: &Json| {
        let [name, t] = p.items() else { return String::new() };
        let (name, t) = (name.str().unwrap_or("_"), type_text(t));

        match (name, t.as_str()) {
            ("self", "Self") => "self".into(),
            ("self", t) if t.starts_with('&') && t.ends_with("Self") => {
                format!("{}self", t.trim_end_matches("Self"))
            }
            _ => format!("{name}: {t}"),
        }
    };
    let params: Vec<String> = inputs.iter().map(param).collect();
    let ret = sig.and_then(|s| s.has("output")).map(|t| format!(" -> {}", type_text(t))).unwrap_or_default();
    let generics: Vec<String> = type_params(inner(item).1).into_iter().map(|p| p.0).collect();
    let generics = if generics.is_empty() { String::new() } else { format!("<{}>", generics.join(", ")) };
    format!("fn {}{generics}({}){ret}", name(item), params.join(", "))
}

fn type_text(t: &Json) -> String {
    let Some((kind, data)) = t.only() else { return "_".into() };
    let all = |ts: &[Json]| ts.iter().map(type_text).collect::<Vec<_>>().join(", ");
    let part = |key: &str| data.get(key).map(type_text).unwrap_or_default();
    let lifetime = |t: &Json| t.has("lifetime").and_then(Json::str).map(|l| format!("{l} ")).unwrap_or_default();

    match kind {
        "primitive" if data.str() == Some("never") => "!".into(),
        "primitive" | "generic" => data.str().unwrap_or("_").into(),
        "tuple" => format!("({})", all(data.items())),
        "slice" => format!("[{}]", type_text(data)),
        "array" => format!("[{}; {}]", part("type"), data.get("len").and_then(Json::str).unwrap_or("_")),
        "borrowed_ref" => {
            let how = if data.get("is_mutable").is_some_and(Json::is_true) { "mut " } else { "" };
            format!("&{}{how}{}", lifetime(data), part("type"))
        }
        "raw_pointer" => {
            let how = if data.get("is_mutable").is_some_and(Json::is_true) { "mut" } else { "const" };
            format!("*{how} {}", part("type"))
        }
        "resolved_path" => path_text(data),
        "qualified_path" => format!("{}::{}", part("self_type"), data.get("name").and_then(Json::str).unwrap_or("_")),
        "dyn_trait" => format!("dyn {}", bounds_text(data.get("traits").map(|t| t.items()).unwrap_or_default())),
        "impl_trait" => format!("impl {}", bounds_text(data.items())),
        "function_pointer" => {
            let sig = data.get("sig");
            let inputs = sig.and_then(|s| s.get("inputs")).map(|i| i.items()).unwrap_or_default();
            let inputs: Vec<String> = inputs.iter().filter_map(|p| p.items().get(1)).map(type_text).collect();
            let ret = sig.and_then(|s| s.has("output")).map(|t| format!(" -> {}", type_text(t)));
            format!("fn({}){}", inputs.join(", "), ret.unwrap_or_default())
        }
        _ => "_".into(),
    }
}

/// The traits of a `dyn` or an `impl`.
fn bounds_text(bounds: &[Json]) -> String {
    let one = |b: &Json| match b.get("outlives").and_then(Json::str) {
        Some(lifetime) => Some(lifetime.to_string()),
        None => b.get("trait_bound").unwrap_or(b).get("trait").map(path_text),
    };
    bounds.iter().filter_map(one).collect::<Vec<_>>().join(" + ")
}

/// `Result<(), Box<dyn Error>>`
fn path_text(path: &Json) -> String {
    let name = path.get("path").and_then(Json::str).unwrap_or("_");
    let short = name.rsplit("::").next().unwrap_or(name);
    let Some(args) = path.has("args") else { return short.into() };

    if let Some(shape) = args.get("parenthesized") {
        let inputs = shape.get("inputs").map(|i| i.items()).unwrap_or_default();
        let ret = shape.has("output").map(|t| format!(" -> {}", type_text(t))).unwrap_or_default();
        return format!("{short}({}){ret}", inputs.iter().map(type_text).collect::<Vec<_>>().join(", "));
    }

    let brackets = args.get("angle_bracketed");
    let list = |key: &str| brackets.and_then(|b| b.get(key)).map(|a| a.items()).unwrap_or_default();
    let given = list("args").iter().filter_map(|a| match a.only()? {
        ("type", t) => Some(type_text(t)),
        ("lifetime", l) => l.str().map(String::from),
        ("const", n) => n.get("expr").and_then(Json::str).map(String::from),
        _ => None,
    });
    let bindings = list("constraints").iter().filter_map(|c| {
        let is = c.get("binding")?.get("equality")?.get("type")?;
        Some(format!("{} = {}", name_of(c), type_text(is)))
    });
    let inside: Vec<String> = given.chain(bindings).collect();
    if inside.is_empty() {
        short.into()
    } else {
        format!("{short}<{}>", inside.join(", "))
    }
}
fn name_of(c: &Json) -> &str {
    c.get("name").and_then(Json::str).unwrap_or("_")
}
