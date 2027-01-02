//! A program's definitions: types, traits, impls and functions, in an order
//! where each function's type is known before it is used.

use super::*;
use crate::fix::{Applies, Edit, Fix};
use crate::lanes;
use crate::link::short_name;
use crate::rust_crates::{is_number, text_name};

const FLOAT_ORDER: &str = "floats have no `Ord`, because of NaN: use the `_with` functions, \
     such as `xs.sort_with f64.total_cmp`, or `xs.sort_with fun a b -> a.price.total_cmp b.price` for a field";

impl<'a> Checker<'a> {
    pub(super) fn conv_type(&mut self, t: &Type, params: &HashMap<String, Ty>, span: &Span) -> Ty {
        match t {
            Type::Path { segments, args } => {
                let before = self.errors.len();
                let ty = self.conv_named(segments, args, params, span);

                for e in self.errors[before..].iter_mut().filter(|e| e.span == *span) {
                    e.of_type.get_or_insert_with(|| segments.join("."));
                }

                ty
            }
            Type::Ref { inner, .. } => match &**inner {
                Type::Dyn(name) => con(&dyn_type(name)),
                Type::Option(some) if matches!(**some, Type::Dyn(_)) => {
                    let Type::Dyn(name) = &**some else { unreachable!() };
                    Ty::Con("Option".into(), vec![con(&dyn_type(name))])
                }
                inner => self.conv_type(inner, params, span),
            },
            Type::Dyn(name) => {
                let message = format!("a `dyn {name}` is always borrowed");

                if !self.errors.iter().any(|e| e.message == message && e.span == *span) {
                    self.error("type-mismatch", span, message).help = Some(format!("write `&dyn {name}`"));
                }

                Ty::Error
            }
            Type::Ptr { mutable, inner } => {
                Ty::Con(if *mutable { "MutPtr" } else { "ConstPtr" }.into(), vec![self.conv_type(inner, params, span)])
            }
            Type::Tuple(items) => Ty::Tuple(items.iter().map(|a| self.conv_type(a, params, span)).collect()),
            Type::Array { elem, len } => {
                if let Some(len) = len {
                    self.writes_length = true;

                    if let ExprKind::Name(name) = &len.kind {
                        self.named_lengths.insert(name.clone());
                    }

                    self.check_length(len);
                }

                Ty::Con("Vector".into(), vec![self.conv_type(elem, params, span)])
            }
            Type::Slice(elem) => Ty::Con("Vector".into(), vec![self.conv_type(elem, params, span)]),
            Type::Option(inner) => Ty::Con("Option".into(), vec![self.conv_type(inner, params, span)]),
            Type::Fn { params: ps, ret } => {
                ps.iter().chain([&**ret]).for_each(|t| self.no_length_of_function(t));
                let ps: Vec<Ty> = ps.iter().map(|p| self.conv_type(p, params, span)).collect();
                let r = self.conv_type(ret, params, span);
                fn_ty(ps, r)
            }
            Type::Infer => self.fresh(Kind::Any, span),
        }
    }

    /// The type `Map<String, u32>`.
    fn conv_named(&mut self, segments: &[String], args: &[Type], params: &HashMap<String, Ty>, span: &Span) -> Ty {
        let name = segments.join(".");

        if let Some(p) = params.get(&name).or_else(|| self.generics.iter().rev().find_map(|g| g.get(&name))) {
            let p = p.clone();

            if !args.is_empty() {
                self.wrong_count(&name, args.len(), 0, span);
            }

            return p;
        }

        // `T.Item`
        if let [first, items @ ..] = &segments[..] {
            let param = params.get(first).or_else(|| self.generics.iter().rev().find_map(|g| g.get(first)));
            let of = if first == "Self" { self.self_ty.last() } else { param };

            if let (Some(of), false) = (of.cloned(), items.is_empty()) {
                return items.iter().fold(of, |t, name| self.item_of(&t, name, span));
            }
        }

        let mut args: Vec<Ty> = args.iter().map(|a| self.conv_arg(&name, a, params, span)).collect();
        args.truncate(self.most_types(&name, args.len(), span));
        self.check_held(&name, &args, span);

        match name.as_str() {
            "Self" => self.self_ty.last().cloned().unwrap_or(Ty::Error),
            "str" | "String" => con("String"),
            // Only the lowering tells it from a `String`.
            name if text_name(name).is_some() => con("String"),
            // A box is transparent to the checker: `.Add (.Num 1) …`.
            "Box" | "Rc" | "Arc" if args.len() == 1 => args[0].clone(),
            LAZY if !args.is_empty() => {
                self.no_chain_here(span);
                Ty::Error
            }
            _ => {
                let n = if let Some(params) = self.params_of(&name) {
                    params.len()
                } else {
                    if !self.known_type(&name, span) || !self.holds_enough(&name, args.len(), span) {
                        return Ty::Error;
                    }

                    args.len()
                };

                let mut args = args;

                while args.len() < n {
                    let open = self.fresh(Kind::Any, span);
                    args.push(self.default_of(&name, &args, span).unwrap_or(open));
                }

                let t = Ty::Con(name, args);

                if self.is_scheme {
                    return t;
                }

                self.with_families(t, span)
            }
        }
    }

    pub(super) fn params_of(&self, name: &str) -> Option<&Vec<String>> {
        let of_struct = || self.structs.get(name).map(|s| &s.params);
        self.enums.get(name).map(|e| &e.params).or_else(of_struct)
    }

    /// The next type in the brackets of Rust's `struct Metres<T = f32>`, if it isn't written.
    pub(super) fn default_of(&mut self, name: &str, before: &[Ty], span: &Span) -> Option<Ty> {
        let params = self.params_of(name).filter(|_| name.starts_with("Rust."))?;
        let known: HashMap<String, Ty> = params.iter().cloned().zip(before.iter().cloned()).collect();
        let default = self.shapes?.get(&format!("{name}.{}", params.get(before.len())?))?;
        Some(self.conv_type(default, &known, span))
    }

    /// An argument of the type `of`, which is a number in `Matrix<f64, 3>`.
    pub(super) fn conv_arg(&mut self, of: &str, arg: &Type, params: &HashMap<String, Ty>, span: &Span) -> Ty {
        match arg {
            Type::Path { segments, .. } if of.starts_with("Rust.") && is_number(&segments[0]) => con(&segments[0]),
            _ => self.conv_type(arg, params, span),
        }
    }

    /// Is there a type called this, that the program doesn't declare?
    pub(super) fn known_type(&mut self, name: &str, span: &Span) -> bool {
        // What is missing in a crate has been told where the crate was read.
        let known = is_of_language(name) || name.starts_with("Rust.") || is_dyn(name);
        let message = format!("there is no type `{name}`");

        if !known && !self.errors.iter().any(|e| e.message == message) {
            let own = elsewhere(name);
            let written = self.unknown_types.and_then(|types| types.get(name));
            let span = written.map_or(span, |w| &w.at);
            let near = written.and_then(|w| w.near.as_ref());
            let e = self.error("unknown-type", span, message);
            e.of_type = Some(name.to_string());

            if let Some(own) = own {
                e.help = Some(match name {
                    "number" => "write `f64`, or `i64` for whole numbers".into(),
                    _ => format!("here it is `{own}`"),
                });
                let applies = if has_one_meaning(name) { Applies::Machine } else { Applies::Maybe };
                e.fix = Fix::replace(applies, span.clone(), own);
            } else if let Some(near) = near {
                e.help = Some(format!("did you mean `{near}`?"));
                e.fix = Fix::replace(Applies::Maybe, span.clone(), near);
            }
        }

        known
    }

    /// Has a built-in type been told what it holds?
    fn holds_enough(&mut self, name: &str, given: usize, span: &Span) -> bool {
        let needed = builtin_arity(name);

        if given >= needed {
            return true;
        }

        let (what, example) = if needed == 1 { ("type", "T") } else { ("types", "K, V") };
        let message = format!("`{name}` needs the {what} of what it holds");

        if !self.errors.iter().any(|e| e.message == message) {
            self.error("type-mismatch", span, message).help = Some(format!("write `{name}<{example}>`"));
        }

        false
    }

    /// Do the types that structs and enums hold exist?
    fn check_fields(&mut self, items: &'a [Stmt]) {
        for item in items {
            // Each type, and the name of the field or variant that has it.
            let (name, deriving, generics, types, attributes, span) = match item {
                Stmt::Struct(s) => {
                    let types: Vec<_> = s.fields.iter().map(|(name, t)| (name.clone(), t)).collect();
                    (&s.name, &s.deriving, &s.generics, types, &s.attributes, &s.span)
                }
                Stmt::Enum(e) => {
                    let types = e.variants.iter().flat_map(|v| match &v.payload {
                        VariantPayload::None => vec![],
                        VariantPayload::Tuple(types) => types.iter().map(|t| (v.name.clone(), t)).collect(),
                        VariantPayload::Record(fields) => {
                            fields.iter().map(|(name, t)| (format!("{}.{name}", v.name), t)).collect()
                        }
                    });
                    (&e.name, &e.deriving, &e.generics, types.collect(), &e.attributes, &e.span)
                }
                _ => continue,
            };

            let (deriving, others): (Vec<&String>, Vec<_>) =
                deriving.iter().partition(|tr| DERIVABLE.contains(&tr.as_str()));
            let is_rust = name.starts_with("Rust.");
            let (from_rust, others): (Vec<&String>, Vec<_>) =
                others.into_iter().partition(|tr| tr.starts_with("Rust.") && tr.matches('.').count() > 1);
            let has_drop = self.has_destructor(name);

            if let Some(tr) = from_rust.first().filter(|_| has_drop) {
                let message = format!("`{name}` can't derive `{tr}`: it has a `drop`, and Rust would take it apart");
                self.error("unsupported", span, message);
            }

            for tr in deriving.iter().filter(|tr| has_drop && matches!(tr.as_str(), "Clone" | "Copy")) {
                let message =
                    format!("`{name}` can't derive `{tr}`: it has an `impl Drop`, which would run for each copy");
                let e = self.error("missing-impl", span, message);
                e.help = Some(match tr.as_str() {
                    "Copy" => "leave out the `Copy`, so that the value moves and ends only once".into(),
                    _ => format!("say how to copy it, with an `impl Clone for {name}`"),
                });
            }

            let uses_crates = self.uses_crates;
            let of_serde = |tr: &str| matches!(tr, "Serialize" | "Deserialize").then(|| format!("Rust.serde.{tr}"));

            for tr in others.into_iter().filter(|_| !is_rust) {
                let e = self.error("unsupported", span, format!("`{tr}` can't be derived"));
                let near = nearest(tr, DERIVABLE.into_iter());
                e.fix = near.and_then(|near| Fix::rename_first(span, tr, near));

                if let Some(path) = of_serde(tr) {
                    e.help = Some(format!(
                        "the crate `serde` has it: `nozomi add serde --features derive`, and then `deriving {path}`"
                    ));
                    e.fix = Fix::rename_first(span, tr, &path);
                    continue;
                }

                e.help = Some(match near {
                    Some(near) => format!("did you mean `{near}`?"),
                    None if uses_crates => format!(
                        "a type can derive {}. A derive of a Rust crate has its whole path, as `Rust.serde.Serialize`",
                        list(&DERIVABLE)
                    ),
                    None => format!("a type can derive {}", list(&DERIVABLE)),
                });
            }

            if matches!(item, Stmt::Enum(_)) && deriving.iter().any(|tr| *tr == "Default") {
                let e = self.error("unsupported", span, format!("the enum `{name}` can't derive `Default`"));
                e.help = Some(format!("say which variant it is: `impl Default for {name}` with `let default () = …`"));
            }

            let params = generics.iter().map(|g| (g.clone(), Ty::Error)).collect();

            for (member, t) in types {
                let ty = self.conv_type(t, &params, span);
                let has_attribute = attributes.iter().any(|a| !a.is_doc && a.member == member);

                if !is_rust {
                    self.check_given(t, &params, span);
                    self.check_part(name, &deriving, t, &ty, span);

                    for tr in &from_rust {
                        let is_serde = is_serde(tr);

                        if crate::lower::has_borrow(t) && !(is_serde && crate::lower::lends_text_only(t)) {
                            let message = format!("`{name}` can't derive `{tr}`: it holds a borrow");
                            let help = match is_serde {
                                true => "let it own what it holds: only `&String` and `&Vector<u8>` can be borrowed",
                                false => "let it own what it holds",
                            };
                            self.error("missing-impl", span, message).help = Some(help.into());
                        } else {
                            self.check_rust_part(name, tr, &ty, has_attribute, span);
                        }
                    }
                }
            }
        }
    }

    /// Rust can have its own String, Vector and Map, and the types that have the
    /// same derive. With an attribute, a field can need another derive, as
    /// `#[command(subcommand)]` does. Then `rustc` knows better.
    fn check_rust_part(&mut self, name: &str, tr: &str, ty: &Ty, has_attribute: bool, span: &Span) {
        let is_known = match self.resolve(ty) {
            Ty::Error | Ty::Param(_) => true,
            Ty::Tuple(ts) => return ts.iter().for_each(|t| self.check_rust_part(name, tr, t, has_attribute, span)),
            Ty::Con(n, args) => match n.as_str() {
                n if matches!(n, "Vector" | "Map" | "Option" | "Result")
                    || ([&self.set, &self.sorted_map].iter().any(|of| of.as_deref() == Some(n)) && is_serde(tr)) =>
                {
                    return args.iter().for_each(|t| self.check_rust_part(name, tr, t, has_attribute, span));
                }
                "String" | "bool" | "char" => true,
                // The runtime's Error already implements Rust's Display and Error.
                "Error" if tr == "Rust.thiserror.Error" => true,
                n if INTS.contains(&n) || FLOATS.contains(&n) => true,
                n if n.starts_with("Rust.") => has_attribute || !is_serde(tr) || self.may_have(ty, tr, &mut Vec::new()),
                n => {
                    let of_crate = |tr: &str| tr.starts_with("Rust.").then(|| tr.split('.').nth(1).map(String::from));
                    // `Args` needs another derive of `clap` for what is in it.
                    let is_of_same = |d: &str| !is_serde(tr) && of_crate(d) == of_crate(tr);
                    let all = self.impls.get(n);
                    let has = |tr: &str| all.is_some_and(|all| all.iter().any(|d| d == tr));
                    let is_enough = |d: &str| d == tr || is_of_same(d) || has_attribute && d.starts_with("Rust.");
                    let is_read = reads_text(tr) && has(FROM_STR) && has("Clone");
                    is_read || all.is_some_and(|all| all.iter().any(|d| d != FROM_STR && is_enough(d)))
                }
            },
            _ => false,
        };

        let of_type = match self.resolve(ty) {
            Ty::Con(n, _) => Some(n),
            _ => None,
        };
        let part = self.show(ty);

        if !is_known {
            let feature = self.feature_for_serde(ty);
            let e = self.error("missing-impl", span, format!("`{name}` can't derive `{tr}`, which `{part}` lacks"));
            e.help = feature.or_else(|| {
                Some(match reads_text(tr) {
                true => format!(
                    "it is read from a text: give `{part}` a `Clone` and an `impl {FROM_STR}`, or an enum the \
                     derive `Rust.clap.ValueEnum`"
                ),
                false => {
                    "Rust knows numbers, text, Vector, Map, SortedMap, Set and Option, and types with the same derive"
                        .into()
                }
            })
            });
            e.of_type = of_type;
        } else if let Some(wrong) = of_type.as_ref().filter(|_| reads_text(tr)).and_then(|n| self.error_not_for_rust(n))
        {
            let message = format!("`{name}` can't derive `{tr}`: `{wrong}`, the error of `{part}`, isn't one of Rust");
            let e = self.error("missing-impl", span, message);
            e.help = Some(format!("add `impl Rust.std.error.Error for {wrong}`, which needs a `Display`"));
            e.of_type = of_type;
        }
    }

    /// The type of what goes wrong in `impl FromStr`, if Rust can't show it.
    fn error_not_for_rust(&self, of: &str) -> Option<String> {
        let is_it = |(n, _, tr): &&(String, &FnDef, Option<String>)| n == of && tr.as_deref() == Some(FROM_STR);
        let (_, def, _) = self.method_defs.iter().find(is_it)?;
        let Some(Type::Path { args, .. }) = &def.ret else { return None };
        let Some(Type::Path { segments, .. }) = args.get(1) else { return None };
        let name = segments.join(".");
        let all = self.impls.get(&name)?;
        let is_error = |tr: &String| tr.starts_with("Rust.") && tr.ends_with(".Error");
        (!all.iter().any(is_error)).then(|| crate::link::short_name(&name).to_string())
    }

    /// A type can derive a trait only when each of its parts has it.
    fn check_part(&mut self, name: &str, deriving: &[&String], t: &Type, ty: &Ty, span: &Span) {
        match (t, ty) {
            // The default is `None`, whatever is in it.
            (Type::Option(t), Ty::Con(_, args)) => {
                let deriving: Vec<_> = deriving.iter().copied().filter(|tr| *tr != "Default").collect();
                return self.check_part(name, &deriving, t, &args[0], span);
            }
            (Type::Tuple(ts), Ty::Tuple(tys)) => {
                return ts.iter().zip(tys).for_each(|(t, ty)| self.check_part(name, deriving, t, ty, span));
            }
            _ => {}
        }

        let copied = as_copied(t, ty);
        let has = |tr: &str| match tr {
            "Copy" | "Clone" => self.implements(&copied, tr) != Some(false),
            "Default" if matches!(t, Type::Ref { .. } | Type::Ptr { .. }) => false,
            _ => self.implements(ty, tr) != Some(false),
        };
        let missing: Vec<String> = deriving.iter().filter(|tr| !has(tr)).map(|tr| format!("`{tr}`")).collect();

        if !missing.is_empty() {
            let part = if crate::lower::has_borrow(t) { crate::print::ty(t) } else { self.show(ty) };
            let first = deriving.iter().find(|tr| !has(tr)).map_or("", |tr| tr.as_str());
            let help = match self.has_float(ty) {
                true => self.by_hand(name, first),
                false => self.derive_inside(&Ty::Tuple(vec![ty.clone()]), first),
            };
            let missing = list(&missing);
            let message = format!("`{name}` can't derive {missing}, which `{part}` lacks");
            self.error("missing-impl", span, message).help = help;
        }
    }

    /// A built-in signature, with each single capital letter a fresh type
    /// variable: `Vector<T> -> (T -> U) -> Vector<U>`.
    pub(super) fn sig(&mut self, s: &str, span: &Span) -> Ty {
        let t = parse_type(s).unwrap_or_else(|e| panic!("bad built-in signature {s:?}: {e:?}"));
        let mut params = HashMap::new();
        collect_letters(&t, &mut |l| {
            params.entry(l.to_string()).or_insert(());
        });
        let mut map = HashMap::new();

        for l in params.keys() {
            let kind = if l == "N" { Kind::Num } else { Kind::Any };
            map.insert(l.clone(), self.fresh(kind, span));
        }

        self.conv_type(&t, &map, span)
    }

    /// The type of `within` in a program with Rust crates, which `Deferred::Within` settles.
    pub(super) fn within(&mut self, span: &Span) -> Ty {
        let t = self.sig("Time.Duration -> async A -> async B", span);
        let Ty::Fn(params, result) = &t else { unreachable!("a function") };
        let (Ty::Con(_, of), Ty::Con(_, result)) = (&params[1].ty, &**result) else { unreachable!("futures") };
        let (of, result) = (of[0].clone(), result[0].clone());
        self.deferred.push(Deferred::Within { of, result, is_of_crate: false, span: span.clone() });
        t
    }

    pub(super) fn check(&mut self, file: &'a File) {
        self.written = &file.items;
        self.interfaces = &file.interfaces;
        self.library = &file.library;
        self.other_packages = &file.other_packages;
        self.shared_names = Some(&file.shared_names).filter(|names| !names.is_empty());
        self.trait_files = Some(&file.trait_files);
        self.unknown_types = Some(&file.unknown_types);
        self.near_names = Some(&file.near_names);
        self.is_eval = file.is_eval;
        let library_type = |name: &str| {
            file.items.iter().find_map(|item| match item {
                Stmt::Struct(d) if crate::link::short_name(&d.name) == name => {
                    file.library.iter().any(|l| l.contains(&d.span.start)).then(|| d.name.clone())
                }
                _ => None,
            })
        };
        self.sorted_map = library_type("SortedMap");
        self.set = library_type("Set");
        let empty = ["Set", "SortedMap", "Deque", "Heap", "List", "Pool"];
        self.starts_empty = empty.into_iter().filter_map(library_type).collect();
        self.refused = Some(&file.refused);
        self.unnamed = Some(&file.unnamed);
        self.lengths = Some(&file.lengths);
        self.uses_crates = file.uses_crates;
        self.aliased = Some(&file.aliased);
        self.shapes = Some(&file.shapes);
        self.rust_traits = Some(&file.rust_traits);
        self.trait_uses = Some(&file.trait_methods);
        self.rust_signatures = Some(&file.rust_signatures);
        self.collect_language_traits();
        self.collect(&file.items);
        self.index_names();
        self.check_declared_once(&file.items);
        self.check_fields(&file.items);

        for (i, f) in self.free_fns.iter().enumerate() {
            if let Some(key) = operator_key(&f.name) {
                self.operators.entry(key).or_default().push(NodeId::Free(i));
            }

            if let Some(method) = trait_method(&f.name) {
                self.trait_methods.entry(method.into()).or_default().push(NodeId::Free(i));
            }
        }

        self.read_families(&file.families);
        // Function nodes: free functions and methods, callees first.
        let mut nodes: Vec<NodeId> = (0..self.free_fns.len()).map(NodeId::Free).collect();
        nodes.extend((0..self.method_defs.len()).map(NodeId::Method));
        nodes.extend((0..self.default_defs.len()).map(NodeId::Default));

        for &n in &nodes {
            let def = self.node_def(n);
            self.is_scheme = is_foreign(def);
            let st = self.node_self_ty(n, &def.span);
            self.self_ty.push(st.clone());
            let outer = if let NodeId::Method(i) = n { self.impl_params(i) } else { HashMap::new() };
            let t = self.def_mono_type(def, outer);

            if def.receiver.is_none() && !matches!(n, NodeId::Free(_)) {
                self.self_types.insert(def, st.clone());
            }

            // A `val` line fixes the type: a top-level one for a
            // function, the trait's for a method of a trait impl or a
            // default method.
            let val = match n {
                NodeId::Free(_) => self.vals.get(&def.name).copied(),
                NodeId::Method(i) => self.method_defs[i].2.as_ref().and_then(|tr| self.trait_val(tr, &def.name)),
                NodeId::Default(i) => self.trait_val(&self.default_defs[i].0.clone(), &def.name),
            };

            if let Some(v) = val {
                let vt = self.val_type(v, Some(st.clone()));

                match self.rust_signature(n) {
                    Some(signature) => self.agree_with_rust(&vt, &t, v, def, signature),
                    None => self.agree_with_val(&vt, &t, v, def),
                }
            } else if let NodeId::Method(i) = n {
                if let Some(tr) = self.method_defs[i].2.clone() {
                    self.agree_with_language(&tr, &t, &st, def);
                }
            }

            self.self_ty.pop();
            self.node_ty.insert(n, Scheme::mono(t));
        }

        self.is_scheme = false;
        for (i, (of, def, tr)) in self.method_defs.iter().enumerate() {
            if let Some(tr) = tr.as_ref().filter(|_| !self.is_library(&def.span)) {
                self.own_impls.push((of.clone(), tr.clone(), NodeId::Method(i)));
            }
        }

        // Constants before functions, which may read them. All they can call is the `from`
        // of a `distinct` type.
        for &n in &nodes {
            if self.only_wraps(n) {
                self.check_group(&[n]);
            }
        }

        for n in 0..self.free_fns.len() {
            if self.free_fns[n].is_const {
                self.name_free_fn(n);
            }
        }

        let mut written = Vec::new();

        for item in &file.items {
            if let Stmt::Const { name, ty, value, span } = item {
                self.in_constant = Some(constants::InConstant::global(name));
                let val = self.vals.get(name).copied();
                let listed = ty.as_ref().or(val.map(|v| &v.ret));
                let vt = self.constant(listed, value, span);
                written.extend(listed.map(|ty| (ty, value)));

                if let Some(v) = val.filter(|_| ty.is_some()) {
                    let listed = self.conv_type(&v.ret, &HashMap::new(), &v.span);
                    self.same_as_val(&listed, &vt, v, name, span);
                }

                self.note_written(name, value, false);
                let constant = self.note_constant(name, ty.as_ref(), value, span, false);
                let binding = Binding {
                    scheme: Scheme::mono(vt),
                    auto_call: false,
                    constant: Some(constant),
                    of_let: None,
                    number: 0,
                };
                self.scopes[0].insert(name.clone(), binding);
            }
        }

        written.into_iter().for_each(|(ty, value)| self.check_count(ty, value));
        self.in_constant = None;
        self.check_impls();
        self.check_field_names(&file.items);
        self.check_endless(&file.items);
        self.check_vals(&file.items);
        self.check_unused_types(&file.items);

        for n in 0..self.free_fns.len() {
            self.name_free_fn(n);
        }

        self.check_early_lengths();
        let nodes = self.without_waiting(nodes);
        self.check_all(nodes);

        // Top-level statements, in order.
        for item in &file.items {
            match item {
                Stmt::Fns { .. }
                | Stmt::Struct(_)
                | Stmt::Enum(_)
                | Stmt::Impl(_)
                | Stmt::Trait(_)
                | Stmt::Type(_)
                | Stmt::Extern(_)
                | Stmt::Decl { .. }
                | Stmt::Mod { .. }
                | Stmt::Use { .. }
                | Stmt::Val(_)
                | Stmt::Const { .. } => {}
                other => {
                    self.ret.push(RetCtx {
                        ret: Ty::Error,
                        is_written: false,
                        is_open_main: false,
                        is_main: false,
                        awaits: Awaits::Yes,
                    });
                    self.stmt(other);
                    self.ret.pop();
                }
            }
        }

        self.finish_all();
    }

    /// A `val` line gives its types to a function or constant of the same file.
    fn check_vals(&mut self, items: &[Stmt]) {
        let vals: Vec<_> = items.iter().filter_map(|i| if let Stmt::Val(v) = i { Some(v) } else { None }).collect();

        if vals.is_empty() {
            return;
        }

        let constants = items.iter().filter_map(|i| if let Stmt::Const { name, .. } = i { Some(name) } else { None });
        let names: Vec<&String> = self.free_fns.iter().map(|f| &f.name).chain(constants).collect();

        // `val LIMIT : u32` is about a constant, and `val twice : u32 -> u32` isn't.
        let is_there = |v: &ValDef| {
            self.free_by_name.contains_key(v.name.as_str()) || v.params.is_empty() && names.contains(&&v.name)
        };

        let lonely: Vec<_> = vals.iter().filter(|v| !is_there(v)).collect();
        self.once("in this file", vals.iter().map(|v| (&v.name, &v.span)));

        for v in &vals {
            if let Some(word) = ["ignorable", "package"].into_iter().zip([v.is_ignorable, v.in_package]).find(|w| w.1) {
                let message = format!("`{} val` stands only in an interface", word.0);
                self.error("syntax", &v.span, message).help = Some(format!("leave the `{}` out", word.0));
            }

            let def = self.free_by_name.get(v.name.as_str()).map(|i| self.free_fns[*i]);

            if let Some(def) = def.filter(|def| def.is_unsafe != v.is_unsafe) {
                let message = format!("`{}` doesn't match its `val` line", short_name(&v.name));
                let e = self.error("type-mismatch", &def.span, message);
                e.notes.push((v.span.clone(), "the `val` line".into()));
                e.help = Some("both are `unsafe`, or none of them is".into());
            }
        }

        for v in lonely {
            let name = short_name(&v.name);
            let module = v.name.strip_suffix(name).unwrap_or_default();
            let others = names.iter().filter(|n| !vals.iter().any(|v| v.name == ***n));
            let others = others.filter_map(|n| n.strip_prefix(module)).filter(|n| !n.contains('.'));

            let help = match nearest(name, others) {
                Some(near) => format!("there is `{near}`: both need the same name"),
                None => format!("write the function below it, `let {name} … = …`, or remove the line"),
            };
            let message = format!("there is no function `{name}` for this `val` line");
            self.error("unknown-name", &v.span, message).help = Some(help);
        }
    }

    /// What is left once each function is checked.
    pub(super) fn finish_all(&mut self) {
        self.solve(true);
        self.check_left_open();
        self.check_map_keys();
        self.finish();
    }

    pub(super) fn collect(&mut self, items: &'a [Stmt]) {
        for item in items {
            match item {
                Stmt::Struct(s) => {
                    let is_library = self.is_library(&s.span);
                    self.structs.insert(
                        s.name.clone(),
                        StructInfo {
                            at: s.span.start,
                            params: s.generics.clone(),
                            fields: s.fields.iter().map(|(n, t)| (n.clone(), t)).collect(),
                            is_distinct: s.is_distinct,
                            is_library,
                        },
                    );
                }
                Stmt::Enum(e) => {
                    let variants = e
                        .variants
                        .iter()
                        .map(|v| VariantSig {
                            name: v.name.clone(),
                            payload: match &v.payload {
                                VariantPayload::None => vec![],
                                VariantPayload::Tuple(t) => t.clone(),
                                VariantPayload::Record(r) => r.iter().map(|f| f.1.clone()).collect(),
                            },
                            record: match &v.payload {
                                VariantPayload::Record(r) => Some(r.iter().map(|f| f.0.clone()).collect()),
                                _ => None,
                            },
                            from: v.from,
                        })
                        .collect();
                    let info = EnumInfo { at: e.span.start, params: e.generics.clone(), variants };
                    self.enums.insert(e.name.clone(), info);
                    self.impls.entry(e.name.clone()).or_default().extend(derived(&e.deriving));
                }
                Stmt::Trait(t) => {
                    let mut info =
                        TraitInfo { supers: &t.supers, vals: Vec::new(), bodies: Vec::new(), types: Vec::new() };
                    for it in &t.items {
                        match it {
                            Stmt::Val(v) => info.vals.push(v),
                            Stmt::Fns { fns, .. } => info.bodies.extend(fns.iter()),
                            Stmt::Type(t) => info.types.push(t),
                            _ => {}
                        }
                    }

                    for f in &info.bodies {
                        self.default_defs.push((t.name.clone(), f));
                    }

                    self.traits.insert(t.name.clone(), info);
                    let st = self.new_param("Self", vec![t.name.clone()]);
                    self.trait_self.insert(t.name.clone(), st);
                }
                Stmt::Val(v) => {
                    self.vals.insert(v.name.clone(), v);
                }
                _ => {}
            }

            if let Stmt::Struct(s) = item {
                self.impls.entry(s.name.clone()).or_default().extend(derived(&s.deriving));
            }
        }

        for item in items {
            match item {
                Stmt::Fns { fns, .. } => self.free_fns.extend(fns.iter()),
                Stmt::Impl(imp) => {
                    let Some(tname) = crate::ast::type_last_name(&imp.ty) else {
                        self.impl_defs.push(imp);
                        continue;
                    };
                    let tr = imp.trait_name.as_ref().and_then(crate::ast::type_last_name);

                    if let Some(t) = &tr {
                        self.impls.entry(tname.clone()).or_default().push(t.clone());
                        let of = |arg: &String| imp.bounds.iter().find(|b| b.param == *arg);
                        let bounds = impl_args(imp).map(|a| of(&a).map_or(vec![], |b| b.traits.clone())).collect();
                        self.conditions.insert((tname.clone(), t.clone()), bounds);
                    }

                    self.impl_defs.push(imp);

                    for it in &imp.items {
                        if let Stmt::Type(TypeItem { name, ty: Some(ty), .. }) = it {
                            self.items.entry((tname.clone(), name.clone())).or_insert((imp, ty));
                        }

                        if let Stmt::Fns { fns, .. } = it {
                            for f in fns {
                                let id = NodeId::Method(self.method_defs.len());
                                self.method_defs.push((tname.clone(), f, tr.clone()));
                                self.method_impls.push(imp);

                                // Only the end of a value calls its destructor.
                                if tr.as_deref() != Some("Drop") {
                                    self.methods.entry(tname.clone()).or_default().push((f.name.clone(), id));

                                    if f.receiver == Some(Receiver::RefMut) {
                                        self.changing.insert(&f.name);
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// So that a name is found as fast in a big program as in a small one.
    fn index_names(&mut self) {
        for (i, f) in self.free_fns.iter().enumerate() {
            self.free_by_name.entry(&f.name).or_insert(i);
        }

        for (name, info) in &self.enums {
            for v in &info.variants {
                self.enums_with.entry(v.name.clone()).or_default().push(name.clone());
            }
        }
    }

    /// These traits, and every trait they build on.
    pub(super) fn with_supers(&self, traits: &[String]) -> Vec<String> {
        let mut all = traits.to_vec();
        let mut i = 0;

        while let Some(tr) = all.get(i) {
            let supers = self.traits.get(tr).map_or(&[][..], |t| t.supers);
            let mut new: Vec<String> = supers.iter().filter(|s| !all.contains(s)).cloned().collect();

            if tr == "Ord" && !all.iter().any(|t| t == "Eq") {
                new.push("Eq".into());
            }

            all.extend(new);
            i += 1;
        }

        all
    }

    pub(super) fn trait_val(&self, tr: &str, name: &str) -> Option<&'a ValDef> {
        self.traits.get(tr)?.vals.iter().find(|v| v.name == name).copied()
    }

    /// The type a `val` line gives, with `Self` as `self_ty`. Its own type
    /// parameters are rigid here; `val_member` instantiates them.
    pub(super) fn val_type(&mut self, v: &'a ValDef, self_ty: Option<Ty>) -> Ty {
        let mut map = HashMap::new();

        if let Some(st) = &self_ty {
            self.self_ty.push(st.clone());
        }

        self.new_params(&v.bounds, &mut map, &v.span);
        let mut params = Vec::new();

        if v.receiver.is_some() {
            params.push(FnParam { label: None, ty: self_ty.clone().unwrap_or(Ty::Error), optional: false });
        }

        for vp in &v.params {
            let ty = self.conv_type(&vp.ty, &map, &v.span);
            params.push(FnParam { label: vp.label.clone(), ty, optional: vp.default.is_some() });
        }

        // `val now : () -> Instant` takes `()`: no parameter.
        if params.len() == 1 && v.receiver.is_none() && matches!(params[0].ty, Ty::Tuple(ref t) if t.is_empty()) {
            params.clear();
        }

        let ret = self.conv_type(&v.ret, &map, &v.span);

        if self_ty.is_some() {
            self.self_ty.pop();
        }

        Ty::Fn(params, Box::new(ret))
    }

    pub(super) fn agree_with_val(&mut self, vt: &Ty, t: &Ty, v: &'a ValDef, def: &'a FnDef) {
        let (Ty::Fn(vp, _), Ty::Fn(dp, _)) = (vt, t) else { return };
        let by = if v.span == NOWHERE { "the trait" } else { "its `val` line" };
        let message = || format!("`{}` doesn't match {by}", def.name);

        if vp.len() != dp.len() {
            let e = self.error(
                "type-mismatch",
                &def.span,
                format!("`{}` takes {} parameter(s), but its `val` line lists {}", def.name, dp.len(), vp.len()),
            );
            e.notes.push((v.span.clone(), "the `val` line".into()));
            return;
        }

        self.same_as_val(vt, t, v, &def.name, &def.span);

        for (own, listed) in def.params.iter().zip(&v.params) {
            let Some(ty) = &own.ty else { continue };
            let lent = |t: &Type| if let Type::Ref { mutable, .. } = t { Some(*mutable) } else { None };

            if lent(ty) != lent(&listed.ty) {
                let e = self.error("type-mismatch", &def.span, message());
                e.notes.push((v.span.clone(), "the `val` line".into()));
                let (is, needed) = (crate::print::ty(ty), crate::print::ty(&listed.ty));
                e.help = Some(format!("it takes a `{is}` here, and {by} says `{needed}`"));
            }
        }
    }

    fn same_as_val(&mut self, listed: &Ty, own: &Ty, v: &ValDef, name: &str, at: &Span) {
        let Err((a, b)) = self.unify(listed, own, &v.span) else { return };
        let (listed, own) = (self.show(&a), self.show(&b));
        let by = if v.span == NOWHERE { "the trait" } else { "its `val` line" };
        let e = self.error("type-mismatch", at, format!("`{name}` doesn't match {by}"));
        e.label = Some(format!("this is `{own}`"));
        e.notes.push((v.span.clone(), format!("this says `{listed}`")));

        if v.span == NOWHERE {
            e.help = Some(format!("it should be `{listed}`"));
        }
    }

    /// A function without `self` that a trait's `val` line gives the type `of`.
    pub(super) fn val_function(&mut self, v: &'a ValDef, of: &Ty, span: &Span) -> Ty {
        let t = self.val_of(v, of, span);

        if matches!(&t, Ty::Fn(params, _) if params.is_empty()) {
            return self.call(&t, vec![], span);
        }

        t
    }

    /// How many types a type with this name holds.
    pub(super) fn arity(&self, name: &str) -> usize {
        let own = self.structs.get(name).map(|s| s.params.len());
        own.or_else(|| self.enums.get(name).map(|e| e.params.len())).unwrap_or_else(|| builtin_arity(name))
    }

    /// The type of a trait's `val` line for the type `of`.
    fn val_of(&mut self, v: &'a ValDef, of: &Ty, span: &Span) -> Ty {
        let before = self.params.len() as u32;
        let t = self.val_type(v, Some(of.clone()));
        // Not a `T.Item` of the receiver, which is what it is there.
        let is_own = |p: &u32| self.params[*p as usize].of.as_ref().is_none_or(|(of, _)| *of >= before);
        let own: Vec<u32> = (before..self.params.len() as u32).filter(is_own).collect();
        self.instantiate(&Scheme { vars: vec![], params: own, ..Scheme::mono(t) }, span)
    }

    /// A method found through a trait's `val` line, on a receiver of type
    /// `recv`.
    pub(super) fn val_member(&mut self, v: &'a ValDef, recv: &Ty, span: &Span) -> Ty {
        let Ty::Fn(params, ret) = self.val_of(v, recv, span) else { return Ty::Error };

        if v.receiver.is_none() {
            self.error("type-mismatch", span, format!("`{}` has no `self`: call it on the type", v.name));
            return Ty::Error;
        }

        let rest: Vec<FnParam> = params[1..].to_vec();

        if rest.is_empty() {
            return *ret;
        }

        Ty::Fn(rest, ret)
    }

    /// A trait that only an `impl` gives a type.
    fn is_own_trait(&self, tr: &str) -> bool {
        self.traits.contains_key(tr) && !matches!(tr, "Eq" | "Ord" | "Default")
    }

    /// Whether `ty` implements trait `tr`: None while the type is unknown.
    pub(super) fn implements(&self, ty: &Ty, tr: &str) -> Option<bool> {
        if tr == EQUALS {
            let is_float = match self.resolve(ty) {
                Ty::Con(n, _) => FLOATS.contains(&n.as_str()),
                Ty::Var(v) => self.vars[v as usize].kind == Kind::Float,
                _ => false,
            };
            return if is_float { Some(true) } else { self.implements(ty, "Eq") };
        }

        // `<` on its own: an order, maybe partial. Floats have one; `sort`
        // and `max` need `Ord`, which they don't.
        if tr == "Compare" {
            // `cup 1.5 < cup 2.5` is fine in Rust, and only `Ord` is missing.
            if self.is_rust(ty) && self.implements(ty, "Ord") == Some(false) {
                let Ty::Con(n, _) = self.resolve(ty) else { return Some(false) };
                let has_order = self.impls.get(&n).is_some_and(|all| all.iter().any(|t| t == "Ord"));
                return if has_order { self.rust_type_has(ty, tr) } else { Some(false) };
            }

            let is_float = matches!(self.resolve(ty), Ty::Con(ref n, _) if FLOATS.contains(&n.as_str()))
                || matches!(self.resolve(ty), Ty::Var(v) if matches!(self.vars[v as usize].kind, Kind::Float | Kind::Num | Kind::Parsed));
            return if is_float { Some(true) } else { self.implements(ty, "Ord") };
        }

        let every = |answers: &mut dyn Iterator<Item = Option<bool>>| {
            answers.fold(Some(true), |all, one| match (all, one) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (None, _) | (_, None) => None,
                _ => Some(true),
            })
        };
        let all = |c: &Self, args: &[Ty]| every(&mut args.iter().map(|a| c.implements(a, tr)));
        let int_traits = ["Eq", "Ord", "Hash", "Copy", "Clone", "Debug", "Display", "Default"];
        let float_traits = ["Copy", "Clone", "Debug", "Display", "Default"];

        if tr == ATOMIC {
            return match self.resolve(ty) {
                Ty::Error => Some(true),
                Ty::Var(v) => match self.vars[v as usize].kind {
                    Kind::Int => Some(true),
                    Kind::Float => Some(false),
                    _ => None,
                },
                Ty::Con(n, _) => Some(n == "bool" || INTS.contains(&n.as_str()) && !n.ends_with("128")),
                _ => Some(false),
            };
        }

        if let Ty::Con(n, _) = self.resolve(ty) {
            if let Some(fits) = lanes::fits(&n, tr) {
                return Some(fits);
            }

            if lanes(&n).is_some() {
                return Some(matches!(tr, "Copy" | "Clone" | "Debug"));
            }
        }

        match self.resolve(ty) {
            Ty::Error => Some(true),
            Ty::Var(_) if self.is_own_trait(tr) => None,
            Ty::Var(v) => match self.vars[v as usize].kind {
                Kind::Int => Some(int_traits.contains(&tr)),
                Kind::Float => Some(float_traits.contains(&tr)),
                Kind::Num | Kind::Parsed if float_traits.contains(&tr) => Some(true),
                _ => None,
            },
            Ty::Param(p) => {
                let bounds = self.with_supers(&self.params[p as usize].bounds);
                Some(tr == "Debug" || bounds.iter().any(|b| b == tr) || self.brings(&bounds, tr))
            }
            Ty::Fn(..) => Some(matches!(tr, "Debug" | "Clone" | "Copy")),
            Ty::Tuple(items) => {
                if tr == "Display" {
                    Some(items.is_empty())
                } else if self.is_rust_bound(tr) {
                    Some(self.may_have(ty, tr, &mut vec![]))
                } else {
                    all(self, &items)
                }
            }
            Ty::Con(n, args) => {
                let n = n.as_str();
                let has = |t: &str| self.impls.get(n).is_some_and(|v| v.iter().any(|x| x == t));

                if has(tr) {
                    if n.starts_with("Rust.") {
                        return self.rust_type_has(ty, tr);
                    }

                    let Some(bounds) = self.conditions.get(&(n.into(), tr.into())) else {
                        let marker = self
                            .structs
                            .get(n)
                            .is_some_and(|s| s.fields.iter().all(|(_, t)| !crate::lower::mentions(t, &s.params)));
                        return if marker { Some(true) } else { all(self, &args) };
                    };
                    let fits =
                        |(a, bounds): (_, &Vec<String>)| every(&mut bounds.iter().map(|tr| self.implements(a, tr)));
                    return every(&mut args.iter().zip(bounds).map(fits));
                }

                if n.starts_with("Rust.") {
                    if let Some(specs) = self.rust_traits.and_then(|t| t.get(&format!("{n}::{tr}"))) {
                        let mut any_maybe = false;
                        for spec in specs {
                            if let Having::Type(_, needs) = spec {
                                if needs.len() == args.len() {
                                    match every(&mut args.iter().zip(needs).map(|(a, h)| self.matches_having(a, h))) {
                                        Some(true) => return Some(true),
                                        None => any_maybe = true,
                                        Some(false) => {}
                                    }
                                }
                            }
                        }
                        if any_maybe {
                            return None;
                        }
                    }
                }

                if self.is_own_trait(tr) && !self.is_rust_bound(tr) {
                    return Some(false);
                }

                if self.is_rust_bound(tr) {
                    let derived = self.impls.get(n).filter(|_| self.has_rust_derive(n));
                    return Some(
                        derived.map_or_else(|| self.may_have(ty, tr, &mut vec![]), |had| self.brings(had, tr)),
                    );
                }

                if INTS.contains(&n) || n == "bool" || n == "char" {
                    Some(int_traits.contains(&tr))
                } else if FLOATS.contains(&n) {
                    Some(float_traits.contains(&tr))
                } else if n == "String" {
                    Some(tr != "Copy")
                } else if matches!(n, "Vector" | "Map" | "Option" | "Result" | "Range") {
                    match tr {
                        "Default" => Some(!matches!(n, "Result" | "Range")),
                        "Display" => Some(false),
                        "Copy" if matches!(n, "Vector" | "Map") => Some(false),
                        "Ord" | "Hash" if n == "Map" => Some(false),
                        "Ord" if n == "Range" => Some(false),
                        _ => all(self, &args),
                    }
                } else if is_dyn(n) {
                    Some(tr == "Debug")
                } else if matches!(n, "Atomic" | MUT_BORROW) {
                    Some(tr == "Debug")
                } else if self.structs.contains_key(n) || self.enums.contains_key(n) {
                    match tr {
                        "Debug" => Some(true),
                        "Clone" if has("Copy") => self.implements(ty, "Copy"),
                        _ => Some(false),
                    }
                } else if matches!(n, ASYNC | "Tasks") {
                    Some(tr == "Debug")
                } else if matches!(n, "Error" | "Io.Error") {
                    Some(!matches!(tr, "Copy" | "Default" | "Ord"))
                } else {
                    Some(tr != "Default")
                }
            }
        }
    }

    fn matches_having(&self, ty: &Ty, of: &Having) -> Option<bool> {
        let all_match = |xs: &[Ty], needs: &[Having]| -> Option<bool> {
            let mut maybe = false;
            for (a, h) in xs.iter().zip(needs) {
                match self.matches_having(a, h) {
                    Some(false) => return Some(false),
                    None => maybe = true,
                    Some(true) => {}
                }
            }
            if maybe {
                None
            } else {
                Some(true)
            }
        };
        let rt = self.resolve(ty);
        match (&rt, of) {
            (Ty::Var(_), _) => None,
            (Ty::Error, _) => Some(true),
            (_, Having::With(_)) => Some(true),
            (Ty::Con(n, args), Having::Type(name, needs)) => {
                if n != name || args.len() != needs.len() {
                    return Some(false);
                }
                all_match(args, needs)
            }
            (Ty::Tuple(items), Having::Type(name, needs)) => {
                if *name != format!("({})", items.len()) || items.len() != needs.len() {
                    return Some(false);
                }
                all_match(items, needs)
            }
            _ => Some(false),
        }
    }

    /// The type argument that keeps `ty` from having `tr`, and what it lacks.
    fn missing_in(&self, ty: &Ty, tr: &str) -> Option<(Ty, String)> {
        let Ty::Con(n, args) = ty else { return None };

        if !self.impls.get(n)?.iter().any(|t| t == tr) {
            return None;
        }

        let derived = vec![vec![tr.to_string()]; args.len()];
        let bounds = self.conditions.get(&(n.clone(), tr.to_string())).unwrap_or(&derived);
        let needs = args.iter().zip(bounds).flat_map(|(a, traits)| traits.iter().map(move |tr| (a, tr)));
        let (arg, tr) = needs.into_iter().find(|(a, tr)| self.implements(a, tr) == Some(false))?;
        let arg = self.resolve(arg);
        Some(self.missing_in(&arg, tr).unwrap_or((arg, tr.clone())))
    }

    pub(super) fn impl_error(&mut self, ty: &Ty, tr: &str, span: &Span, param: Option<u32>) {
        let t = self.show(ty);
        let tr = if tr == EQUALS { "Eq" } else { tr };

        if tr == ATOMIC {
            let message = format!("an `Atomic` can't hold a `{t}`");

            if self.errors.iter().any(|e| e.message == message) {
                return;
            }

            let e = self.error("atomic-type", span, message);
            e.help = Some("it holds an integer or a `bool`, which the processor can change in one step".into());
            return;
        }

        if lanes::fits("", tr).is_some() {
            let help = self.uncalled(ty);
            self.error("type-mismatch", span, format!("this needs lanes with {tr}, found `{t}`")).help = help;
            return;
        }

        let rt = self.resolve(ty);

        let user = match &rt {
            Ty::Con(n, _) if !n.starts_with("Rust.") && self.structs.contains_key(n) => Some(("struct", n.clone())),
            Ty::Con(n, _) if !n.starts_with("Rust.") && self.enums.contains_key(n) => Some(("enum", n.clone())),
            _ => None,
        };
        // Nobody can add something to a type of the library.
        let user = user.filter(|(_, n)| {
            let declared = self.structs.get(n).map(|s| s.at).or_else(|| self.enums.get(n).map(|e| e.at));
            !declared.is_some_and(|at| self.is_library(&(at..at)))
        });

        let is_float = matches!(&rt, Ty::Con(n, _) if FLOATS.contains(&n.as_str()))
            || matches!(&rt, Ty::Var(v) if self.vars[*v as usize].kind == Kind::Float);
        let is_param = matches!(rt, Ty::Param(_));
        let bounds = if let Ty::Param(p) = &rt { self.params[*p as usize].bounds.as_slice() } else { &[] };

        // A bound that is no trait has told so.
        if bounds.iter().map(String::as_str).chain([tr]).any(|b| self.errors.iter().any(|e| e.message == no_trait(b))) {
            return;
        }

        // `Held<Plain>` would have it if `Plain` had what the `impl` asks.
        if let Some((part, needed)) = self.missing_in(&rt, tr) {
            let (part, message) = (self.show(&part), format!("`{t}` doesn't implement `{tr}`"));
            let e = self.error("missing-impl", span, message);
            e.help = Some(format!("it would if `{part}` implemented `{needed}`"));
            return;
        }

        if let Some(p) = param {
            let pname = self.params[p as usize].name.clone();
            let from_rust = self.rust_derive_for(&rt, tr);
            let has_drop = user.as_ref().is_some_and(|(_, n)| self.has_destructor(n));
            let e = self.error(
                "missing-impl",
                span,
                format!("`{t}` doesn't implement `{tr}`, which this call needs (`{pname}: {tr}`)"),
            );
            e.help = match user {
                _ if from_rust.is_some() => from_rust,
                Some((kind, n)) if kind == "struct" && DERIVABLE.contains(&tr) && !(tr == "Clone" && has_drop) => {
                    Some(format!("derive it: `struct {n} deriving {tr}`"))
                }
                Some((_, n)) => Some(format!("add `impl {tr} for {n}`")),
                None if is_float && tr == "Ord" => Some(FLOAT_ORDER.into()),
                None => None,
            };
            return;
        }

        let (message, help) = match tr {
            "Eq" if is_float => {
                let help = "a NaN isn't equal to itself. `==` compares two floats, as in `xs.any (_ == x)`";
                ("floats have no `Eq`".to_string(), Some(help.to_string()))
            }
            "Eq" if self.has_float(&rt) => (
                format!("`{t}` has no `==`"),
                Some(
                    "a float in it can be a NaN, which isn't equal to itself: take the numbers out, and compare those"
                        .to_string(),
                ),
            ),
            "Eq" => (format!("`{t}` has no `==`"), None),
            "Compare" => (format!("`{t}` can't be compared with `<`"), None),
            "Ord" if is_float => (format!("`{t}` has no total order"), Some(FLOAT_ORDER.to_string())),
            "Ord" => (format!("`{t}` has no order"), None),
            "Display" => (
                format!("`{t}` has no `Display`, so `#{{…}}` can't show it"),
                Some(match &user {
                    Some((_, n)) if n != "Option" && n != "Result" => format!(
                        "implement it, `impl Display for {n}` with `let fmt &self = …`, or ask for debug output: `#{{…:?}}`"
                    ),
                    Some((_, n)) if n == "Option" => format!(
                        "it may be `None`: take the value out with `if let Some v = x then …` or `x.unwrap_or {}`, \
                         or ask for debug output: `#{{…:?}}`",
                        if t == "String?" { "\"\"" } else { "other" }
                    ),
                    Some((_, n)) if n == "Result" => match self.taken_out(&rt) {
                        Some((help, _)) => format!("{help}. Or ask for debug output: `#{{…:?}}`"),
                        None => "ask for debug output: `#{…:?}`".to_string(),
                    },
                    _ => "ask for debug output: `#{…:?}`".to_string(),
                }),
            ),
            _ => (format!("`{t}` doesn't implement `{tr}`"), None),
        };

        let tr = if tr == "Compare" { "Ord" } else { tr };
        let help = help.or_else(|| match (&user, is_param) {
            (Some((_, n)), _) if self.is_own_trait(tr) || tr == "Clone" && self.has_destructor(n) => {
                Some(format!("add `impl {tr} for {n}`"))
            }
            // These are the language's own.
            (Some((_, n)), _) if n == "Option" || n == "Result" => self.derive_inside(&rt, tr),
            (Some((kind, n)), _) => Some(self.derive_or_write(kind, n, tr)),
            (None, true) => Some(format!("add the bound to the type parameter: `<{t}: {tr}>`")),
            _ => self.derive_inside(&rt, tr),
        });
        let derives = help.as_ref().is_some_and(|help| help.starts_with("derive it: "));
        let help = self.uncalled(&rt).or(help);
        let declared = user.as_ref().filter(|_| derives).and_then(|(_, n)| {
            let at = self.structs.get(n).map(|s| s.at).or_else(|| self.enums.get(n).map(|e| e.at))?;
            (!self.is_declared_in(n, self.other_packages)).then_some(at)
        });
        let asks = self.asks_for_none(span).filter(|_| tr == "Eq");
        // `print xs` shows a list in most languages. An Option may have lost its `.unwrap`.
        let is_option = matches!(&rt, Ty::Con(n, _) if n == "Option");
        let is_result = matches!(&rt, Ty::Con(n, _) if n == "Result");
        let is_function = matches!(&rt, Ty::Fn(..));
        let is_plain = (user.is_none() || is_option) && !is_param && !is_result && !is_function;
        let printed = self.printed.get(&span.start).filter(|_| tr == "Display" && is_plain).cloned();
        let printed = printed.filter(|_| self.implements(&rt, "Debug") == Some(true));
        let e = self.error("missing-impl", span, message);
        e.help = if asks.is_some() { Some(super::null::IS_THERE.into()) } else { help };
        let derive = declared.and_then(|at| crate::fix::add_derive(tr, at));
        e.fix = asks.or_else(|| Fix::as_debug_text(&printed?, !is_option)).or(derive);
    }

    /// A `Result<Point, E>` has an `==` if the program gives its `Point` one.
    fn derive_inside(&self, t: &Ty, tr: &str) -> Option<String> {
        let (Ty::Con(_, parts) | Ty::Tuple(parts)) = self.resolve(t) else { return None };

        parts.iter().find_map(|part| {
            let Ty::Con(n, _) = self.resolve(part) else { return self.derive_inside(part, tr) };
            let kinds = [("struct", self.structs.get(&n).map(|s| s.at)), ("enum", self.enums.get(&n).map(|e| e.at))];
            let own = kinds.into_iter().find(|(_, at)| at.is_some_and(|at| !self.is_library(&(at..at))));
            let own = own.filter(|_| !n.starts_with("Rust.") && !matches!(n.as_str(), "Option" | "Result"));

            match own {
                Some((kind, _)) if DERIVABLE.contains(&tr) && self.implements(part, tr) == Some(false) => {
                    let short = crate::link::short_name(&n);
                    let of_float = self.holder_of_float(&n, tr, &mut Vec::new()).and_then(|of| self.by_hand(&of, tr));
                    Some(of_float.unwrap_or_else(|| {
                        format!("`{short}` lacks `{tr}`: derive it, `{kind} {short} deriving {tr}`")
                    }))
                }
                Some(_) => None,
                None => self.derive_inside(part, tr),
            }
        })
    }

    /// How a type of the program gets this trait.
    fn derive_or_write(&self, kind: &str, n: &str, tr: &str) -> String {
        let derived = format!("`{kind} {} deriving {tr}`", crate::link::short_name(n));

        match self.holder_of_float(n, tr, &mut Vec::new()) {
            Some(of) if of == n || tr == "Hash" => self.by_hand(&of, tr),
            Some(of) => self.by_hand(&of, tr).map(|help| format!("{help}. Then derive it: {derived}")),
            None => None,
        }
        .unwrap_or_else(|| format!("derive it: {derived}"))
    }

    /// What to do for a type with a float in it, which can't derive this.
    fn by_hand(&self, n: &str, tr: &str) -> Option<String> {
        let n = crate::link::short_name(n);
        let with = match tr {
            "Eq" => ".ieee_eq",
            "Ord" => ".total_cmp",
            "Hash" => {
                return Some(format!(
                    "`{n}` holds a float, which has no `Hash`. Its text can be a key, as in `\"#{{x}}\"`, or a \
                     SortedMap takes the value itself, with an `impl Ord for {n}`"
                ));
            }
            _ => return None,
        };
        Some(format!(
            "`{n}` holds a float, which has no `{tr}`: write `impl {tr} for {n}`, with `{with}` for the float"
        ))
    }

    /// The type in which the float is that keeps `of` from deriving this.
    fn holder_of_float(&self, of: &str, tr: &str, seen: &mut Vec<String>) -> Option<String> {
        let is_written = self.impls.get(of).is_some_and(|all| all.iter().any(|own| own == tr));

        if is_written || seen.iter().any(|known| known == of) {
            return None;
        }

        seen.push(of.to_string());
        let fields = self.structs.get(of).into_iter().flat_map(|s| s.fields.iter().map(|f| f.1));
        let variants = self.enums.get(of).into_iter().flat_map(|e| e.variants.iter().flat_map(|v| &v.payload));
        let mut names = Vec::new();
        fields.chain(variants).for_each(|t| crate::link::names_in_type(t, &mut names));

        match names.iter().any(|name| FLOATS.contains(&name.as_str())) {
            true => Some(of.to_string()),
            false => names.iter().find_map(|name| self.holder_of_float(name, tr, seen)),
        }
    }

    /// An `f64?`, a tuple with an `f32` or a list of them, but no type of the program.
    fn has_float(&self, t: &Ty) -> bool {
        match self.resolve(t) {
            Ty::Con(n, args) => {
                FLOATS.contains(&n.as_str())
                    || matches!(n.as_str(), "Option" | "Result" | "Vector" | "Map")
                        && args.iter().any(|t| self.has_float(t))
            }
            Ty::Tuple(all) => all.iter().any(|t| self.has_float(t)),
            Ty::Var(v) => self.vars[v as usize].kind == Kind::Float,
            _ => false,
        }
    }

    /// Not for a type parameter: only its calls say what it is.
    pub(super) fn check_map_keys(&mut self) {
        let mut told = HashSet::new();

        for (span, key, of_type) in std::mem::take(&mut self.map_keys) {
            let mut params = Vec::new();
            self.free_params(&key, &mut params);

            if !params.is_empty() || self.has_open(&key) {
                continue;
            }

            let lacking: Vec<&str> =
                ["Eq", "Hash"].into_iter().filter(|tr| self.implements(&key, tr) == Some(false)).collect();

            if lacking.is_empty() || !told.insert(self.show(&key)) {
                continue;
            }

            let shown = self.show(&key);

            let key = self.resolve(&key);
            let own = match &key {
                Ty::Con(n, _) if n.starts_with("Rust.") => None,
                Ty::Con(n, _) if self.structs.contains_key(n) => Some("struct"),
                Ty::Con(n, _) if self.enums.contains_key(n) => Some("enum"),
                _ => None,
            };
            let help = match (own, self.missing_in(&key, lacking[0])) {
                (_, Some((part, _))) => Some(format!("it could be one if `{}` had both", self.show(&part))),
                (Some(kind), None) => Some(match (&key, lacking.contains(&"Hash")) {
                    (Ty::Con(n, _), true) if self.holder_of_float(n, "Hash", &mut Vec::new()).is_some() => {
                        self.derive_or_write(kind, n, "Hash")
                    }
                    _ => format!(
                        "derive it: `{kind} {} deriving {}`",
                        crate::link::short_name(&shown),
                        lacking.join(", ")
                    ),
                }),
                (None, None) => None,
            };
            let message = format!("a `{shown}` can't be the key of a Map, which needs `Eq` and `Hash`");
            let e = self.error("missing-impl", &span, message);
            (e.help, e.of_type) = (help, of_type);
        }
    }

    pub(super) fn need(&mut self, ty: &Ty, tr: &str, span: &Span) {
        self.deferred.push(Deferred::Impl { ty: ty.clone(), tr: tr.to_string(), span: span.clone(), param: None });
    }

    fn name_free_fn(&mut self, n: usize) {
        let def = self.free_fns[n];
        let auto_call = def.unit_param && def.params.is_empty();
        let binding = Binding { scheme: Scheme::mono(Ty::Error), auto_call, constant: None, of_let: None, number: 0 };
        self.scopes[0].insert(def.name.clone(), binding);
    }

    pub(super) fn node_def(&self, n: NodeId) -> &'a FnDef {
        match n {
            NodeId::Free(i) => self.free_fns[i],
            NodeId::Method(i) => self.method_defs[i].1,
            NodeId::Default(i) => self.default_defs[i].1,
        }
    }

    pub(super) fn node_self_ty(&mut self, n: NodeId, span: &Span) -> Ty {
        match n {
            NodeId::Free(_) => Ty::Error,
            NodeId::Default(i) => self.trait_self[&self.default_defs[i].0].clone(),
            NodeId::Method(i) => {
                let tname = self.method_defs[i].0.clone();
                let nparams = self.arity(&tname);
                let names = self.impl_params(i);
                let imp = self.method_impls[i];
                let written: &[Type] = if let Type::Path { args, .. } = &imp.ty { args } else { &[] };
                let mut args: Vec<Ty> = written.iter().map(|t| self.conv_arg(&tname, t, &names, span)).collect();
                args.truncate(nparams);

                while args.len() < nparams {
                    args.push(self.fresh(Kind::Any, span));
                }

                Ty::Con(tname, args)
            }
        }
    }

    /// `impl<T: Eq> Set<T>`: the parameters are rigid in the methods, which
    /// know only what the bounds say.
    pub(super) fn impl_params(&mut self, method: usize) -> HashMap<String, Ty> {
        self.params_of_impl(self.method_impls[method])
    }

    pub(super) fn params_of_impl(&mut self, imp: &'a ImplDef) -> HashMap<String, Ty> {
        if let Some(m) = self.impl_params.get(&(imp as *const _)) {
            return m.clone();
        }

        let mut map = HashMap::new();
        self.new_params(&imp.bounds, &mut map, &imp.span);
        let mut letters = Vec::new();
        collect_letters(&imp.ty, &mut |l| letters.push(l.to_string()));

        for l in letters {
            if !map.contains_key(&l) {
                let t = self.new_param(&l, Vec::new());
                map.insert(l, t);
            }
        }

        self.impl_params.insert(imp, map.clone());
        map
    }

    /// A function's type before its body is read: annotations where they
    /// are written, fresh variables elsewhere. A receiver is the first
    /// parameter.
    pub(super) fn def_mono_type(&mut self, def: &'a FnDef, outer: HashMap<String, Ty>) -> Ty {
        let mut generics = outer;

        for g in def.generics.iter().filter(|g| !def.bounds.iter().any(|b| b.param == **g)) {
            let p = self.new_param(g, Vec::new());
            generics.insert(g.clone(), p);
        }

        self.new_params(&def.bounds, &mut generics, &def.span);
        let mut params = Vec::new();

        if def.receiver.is_some() {
            let s = self.self_ty.last().cloned().unwrap_or(Ty::Error);
            params.push(FnParam { label: None, ty: s, optional: false });
        }

        for p in &def.params {
            let ty = match &p.ty {
                Some(t) => self.whole_type(t, &generics, &p.pat.span),
                None => self.fresh(Kind::Any, &p.pat.span),
            };

            params.push(FnParam { label: p.label.clone(), ty, optional: p.default.is_some() });
        }

        let ret = match &def.ret {
            Some(t) => self.whole_type(t, &generics, &def.span),
            None => self.fresh(Kind::Any, &def.span),
        };

        let ret = if def.is_async { future(ret) } else { ret };
        self.fn_generics.insert(def, generics);
        Ty::Fn(params, Box::new(ret))
    }

    /// Functions that call each other, or only one.
    pub(super) fn check_group(&mut self, group: &[NodeId]) {
        for &n in group {
            self.check_node(n);
        }

        self.solve(false);
        self.settle_items(true);
        self.solve(false);
        self.settle_logic();

        for &n in group {
            let t = self.node_ty[&n].ty.clone();
            let is_of_trait = match n {
                NodeId::Method(i) => self.method_defs[i].2.is_some(),
                NodeId::Default(_) => true,
                NodeId::Free(_) => false,
            };
            self.check_chain_passed(self.node_def(n), &t, is_of_trait);
            let s = self.generalize(&t);
            self.node_ty.insert(n, s);
            self.checked.insert(n);
        }
    }

    /// Is it the `from` that a `distinct` type gets by itself?
    pub(super) fn only_wraps(&self, n: NodeId) -> bool {
        let NodeId::Method(i) = n else { return false };
        let (of, def, _) = &self.method_defs[i];
        let is_ours = self.library.iter().any(|part| part.contains(&def.span.start));
        def.name == "from" && is_ours && self.structs.get(of).is_some_and(|s| s.is_distinct)
    }

    pub(super) fn check_node(&mut self, n: NodeId) {
        let def = self.node_def(n);
        let is_of_dyn = matches!(n, NodeId::Method(i) if is_dyn(&self.method_defs[i].0));

        if is_of_dyn || def.is_c || crate::rust_crates::is_foreign(def) {
            return;
        }

        let Ty::Fn(params, ret) = self.node_ty[&n].ty.clone() else { return };

        let self_ty = match (&n, def.receiver.is_some()) {
            (NodeId::Method(_) | NodeId::Default(_), true) => params[0].ty.clone(),
            (NodeId::Default(i), false) => self.trait_self[&self.default_defs[*i].0].clone(),
            (NodeId::Method(i), false) => {
                let s = def.span.clone();
                self.node_self_ty(NodeId::Method(*i), &s)
            }
            _ => Ty::Error,
        };

        self.self_ty.push(self_ty);
        self.check_fn_body(def, &params, &ret, self.rust_signature(n));
        self.self_ty.pop();
    }

    pub(super) fn constant(&mut self, ty: Option<&Type>, value: &'a Expr, span: &Span) -> Ty {
        let written = ty.map(|t| self.conv_type(t, &HashMap::new(), span));
        written.iter().for_each(|t| self.wants(value, t));
        let mut vt = self.infer(value);

        if let Some(at) = written {
            let errors = self.errors.len();
            self.give(&at, &vt, &value.span);

            if self.errors.len() > errors {
                vt = at;
            }
        }

        self.note_open(Place::Constant(value.span.start), span, &vt);
        vt
    }

    /// `in_rust`: the signature of a method that a trait of a crate has.
    pub(super) fn check_fn_body(
        &mut self,
        def: &'a FnDef,
        params: &[FnParam],
        ret: &Ty,
        in_rust: Option<&[String; 2]>,
    ) {
        // What a `return` gives.
        let ret = match ret {
            Ty::Con(n, awaited) if def.is_async && n == ASYNC => &awaited[0],
            ret => ret,
        };

        self.scopes.push(HashMap::new());
        let jumps = std::mem::replace(&mut self.jumps, Jumps::OutsideLoops);
        self.generics.push(self.fn_generics.get(&(def as *const _)).cloned().unwrap_or_default());
        let mut i = 0;

        if def.receiver.is_some() {
            let t = params[0].ty.clone();
            self.bind("self", t);
            i = 1;
        }

        self.note_generics(def, params, ret);
        let mut names: Vec<String> = Vec::new();

        for (n, (p, fp)) in def.params.iter().zip(params[i..].iter()).enumerate() {
            if let Some(d) = &p.default {
                self.wants(d, &fp.ty);
                let dt = self.infer(d);
                self.give(&fp.ty, &dt, &d.span);
            }

            let place = if p.label.is_some() { Place::Label } else { Place::Parameter };
            self.note_open(place, &p.pat.span, &fp.ty);
            self.note_promised(def, n);
            let mut binds = Vec::new();
            self.pat(&p.pat, &fp.ty, &mut binds);
            let help = "take the value by a name, and `match` it in the body";
            self.only_patterns.push(OnlyPattern { pat: &p.pat, ty: fp.ty.clone(), help: Some(help) });

            for (n, _) in &binds {
                if names.contains(n) {
                    self.error("duplicate-name", &p.pat.span, format!("two parameters are named `{n}`"));
                }
            }

            names.extend(binds.iter().map(|b| b.0.clone()));
            self.bind_all(binds, &p.pat.span);
        }

        self.note_result(def, ret);
        let fallible = crate::ast::fn_is_fallible(def);
        let is_script = crate::lower::is_script(def);
        self.is_async |= def.is_async;

        let awaits = match def.is_async {
            true => Awaits::Yes,
            false if is_script => Awaits::AtTop,
            false => Awaits::No,
        };

        let (is_written, is_main) = (def.ret.is_some(), self.is_main(def));
        self.ret.push(RetCtx { ret: ret.clone(), is_written, is_open_main: is_main && !is_written, is_main, awaits });
        let known = self.errors.len();

        if def.ret.is_none() || fallible || self.resolve(ret) == unit() {
            self.note_unused(&def.body);
        }

        self.returns_chain(&def.body);
        self.wants(&def.body, ret);
        let body = self.infer(&def.body);
        let mut calls = Vec::new();
        last_calls(&def.body, &mut calls);

        if self.resolve(&body) == unit() && calls.iter().any(|call| self.ignorable.contains(call)) {
            self.dropped_results.insert(def.body.span.clone());
        }

        if let ExprKind::Block(stmts) = &def.body.kind {
            self.note_asked(stmts);
            self.offer_drop(stmts, &def.params, known);
        }

        self.no_last_return(&def.body);

        // A fallible body that ends in a statement ends with `Ok ()`.
        if fallible && matches!(self.resolve(&body), Ty::Tuple(ref t) if t.is_empty()) {
            let e = self.fresh(Kind::Any, &def.span);
            let ok = match self.resolve(ret) {
                Ty::Con(n, args) if n == "Result" => self.resolve(&args[0]),
                other => other,
            };
            let is_known = self.resolve(ret) == unit() && self.errors.len() > known;

            // `Ok ()` is of no use where a value is missing.
            let made = match ok {
                Ty::Var(_) | Ty::Error => Ty::Con("Result".into(), vec![unit(), e]),
                ok if ok == unit() => Ty::Con("Result".into(), vec![unit(), e]),
                _ => unit(),
            };

            // The `try` or `fail` has an error for a function that gives nothing.
            if !is_known {
                self.expect(ret, &made, &last_expr_span(&def.body));
            }
        } else {
            let span = last_expr_span(&def.body);
            let lacks_ok = self.wrapper(ret, &body) == Some("Ok");
            let known = self.errors.len();
            let wrong_error = self.wrong_error(ret, &body, &def.body);
            self.give(ret, &body, &span);

            if let Some(e) = self.errors.get_mut(known) {
                e.notes.extend(wrong_error);

                if lacks_ok {
                    let mut edits = Vec::new();
                    put_in_ok(&def.body, &mut edits);
                    e.fix = (!edits.is_empty()).then_some(Fix { applies: Applies::Machine, edits });
                }

                if let Some([text, _]) = in_rust {
                    e.help.get_or_insert(format!("in Rust the method is `{text}`"));
                }
            }

            let is_main = self.is_main(def);

            if def.ret.is_none() && (def.is_async || is_main) && self.is_future(&body) {
                self.unused_future(&span, "run it with `await`: the function gives its result, not another future");
            }
        }

        // `main` can pass on errors of any kind.
        if let Ty::Con(name, args) = self.resolve(ret) {
            if fallible && self.is_main(def) && name == "Result" && matches!(self.resolve(&args[1]), Ty::Var(_)) {
                self.expect(&args[1], &con("Error"), &def.span);
            }

            // Without a `try`, the Result on the last line says which error it is.
            for (made, span, fails) in std::mem::take(&mut self.main_errors) {
                let error = self.resolve(&args[1]);

                if error == con("Error") {
                    self.plain_errors.extend(self.without_display(&made).map(|name| (fails, name)));
                    continue;
                }

                if self.unify(&error, &made, &span).is_ok() {
                    continue;
                }

                let (error, made) = (self.show(&error), self.show(&made));
                let message = format!("the error of this function is `{error}`, and this is `{made}`");
                let last = last_expr_span(&def.body);
                let e = self.error("type-mismatch", &span, message);
                e.help = Some("with a `try` before its last line, `main` can end with any error".into());
                e.fix = Fix::insert(Applies::Maybe, last.start, "try ");
            }
        }

        self.jumps = jumps;
        self.generics.pop();
        self.ret.pop();
        self.scopes.pop();
    }

    /// Which side of an `if` or a `match` gives it another error than the function has.
    fn wrong_error(&self, wanted: &Ty, found: &Ty, body: &Expr) -> Option<(Span, String)> {
        let (Ty::Con(a, wanted), Ty::Con(b, inside)) = (self.resolve(wanted), self.resolve(found)) else { return None };

        if (a.as_str(), b.as_str()) != ("Result", "Result") || self.could_be(&wanted[1], &inside[1]) {
            return None;
        }

        let side = err_of_a_side(body, false)?;
        Some((side.clone(), format!("this has a `{}` in it", self.show(&inside[1]))))
    }
}

/// The first `Err …` that a side of an `if` or a `match` ends with.
fn err_of_a_side(e: &Expr, is_side: bool) -> Option<&Span> {
    match &e.kind {
        ExprKind::Block(stmts) => match stmts.last() {
            Some(Stmt::Expr(last)) => err_of_a_side(last, is_side),
            _ => None,
        },
        ExprKind::If { then, else_: Some(or), .. } | ExprKind::IfLet { then, else_: Some(or), .. } => {
            err_of_a_side(then, true).or_else(|| err_of_a_side(or, true))
        }
        ExprKind::Match { arms, .. } => arms.iter().find_map(|arm| err_of_a_side(&arm.body, true)),
        ExprKind::Call(f, _) if is_side && matches!(&f.kind, ExprKind::Name(name) if name == "Err") => Some(&e.span),
        _ => None,
    }
}

/// Writes an `Ok` around each value that a body can end with.
fn put_in_ok(e: &Expr, edits: &mut Vec<Edit>) {
    match &e.kind {
        ExprKind::Block(stmts) => {
            if let Some(Stmt::Expr(last)) = stmts.last() {
                put_in_ok(last, edits);
            }
        }
        ExprKind::If { then, else_: Some(or), .. } | ExprKind::IfLet { then, else_: Some(or), .. } => {
            put_in_ok(then, edits);
            put_in_ok(or, edits);
        }
        ExprKind::Match { arms, .. } => arms.iter().for_each(|arm| put_in_ok(&arm.body, edits)),
        kind => {
            let is_one_word =
                matches!(kind, ExprKind::Name(_) | ExprKind::Int(..) | ExprKind::Str(_) | ExprKind::Tuple(_));
            let (open, close) = if is_one_word { ("Ok ", "") } else { ("Ok (", ")") };
            edits.push(Edit { span: e.span.start..e.span.start, new: open.into(), from: None, after: None });
            edits.push(Edit { span: e.span.end..e.span.end, new: close.into(), from: None, after: None });
        }
    }
}

pub(super) fn collect_letters(t: &Type, f: &mut impl FnMut(&str)) {
    match t {
        Type::Path { segments, args } => {
            if segments.len() == 1 && segments[0].len() == 1 && segments[0].chars().all(|c| c.is_ascii_uppercase()) {
                f(&segments[0]);
            }

            args.iter().for_each(|a| collect_letters(a, f));
        }
        Type::Dyn(_) => {}
        Type::Ref { inner, .. } | Type::Ptr { inner, .. } | Type::Slice(inner) | Type::Option(inner) => {
            collect_letters(inner, f)
        }
        Type::Array { elem, .. } => collect_letters(elem, f),
        Type::Tuple(items) => items.iter().for_each(|a| collect_letters(a, f)),
        Type::Fn { params, ret } => {
            params.iter().for_each(|a| collect_letters(a, f));
            collect_letters(ret, f);
        }
        Type::Infer => {}
    }
}

/// Tarjan's algorithm; components come out callees first.
pub(super) fn tarjan(n: usize, edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct St<'e> {
        edges: &'e [Vec<usize>],
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        on: Vec<bool>,
        stack: Vec<usize>,
        next: usize,
        out: Vec<Vec<usize>>,
    }
    fn visit(s: &mut St, v: usize) {
        s.index[v] = Some(s.next);
        s.low[v] = s.next;
        s.next += 1;
        s.stack.push(v);
        s.on[v] = true;

        for &w in &s.edges[v].clone() {
            if s.index[w].is_none() {
                visit(s, w);
                s.low[v] = s.low[v].min(s.low[w]);
            } else if s.on[w] {
                s.low[v] = s.low[v].min(s.index[w].unwrap());
            }
        }

        if s.low[v] == s.index[v].unwrap() {
            let mut comp = Vec::new();

            loop {
                let w = s.stack.pop().unwrap();
                s.on[w] = false;
                comp.push(w);

                if w == v {
                    break;
                }
            }

            comp.sort();
            s.out.push(comp);
        }
    }
    let mut s =
        St { edges, index: vec![None; n], low: vec![0; n], on: vec![false; n], stack: vec![], next: 0, out: vec![] };
    for v in 0..n {
        if s.index[v].is_none() {
            visit(&mut s, v);
        }
    }

    s.out
}

pub(super) fn is_of_language(name: &str) -> bool {
    crate::prelude::is_builtin_type(name)
        || matches!(name, "Io.Error" | "Error" | "Range" | "MutPtr" | "ConstPtr" | "Ordering" | "Tasks" | ASYNC | LAZY)
}

/// How many types a built-in type holds.
fn builtin_arity(name: &str) -> usize {
    match name {
        "Vector" | "Option" | "Range" | "MutPtr" | "ConstPtr" | LAZY => 1,
        "Map" | "Result" => 2,
        _ => 0,
    }
}

/// Does everyone who writes it mean the same type? A `float` has 64 bits in Python and 32 in C.
fn has_one_meaning(name: &str) -> bool {
    // `Array<string>` of TypeScript
    name == "Array"
        || !matches!(
            name.to_lowercase().as_str(),
            "number" | "float" | "text" | "list" | "array" | "slice" | "hash" | "rune" | "void" | "unit"
        )
}

/// What a type of another language is called here.
pub(super) fn elsewhere(name: &str) -> Option<&'static str> {
    Some(match name.to_lowercase().as_str() {
        "int" | "integer" | "long" | "int64" => "i64",
        "int8" => "i8",
        "int16" => "i16",
        "int32" => "i32",
        "uint" | "uint64" => "u64",
        "byte" | "uint8" => "u8",
        "uint16" => "u16",
        "uint32" => "u32",
        "size_t" => "usize",
        "float" | "double" | "number" | "float64" => "f64",
        "float32" => "f32",
        "rune" => "char",
        "string" | "text" => "String",
        "boolean" => "bool",
        "vec" | "list" | "array" | "slice" => "Vector",
        "hashmap" | "dict" | "dictionary" | "hash" => "Map",
        "hashset" => "Set",
        "btreemap" | "treemap" => "SortedMap",
        "vecdeque" => "Deque",
        "binaryheap" => "Heap",
        "void" | "unit" => "()",
        _ => return None,
    })
}

/// The linker writes an `impl Default`, so that one isn't derived any more.
fn derived(deriving: &[String]) -> impl Iterator<Item = String> + '_ {
    deriving.iter().filter(|tr| *tr != "Default").cloned()
}

/// `Eq, Ord and Hash`
pub(super) fn list(names: &[impl AsRef<str>]) -> String {
    let names: Vec<&str> = names.iter().map(|n| n.as_ref()).collect();

    match names.split_last() {
        Some((last, others)) if !others.is_empty() => format!("{} and {last}", others.join(", ")),
        _ => names.concat(),
    }
}

/// ``the field `id` of `Order` is missing`` and ``the fields `id` and `total` of `Order` are missing``
pub(crate) fn missing_fields(names: &[&str], of: Option<&str>) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
    let (fields, are) = if names.len() == 1 { ("field", "is") } else { ("fields", "are") };
    let of = of.map(|of| format!(" of `{of}`")).unwrap_or_default();
    format!("the {fields} {}{of} {are} missing", list(&quoted))
}

/// `1 value` and `2 values`
pub(super) fn values(count: usize) -> String {
    format!("{count} value{}", if count == 1 { "" } else { "s" })
}

/// The first three, and how many more there are: `A, B, C and 7 others`. A long program
/// must not make an error long.
pub(crate) fn few(names: &[String]) -> String {
    match names.len() {
        0..=3 => list(names),
        4 => format!("{} and one other", names[..3].join(", ")),
        all => format!("{} and {} others", names[..3].join(", "), all - 3),
    }
}

/// Stands for a `&mut T` where its copies matter.
const MUT_BORROW: &str = "&mut";

/// `ty`, written as `t`, with its borrows: a `&` can be copied, whatever it
/// points to, and a `&mut` can't.
fn as_copied(t: &Type, ty: &Ty) -> Ty {
    match (t, ty) {
        (Type::Ref { mutable, .. }, _) => {
            if *mutable {
                con(MUT_BORROW)
            } else {
                unit()
            }
        }
        (Type::Option(t) | Type::Array { elem: t, .. } | Type::Slice(t), Ty::Con(n, args)) => {
            Ty::Con(n.clone(), args.iter().map(|ty| as_copied(t, ty)).collect())
        }
        (Type::Path { args: ts, .. }, Ty::Con(n, args)) if ts.len() == args.len() => {
            Ty::Con(n.clone(), ts.iter().zip(args).map(|(t, ty)| as_copied(t, ty)).collect())
        }
        (Type::Tuple(ts), Ty::Tuple(tys)) => Ty::Tuple(ts.iter().zip(tys).map(|(t, ty)| as_copied(t, ty)).collect()),
        _ => ty.clone(),
    }
}

/// Those derives also know a borrowed text.
pub(crate) const FROM_STR: &str = "Rust.std.str.FromStr";

/// Is it a derive of a crate that reads what is in the type from a text? As `Rust.clap.Parser`, or
/// `::clap::Parser`.
pub(crate) fn reads_text(tr: &str) -> bool {
    let krate = tr.trim_start_matches("Rust.").trim_start_matches("::");
    krate.starts_with("clap.") || krate.starts_with("clap::")
}
fn is_serde(tr: &str) -> bool {
    matches!(tr, "Rust.serde.Serialize" | "Rust.serde.Deserialize")
}
