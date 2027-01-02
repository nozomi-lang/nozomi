//! `x.name`: fields and methods, and those of the built-in types.

use super::hints::{Hint, INTO};
use super::*;
use crate::link::shared_names::{functions_of_built_in, methods_of_built_in};
use crate::prelude::is_of_chain;

/// What a program may use of `Intrinsics`. The rest is for the library's own
/// files: `lock_take` and others trust the numbers they are given.
const RAW_MEMORY: &[&str] = &["alloc", "resize", "free"];

impl<'a> Checker<'a> {
    /// Integers have no `wrapping_add`. If both sides are integers of one
    /// type, the error says which operator wraps, and gets a fix.
    pub(super) fn offer_wrapping_operator(&mut self, f: &Expr, args: &[(Option<String>, Ty, Span)]) {
        let (ExprKind::Field(of, name), [(None, given, _)]) = (&f.kind, args) else { return };

        let operator = match name.as_str() {
            "wrapping_add" => "+%",
            "wrapping_sub" => "-%",
            "wrapping_mul" => "*%",
            _ => return,
        };

        let receiver = self.expr_types.get(&(&**of as *const _));
        let Some(Ty::Con(int, _)) = receiver.map(|t| self.resolve(t)) else { return };

        let fits = match self.resolve(given) {
            Ty::Con(other, _) => other == int,
            Ty::Var(v) => self.vars[v as usize].kind == Kind::Int,
            _ => false,
        };

        if !INTS.contains(&int.as_str()) || !fits {
            return;
        }

        if let Some(error) = self.errors.iter_mut().rev().find(|e| e.span == f.span) {
            error.help = Some(format!("integers wrap with an operator: `{operator}`"));
            error.wraps = Some(f.span.end);
        }
    }

    /// What `f` is in this call. `text.contains c` looks for a text or a character. This
    /// is decided by what the call is known to give, so without a type it is a text.
    pub(super) fn search(&mut self, f: &Expr, ft: Ty, last: Option<&Expr>, given: &[(Option<String>, Ty, Span)]) -> Ty {
        let (ExprKind::Field(_, name), Some(last)) = (&f.kind, last) else { return ft };

        if !SEARCHES.contains(&name.as_str()) {
            return ft;
        }

        if let ExprKind::Char(c) = last.kind {
            self.written_chars.insert(f.span.clone(), (last.span.clone(), c));
        }

        if given.last().is_some_and(|g| self.is_open(&g.1)) {
            self.solve(false);
        }

        self.fit_char(&f.span, ft, given)
    }

    pub(super) fn fit_char(&mut self, f: &Span, ft: Ty, given: &[(Option<String>, Ty, Span)]) -> Ty {
        let is_char = given.last().is_some_and(|g| self.resolve(&g.1) == con("char"));

        if !is_char || !self.searches.contains(f) {
            return ft;
        }

        let Ty::Fn(mut params, ret) = self.resolve(&ft) else { return ft };

        if params.len() == given.len() {
            params.last_mut().expect("as many as are given").ty = con("char");

            // One that is written has one form.
            if let Some((at, c)) = self.written_chars.remove(f) {
                let text = format!("{:?}", c.to_string());
                let e = self.error("type-mismatch", &at, "expected `String`, found `char`");
                e.help = Some(format!("write it as a text: `{text}`"));
                e.fix = Fix::replace(Applies::Machine, at, text);
            }
        }

        Ty::Fn(params, ret)
    }

    /// `text.split (fun c -> …)`: where the function is. It takes a character,
    /// so what it does with it is right.
    pub(super) fn cuts_where(&mut self, f: &Expr, ft: &Ty, args: &[(Option<String>, Ty, Span)]) -> Option<Span> {
        let (ExprKind::Field(_, name), [(None, given, at)]) = (&f.kind, args) else { return None };
        let (Ty::Fn(wanted, _), Ty::Fn(params, _)) = (self.resolve(ft), self.resolve(given)) else { return None };
        let ([separator], [param]) = (wanted.as_slice(), params.as_slice()) else { return None };
        let is_of_text = name == "split" && self.resolve(&separator.ty) == con("String");

        if !is_of_text || self.unify(&param.ty, &con("char"), at).is_err() {
            return None;
        }

        self.solve(false);
        Some(at.clone())
    }

    /// `t.name`: a field, a method (called when it takes no arguments),
    /// or a tuple element.
    pub(super) fn member(&mut self, t: &Ty, name: &str, span: &Span) -> Ty {
        let rt = self.resolve(t);

        match &rt {
            Ty::Error => return Ty::Error,
            Ty::Var(_) => {
                let r = self.fresh(Kind::Any, span);
                self.deferred.push(Deferred::Member {
                    recv: t.clone(),
                    name: name.to_string(),
                    result: r.clone(),
                    span: span.clone(),
                    trusted: self.trusted,
                });
                return r;
            }
            Ty::Tuple(items) => {
                if let Ok(i) = name.parse::<usize>() {
                    if let Some(x) = items.get(i) {
                        return x.clone();
                    }
                }
            }
            _ => {}
        }

        let Some(name) = self.meant_method(&rt, name, span) else { return Ty::Error };
        let name = &*name;

        if let Some(plain) = self.method_of_dyn(&rt, name) {
            self.versions.insert(span.clone(), plain.into());
            return self.member(&rt, plain, span);
        }

        if let Some((plain, tr)) = self.method_of_crate(&rt, name) {
            let before = self.meant_trait.replace(tr.into());
            let is_of_language = matches!(&rt, Ty::Con(tn, _) if !tn.starts_with("Rust."));
            // A text has a `parse` itself, and `ValueExt.parse text` calls the other one.
            let of_trait = if is_of_language { self.trait_member(&rt, plain, span) } else { None };
            let found = of_trait.unwrap_or_else(|| self.member(&rt, plain, span));
            self.meant_trait = before;
            return found;
        }

        if self.lacks_trait(&rt, name, span) {
            return Ty::Error;
        }

        if let Ty::Param(p) = &rt {
            let bounds = self.params[*p as usize].bounds.clone();

            for b in &self.with_supers(&bounds) {
                if let Some(v) = self.trait_val(b, name) {
                    return self.val_member(v, &rt, span);
                }
            }

            if name == "clone" {
                return rt;
            }

            if name == "cmp" {
                return self.cmp(rt, span);
            }

            if let Some(t) = self.iterator_method(&rt, name, span) {
                return t;
            }

            if name == "drop" && self.with_supers(&bounds).iter().any(|b| b == "Drop") {
                return self.dropped_by_hand(span);
            }

            let pn = self.params[*p as usize].name.clone();

            if let Some(message) = bounds.iter().find_map(|b| self.refused_of_bound(b, name)) {
                let help = format!("write the type itself in place of `{pn}`, if that has the method");
                self.error("unsupported", span, message).help = Some(help);
                return Ty::Error;
            }

            let hint = self.bounds_hint(&self.with_supers(&bounds), name);
            let e = self.error("missing-impl", span, format!("`{pn}` has no method `{name}`"));
            e.help = Some(if bounds.is_empty() {
                format!("`{pn}` has no bounds, so nothing is known about it: add one, as in `<{pn}: Shape>`")
            } else if let Some(tr) = bounds.iter().find_map(|b| b.strip_prefix("Rust.std.")) {
                let short = crate::link::short_name(tr);
                format!(
                    "the methods of Rust's `{short}` can't be called here: take the type itself, as in `text: &String`"
                )
            } else {
                e.offer(name, Some(hint));
                return Ty::Error;
            });
            return Ty::Error;
        }

        if name == "cmp" && matches!(rt, Ty::Tuple(_)) {
            return self.cmp(rt, span);
        }

        if name == "clone" && matches!(rt, Ty::Tuple(_)) {
            return rt;
        }

        let Ty::Con(tn, _) = &rt else {
            if let Some(t) = self.trait_member(&rt, name, span) {
                return t;
            }

            let s = self.show(&rt);
            let help = match name {
                "into" => {
                    self.intos.insert(span.clone(), rt.clone());
                    Some(INTO.to_string())
                }
                _ => self.uncalled(&rt),
            };
            self.mistaken.push(rt);
            self.error("type-mismatch", span, format!("a `{s}` has no field or method `{name}`")).help = help;
            return Ty::Error;
        };

        if tn == "String" && SEARCHES.contains(&name) {
            self.searches.insert(span.clone());
        }

        if self.structs.get(tn).is_some_and(|s| s.fields.iter().any(|(f, _)| f == name)) {
            let field = self.field_type(&rt, name, span);
            let is_method = self.called.contains(span) && tn.starts_with("Rust.") && self.has_self(tn, name, span);

            if !is_method || matches!(self.resolve(&field), Ty::Fn(..)) {
                return field;
            }
        }

        let before = self.deferred.len();
        let found = if tn.starts_with("Rust.") {
            let on_type = !self.has_self(tn, name, span) && self.behind(&rt, name, span).is_some()
                || self.is_meant_behind(&rt, name, span);

            if on_type {
                None
            } else {
                self.rust_method(name, Some(&rt), tn, span)
            }
        } else {
            let id = self.methods.get(tn).and_then(|ms| ms.iter().find(|(m, _)| m == name)).map(|(_, id)| *id);
            id.map(|id| (id, self.node_scheme_ty(id, span)))
        };

        if let Some((id, ft)) = found {
            self.private_method(tn, id, name, span);
            let def = self.node_def(id);
            let Ty::Fn(params, ret) = ft else { return Ty::Error };

            if def.receiver.is_none() {
                self.error("type-mismatch", span, format!("`{name}` has no `self`: call it as `{tn}.{name}`"));
                return Ty::Error;
            }

            let recv_ty = params[0].ty.clone();
            self.expect(&recv_ty, &rt, span);
            self.settle_new_families(before);
            let rest: Vec<FnParam> = params[1..].to_vec();

            if rest.is_empty() && !def.unit_param {
                return *ret;
            }

            return Ty::Fn(rest, ret);
        }

        if let Some(t) = self.lazy_member(&rt, name, span) {
            return t;
        }

        // A trait method the impl doesn't override: the trait's `val` line.
        for tr in self.impls.get(tn).cloned().unwrap_or_default() {
            if let Some(v) = self.trait_val(&tr, name) {
                return self.val_member(v, &rt, span);
            }
        }

        if let (Ty::Con(_, args), "Range", "start" | "end") = (&rt, tn.as_str(), name) {
            return args[0].clone();
        }

        if tn == "Range" && changes_builtin("Vector", name) {
            let s = self.show(&rt);
            let e = self.error("type-mismatch", span, format!("a `{s}` can't be changed, so it has no `{name}`"));
            e.help = Some("`.collect` makes a Vector of its items".into());
            return Ty::Error;
        }

        // A program that uses `rayon` means the ones of `rayon`.
        if tn == "Vector" && name.starts_with("par_sort") {
            if let Some(t) = self.trait_member(&rt, name, span) {
                return t;
            }
        }

        if matches!(name, "clone" | "share") {
            if let Some(target) = self.copied_behind(&rt, span) {
                return self.member(&target, name, span);
            }
        }

        if let Some((params, ret)) = self.known_method(&rt, tn, name, span) {
            return if params.len() == 1 { ret } else { Ty::Fn(params[1..].to_vec(), ret.into()) };
        }

        let foreign = tn.starts_with("Rust.");
        // What `Deref` leads to.
        let refused = self.refused.is_some_and(|r| r.contains_key(&format!("{tn}.{name}")));

        if foreign && !refused {
            let target = match self.has_method(tn, name) {
                true => self.behind(&rt, name, span),
                false => self.rust_target(&rt, span),
            };

            if let Some(target) = target {
                let before = self.errors.len();
                let t = self.member(&target, name, span);
                self.also_asked(before, &rt);
                let help = self.copy_hint(&target, name);

                if let (Some(e), true) = (self.errors.get_mut(before), help.is_some()) {
                    e.help = help;
                }

                return t;
            }
        }

        if foreign && self.has_method(tn, name) {
            let (s, kinds) = (self.show(&rt), self.kinds_with(tn, name));
            self.error("type-mismatch", span, format!("a `{s}` has no `{name}`: Rust has it for {kinds}"));
            return Ty::Error;
        }

        // A Rust iterator has the methods of the Vector of its items.
        if let Some(item) = if foreign { self.item_of_next(&rt, tn, span) } else { None } {
            let before = self.errors.len();
            let t = self.member(&Ty::Con("Vector".into(), vec![item]), name, span);
            self.also_asked(before, &rt);
            return t;
        }

        // What the type has itself comes before what a trait of a crate gives it, as in Rust.
        if let Some(t) = self.iterator_method(&rt, name, span) {
            return t;
        }

        if let Some(t) = self.trait_member(&rt, name, span) {
            return t;
        }

        // A Range works as a Vector of its items.
        if let (Ty::Con(_, args), "Range") = (&rt, tn.as_str()) {
            let items = Ty::Con("Vector".into(), args.clone());

            if let Some(t) = self.trait_member(&items, name, span) {
                return t;
            }
        }

        if name == "drop" && self.has_destructor(tn) {
            return self.dropped_by_hand(span);
        }

        let s = self.show(&rt);
        let why = self.refused.and_then(|r| r.get(&format!("{tn}.{name}")).or_else(|| r.get(&format!("({name})"))));

        match why {
            Some(why) => drop(self.error("unsupported", span, format!("`{tn}.{name}` can't be used yet: {why}"))),
            None => {
                let hint = if self.is_future(&rt) {
                    Some(Hint::words(format!("`await` it first, as in `(await …).{name}`")))
                } else if let Some(tr) = self.trait_elsewhere(&rt, name, span) {
                    Some(Hint::words(format!("a Rust trait has it: add `use {tr}` to this file")))
                } else {
                    self.member_hint(&rt, name)
                };

                if name == "into" {
                    self.intos.insert(span.clone(), rt.clone());
                }

                let near = hint.as_ref().and_then(|h| h.name.clone());
                let misspelt = self.misspelt(&rt, name, true).filter(|_| hint.is_none() || near.is_some());
                let has = if hint.is_none() { self.what_it_has(tn, span, true) } else { None };
                let e = self.error("type-mismatch", span, format!("a `{s}` has no field or method `{name}`"));
                e.help = has;
                e.offer(name, hint);
                e.misspelt = misspelt;
                return self.as_if(near, |c, near| c.member(&rt, near, span));
            }
        }

        Ty::Error
    }

    /// What there is instead, where no name is near: on a value of the type, or on the type itself.
    fn what_it_has(&self, of: &str, span: &Span, on_value: bool) -> Option<String> {
        if let Some(info) = self.structs.get(of).filter(|s| !s.is_library && !of.starts_with("Rust.")) {
            let listed = self.interface(of, span).map(|(_, listed)| listed);
            let can_see = |name: &str| listed.is_none_or(|l| l.methods.contains(name));
            let methods = self.methods.get(of).into_iter().flatten();
            let is_here = |id: NodeId| self.node_def(id).receiver.is_some() == on_value;
            let methods = methods.filter(|(name, id)| is_here(*id) && can_see(name));
            let fields = info.fields.iter().filter(|_| on_value && listed.is_none_or(|l| l.fields));
            let mut all: Vec<String> = Vec::new();

            for name in fields.map(|f| &f.0).chain(methods.map(|(name, _)| name)).map(|name| format!("`{name}`")) {
                if !all.contains(&name) {
                    all.push(name);
                }
            }

            let what = if on_value { "it".to_string() } else { format!("`{of}`") };
            return (!all.is_empty()).then(|| format!("{what} has {}", few(&all)));
        }

        let page = match builtin_key(of) {
            "int" | "uint" => "Integer",
            "float" => "Float",
            own @ ("Vector" | "String" | "Map" | "Option" | "Result" | "bool" | "char") => own,
            _ => return None,
        };

        Some(format!("`nozomi guide {page}` shows what it has"))
    }

    /// For the docs of its crate, which know more names than the program uses.
    fn misspelt(&self, of: &Ty, name: &str, is_on_value: bool) -> Option<Box<Misspelt>> {
        Some(Box::new(Misspelt { name: name.into(), of: vec![self.zonk(of)], is_on_value }))
    }

    /// The last error is about what `t` leads to, and the name can be meant for `t` itself.
    fn also_asked(&mut self, errors_before: usize, t: &Ty) {
        let t = self.zonk(t);

        if let Some(misspelt) = self.errors.get_mut(errors_before).and_then(|e| e.misspelt.as_mut()) {
            misspelt.of.insert(0, t);
        }
    }

    /// A method that the language or its library gives `rt`, whose name is `tn`.
    /// The receiver is the first parameter. What `x.name` and `T.name` share.
    fn known_method(&mut self, rt: &Ty, tn: &str, name: &str, span: &Span) -> Option<(Vec<FnParam>, Ty)> {
        if let Some(found) = self.lanes_method(tn, name, span) {
            return Some(found);
        }

        let key = builtin_key(tn);

        let sig = if key == "Vector" && name == "flatten" {
            let is_option =
                matches!(rt, Ty::Con(_, args) if matches!(self.resolve(&args[0]), Ty::Con(n, _) if n == "Option"));
            Some(if is_option { "Vector<U?> -> Vector<U>" } else { "Vector<Vector<U>> -> Vector<U>" })
        } else {
            builtin_method(key, name).or_else(|| self.core_method(key, name, span))
        };

        if let Some(sig) = sig {
            if crate::link::is_ignorable(key, name) {
                self.ignorable.insert(span.clone());
            }

            if key.ends_with("Ptr") && !matches!(name, "is_null" | "as_const") {
                self.need_unsafe(span, &format!("`{name}` on a raw pointer"));
            }

            if let (Ty::Con(_, args), "Map", "insert" | "get" | "get_mut" | "remove" | "contains_key") = (rt, key, name)
            {
                self.map_keys.push((span.clone(), args[0].clone(), None));
            }

            if let (Ty::Con(_, args), "Vector") = (rt, key) {
                match name {
                    "fill_next" => self.need_unsafe(span, "calling `fill_next`"),
                    "sort" | "par_sort" | "max" | "min" => self.need(&args[0], "Ord", span),
                    "contains" => self.need(&args[0], "Eq", span),
                    "join" => self.need(&args[0], "Display", span),
                    _ => {}
                }
            }

            let Ty::Fn(mut params, ret) = self.sig(sig, span) else { return None };

            // The receiver: a Range works as a Vector of its items.
            let recv = match (rt, key) {
                (Ty::Con(n, args), "Vector") if n == "Range" => Ty::Con("Vector".into(), args.clone()),
                _ => rt.clone(),
            };

            let p0 = params[0].ty.clone();
            self.expect(&p0, &recv, span);

            if let ("Vector", "zip" | "extend" | "chain", Ty::Con(_, args)) = (key, name, &params.last().unwrap().ty) {
                let given = self.fresh(Kind::Any, span);
                let elem = args[0].clone();
                let items = Deferred::Items { given: given.clone(), elem, is_for_rust: false, span: span.clone() };
                self.deferred.push(items);
                params[1].ty = given;
            }

            // What the interpreter needs to know about numbers.
            match (name, &ret) {
                ("abs" | "pow" | "sum" | "product", _) => self.int_ops.push((span.clone(), (*ret).clone())),
                _ if matches!(key, "int" | "uint") => self.int_ops.push((span.clone(), rt.clone())),
                ("parse" | "parse_base", t) => {
                    if let Ty::Con(_, parts) = &**t {
                        self.int_ops.push((span.clone(), parts[0].clone()));

                        if name == "parse_base" {
                            self.require_kind(&parts[0], Kind::Int, span, "`parse_base`");
                        } else if let Ty::Var(v) = self.resolve(&parts[0]) {
                            self.vars[v as usize].kind = Kind::Parsed;
                        }
                    }
                }
                _ => {}
            }

            if matches!(name, "sum" | "product") {
                self.require_kind(&ret, Kind::Num, span, &format!("`{name}`"));
            }

            self.is_parallel |= key == "Vector" && name.starts_with("par_sort");

            if let ("sort_by" | "par_sort_by", Some(FnParam { ty: Ty::Fn(_, by), .. })) = (name, params.get(1)) {
                self.need(by, "Ord", span);
            }

            if let ("Tasks", Ty::Con(_, error), Ty::Con(_, child)) = (key, &p0, &params.last().unwrap().ty) {
                // The error of a task that is on its own is only logged.
                let own = self.fresh(Kind::Any, span);
                let error = if name == "spawn" { error[0].clone() } else { own };
                self.deferred.push(Deferred::Spawn { child: child[0].clone(), error, span: span.clone() });
            }

            if key == "Atomic" && name.starts_with("fetch_") {
                self.require_kind(&ret, Kind::Int, span, &format!("`{name}`"));
            }

            return Some((params, *ret));
        }

        let this = FnParam { label: None, ty: rt.clone(), optional: false };
        let foreign = tn.starts_with("Rust.");

        if (name == "clone" || name == "share") && tn != "Atomic" && !is_dyn(tn) {
            if foreign && self.implements(rt, "Clone") == Some(false) {
                self.error(
                    "missing-impl",
                    span,
                    format!("a `{tn}` can't be copied: Rust's `Clone` isn't there for it"),
                );
            }

            return Some((vec![this], rt.clone()));
        }

        if name == "cmp" && !foreign && !is_dyn(tn) && lanes(tn).is_none() {
            self.need(rt, "Ord", span);
            return Some((vec![this.clone(), this], con("i32")));
        }

        None
    }

    /// `String.trim`, `i8.abs`: a method as a function.
    fn method_of_type(&mut self, tn: &str, name: &str, span: &Span) -> Option<Ty> {
        // No value has the type `Task` or `Ptr`, unless it is one of the program.
        let is_only_name =
            matches!(tn, "Task" | "Ptr") && !self.structs.contains_key(tn) && !self.enums.contains_key(tn);

        if tn.starts_with("Rust.") || is_only_name {
            return None;
        }

        let count = if matches!(tn, "Atomic" | "Tasks") { 1 } else { self.arity(tn) };
        let args = (0..count).map(|_| self.fresh(Kind::Any, span)).collect();
        let of = Ty::Con(tn.to_string(), args);

        if let Some((params, ret)) = self.known_method(&of, tn, name, span) {
            return Some(Ty::Fn(params, ret.into()));
        }

        // An iterator has the methods of a Vector of its items.
        if !self.has_items(&of) || !self.is_iterator_method(name) {
            return None;
        }

        let items = self.elem_type(&of, span);
        let id = self.methods.get("Vector").and_then(|ms| ms.iter().find(|(m, _)| m == name)).map(|(_, id)| *id);

        let found = match id {
            Some(id) => Some(self.node_scheme_ty(id, span)),
            None => self.method_of_type("Vector", name, span),
        };

        let Some(Ty::Fn(mut params, ret)) = found else { return None };
        self.expect(&params[0].ty, &Ty::Con("Vector".into(), vec![items]), span);
        params[0].ty = of;
        Some(Ty::Fn(params, ret))
    }

    pub(super) fn has_items(&self, t: &Ty) -> bool {
        match t {
            Ty::Con(n, _) => {
                n == "Range" || self.is_chain(t) || self.has_method(n, "next") || self.has_method(n, "iter")
            }
            Ty::Param(p) => self.with_supers(&self.params[*p as usize].bounds).iter().any(|b| b == "Iterator"),
            _ => false,
        }
    }

    /// Does an iterator have this method of a Vector?
    pub(super) fn is_iterator_method(&self, name: &str) -> bool {
        match self.methods.get("Vector").and_then(|ms| ms.iter().find(|(m, _)| m == name)) {
            Some((_, id)) => self.node_def(*id).receiver != Some(Receiver::RefMut),
            None => is_of_chain(name),
        }
    }

    /// `team.map f`, where `team` is an `Iterator` or has an `iter`.
    fn iterator_method(&mut self, t: &Ty, name: &str, span: &Span) -> Option<Ty> {
        if !self.has_items(t) || !self.is_iterator_method(name) {
            return None;
        }

        let items = Ty::Con("Vector".into(), vec![self.elem_type(t, span)]);
        Some(self.member(&items, name, span))
    }

    /// `a.cmp b`, which every type with an order has.
    fn cmp(&mut self, ty: Ty, span: &Span) -> Ty {
        self.need(&ty, "Ord", span);
        let other = FnParam { label: None, ty, optional: false };
        Ty::Fn(vec![other], Box::new(Ty::Con("i32".into(), vec![])))
    }

    /// A method that a Rust trait gives one of Nozomi's types.
    pub(super) fn trait_member(&mut self, t: &Ty, name: &str, span: &Span) -> Option<Ty> {
        let mut found: Option<(usize, NodeId, Vec<FnParam>, Ty)> = None;
        let mut rival = None;
        let mut obligations = Vec::new();

        for id in self.trait_methods.get(name).cloned().unwrap_or_default() {
            let about = self.trait_uses.and_then(|all| all.get(&self.node_def(id).name));

            if !self.is_there_for(id, t, span) || !self.is_of_meant_trait(about) {
                continue;
            }

            let start = self.deferred.len();
            let candidate = self.node_scheme_ty(id, span);
            self.uses.pop();
            let pending = self.deferred.split_off(start);
            let Ty::Fn(params, ret) = candidate else { continue };
            // `impl<T> Trait for T` comes after one for exactly this type.
            let any = self.is_open(&params[0].ty);

            // One for a `(u16, T)` says more than one for an `(A, B)`.
            let mut open = Vec::new();
            self.free_vars(&params[0].ty, &mut open);
            let rank = if any { usize::MAX } else { open.len() };
            let is_better = found.as_ref().is_none_or(|f| !any && rank <= f.0);
            let same_rank = found.as_ref().filter(|f| f.0 == rank).map(|f| f.1);

            if (is_better || same_rank.is_some()) && self.could_be(&params[0].ty, t) {
                let other = same_rank.and_then(|other| self.other_trait(other, id));
                rival = if same_rank.is_some() { rival.or(other) } else { None };

                if is_better {
                    obligations = pending;
                    found = Some((rank, id, params, *ret));
                }
            }
        }

        if let Some(rival) = rival {
            let (message, help) = rust_types::which_trait(name, rival, true, span);
            self.error("type-mismatch", span, message).help = help;
            return Some(Ty::Error);
        }

        let (_, id, params, ret) = found?;
        let before = self.deferred.len();
        self.deferred.extend(obligations);
        self.uses.push((span.clone(), outside::Use::Function(id)));
        self.expect(&params[0].ty, t, span);
        self.settle_new_families(before);
        self.trait_calls.insert(span.clone(), self.node_def(id).name.clone());
        let rest = params[1..].to_vec();
        Some(if rest.is_empty() { ret } else { Ty::Fn(rest, ret.into()) })
    }

    /// `level` for the `level#Rust.pots.Heat` of a `dyn Heat`, whose methods have no other name.
    fn method_of_dyn<'n>(&self, t: &Ty, name: &'n str) -> Option<&'n str> {
        let (plain, tr) = name.split_once('#')?;
        let Ty::Con(of, _) = t else { return None };
        let of = crate::rust_crates::trait_of_object(of)?;
        self.with_supers(&[of]).iter().any(|has| has == tr).then_some(plain)
    }

    /// `level` and `Rust.pots.Heat` for `level#Rust.pots.Heat`, if a crate gives the type this method.
    fn method_of_crate<'n>(&self, t: &Ty, name: &'n str) -> Option<(&'n str, &'n str)> {
        let named = name.split_once('#').filter(|(_, tr)| tr.starts_with("Rust."))?;

        let is_of_program = match t {
            Ty::Param(_) => true,
            Ty::Con(tn, _) => self.has_method(tn, name),
            _ => false,
        };

        (!is_of_program).then_some(named)
    }

    /// Has the type no trait `Heat`, in a `Heat.level x`? Then this says so.
    fn lacks_trait(&mut self, t: &Ty, name: &str, span: &Span) -> bool {
        let Some((_, tr)) = name.split_once('#').filter(|(_, tr)| self.traits.contains_key(*tr)) else { return false };
        let lacks_it = self.implements(t, tr) == Some(false);

        if lacks_it {
            self.impl_error(t, tr, span, None);
        }

        lacks_it
    }

    /// `t.name` for a trait of the library, also if the program has one with a `name` too.
    pub(super) fn library_member(&mut self, t: &Ty, name: &str, span: &Span) -> Ty {
        let shared = self.shared_names.take();
        let found = self.member(t, name, span);
        self.shared_names = shared;
        found
    }

    /// The name of the method that a `t.name` means, if one of a trait has a name of its own.
    /// A method of the type itself comes before those of traits.
    fn meant_method(&mut self, t: &Ty, name: &str, span: &Span) -> Option<String> {
        let usual = Some(name.to_string());
        let Some(shared) = self.shared_names else { return usual };

        if !shared.iter().any(|own| is_version_of(own, name)) {
            return usual;
        }

        let mut found: Vec<(String, String)> = Vec::new();
        let traits = match t {
            Ty::Param(p) => self.with_supers(&self.params[*p as usize].bounds),
            Ty::Con(tn, _) if !tn.starts_with("Rust.") => {
                let has_field = self.structs.get(tn).is_some_and(|s| s.fields.iter().any(|(f, _)| f == name));

                if has_field || methods_of_built_in(tn).any(|m| m == name) {
                    return usual;
                }

                for (method, id) in self.methods.get(tn).into_iter().flatten() {
                    let NodeId::Method(i) = id else { continue };

                    match &self.method_defs[*i].2 {
                        None if method == name => return usual,
                        Some(tr) if is_version_of(method, name) => found.push((tr.clone(), method.clone())),
                        _ => {}
                    }
                }

                self.impls.get(tn).cloned().unwrap_or_default()
            }
            _ => return usual,
        };

        for tr in traits {
            let vals = self.traits.get(&tr).into_iter().flat_map(|t| &t.vals);
            found.extend(vals.filter(|v| is_version_of(&v.name, name)).map(|v| (tr.clone(), v.name.clone())));
        }

        found.retain(|(tr, _)| self.sees_trait(tr, span));
        found.sort();
        found.dedup();
        let has_self = found.iter().all(|(tr, m)| self.trait_val(tr, m).is_none_or(|v| v.receiver.is_some()));

        match found.as_slice() {
            [] => usual,
            [(_, own)] => {
                if own != name {
                    self.versions.insert(span.clone(), own.clone());
                }

                Some(own.clone())
            }
            [(a, _), (b, _), ..] => {
                // A trait of the library has no `Iterator.next x`.
                let of_library = [a, b].into_iter().find(|tr| !shared.contains(&format!("{name}#{tr}")));
                let [a, b] = [a, b].map(|tr| crate::link::short_name(tr));
                let message = format!("two traits have a `{name}` for this: `{a}` and `{b}`");
                let help = match of_library {
                    _ if !has_self => {
                        format!("a function with a bound can call one of them: `let new<T: {a}> () : T = T.{name}`")
                    }
                    Some(std) => {
                        let own = if a == std { b } else { a };
                        let other = match std.as_str() {
                            "Display" => "`\"#{x}\"`".to_string(),
                            "Eq" => "`x == y`".to_string(),
                            _ => format!("a function with `<T: {std}>`"),
                        };
                        format!("`{own}.{name} x` calls the one of `{own}`, and {other} calls the one of `{std}`")
                    }
                    None => format!("say which one: `{a}.{name} x` or `{b}.{name} x`"),
                };
                self.error("type-mismatch", span, message).help = Some(help);
                None
            }
        }
    }

    /// Can the code at this place use the methods of the trait? The library sees none of a program.
    fn sees_trait(&self, tr: &str, span: &Span) -> bool {
        let files = self.trait_files.and_then(|all| all.get(tr));
        files.is_none_or(|files| files.iter().any(|file| file.contains(&span.start)))
    }

    /// The traits of two methods, if they aren't the same.
    fn other_trait(&self, a: NodeId, b: NodeId) -> Option<(&'a TraitMethod, &'a TraitMethod)> {
        let of = |id| self.trait_uses?.get(&self.node_def(id).name);
        Some((of(a)?, of(b)?)).filter(|(a, b)| a.name != b.name)
    }

    /// The trait that has this method for `t`, if only another file names it.
    fn trait_elsewhere(&mut self, t: &Ty, name: &str, span: &Span) -> Option<&'a str> {
        let all = self.trait_uses?;

        if let Ty::Con(tn, _) = t {
            let mut methods = self.methods.get(tn).into_iter().flatten().map(|m| &m.0);

            if let Some(by_use) = methods.find(|m| is_by_use(m) && is_version_of(m, name)) {
                return all.get(&format!("{tn}.{by_use}")).map(|tr| tr.name.as_str());
            }
        }

        let before = self.deferred.len();

        let found = self.trait_methods.get(name)?.clone().into_iter().find_map(|id| {
            let about = all.get(&self.node_def(id).name)?;
            let Ty::Fn(params, _) = self.node_scheme_ty(id, span) else { return None };
            let is_for_it = self.could_be(&params[0].ty, t) && !about.asks.iter().any(|tr| self.surely_lacks(t, tr));
            is_for_it.then_some(about.name.as_str())
        });

        self.deferred.truncate(before);
        found
    }

    /// Does this file name the trait of this method, and has the type what the trait asks for?
    fn is_there_for(&self, method: NodeId, t: &Ty, span: &Span) -> bool {
        let Some(about) = self.trait_uses.and_then(|all| all.get(&self.node_def(method).name)) else { return true };
        rust_types::is_named_here(about, span) && !about.asks.iter().any(|tr| self.surely_lacks(t, tr))
    }

    /// `T.name`: a function without `self` of a trait that `T` has.
    pub(super) fn of_param(&mut self, t: &Ty, name: &str, base: &Span, span: &Span) -> Ty {
        let Ty::Param(p) = t else { return Ty::Error };
        let Some(name) = self.meant_method(t, name, span) else { return Ty::Error };
        let name = &*name;
        let info = &self.params[*p as usize];
        let (pn, bounds) = (info.name.clone(), self.with_supers(&info.bounds));
        let Some(v) = bounds.iter().find_map(|b| self.trait_val(b, name)) else {
            if name == "drop" && bounds.iter().any(|b| b == "Drop") {
                return self.dropped_by_hand(span);
            }

            let hint = self.bounds_hint(&bounds, name);
            let e = self.error("missing-impl", span, format!("`{pn}` has no function `{name}`"));
            e.help = Some(if bounds.is_empty() {
                format!("`{pn}` has no bounds, so nothing is known about it: add one, as in `<{pn}: Default>`")
            } else {
                e.offer(name, Some(hint));
                return Ty::Error;
            });
            return Ty::Error;
        };
        self.asked.insert(base.clone(), t.clone());
        self.val_function(v, t, span)
    }

    /// `Type.name`: a function without `self`, a variant, or a built-in.
    pub(super) fn associated(&mut self, tn: &str, name: &str, base: &Span, span: &Span) -> Ty {
        let tn = if tn == "Self" {
            match self.self_ty.last().map(|t| self.resolve(t)) {
                Some(Ty::Con(n, args)) => {
                    self.asked.insert(base.clone(), Ty::Con(n.clone(), args));
                    n
                }
                Some(t @ Ty::Param(_)) => return self.of_param(&t, name, base, span),
                _ => return Ty::Error,
            }
        } else {
            tn.to_string()
        };

        let is_own = functions_of_built_in(&tn).any(|own| own == name);
        let meant = if is_own { Some(name.into()) } else { self.meant_method(&con(&tn), name, span) };
        let Some(name) = meant else { return Ty::Error };
        let name = &*name;

        if tn == "String" && SEARCHES.contains(&name) {
            self.searches.insert(span.clone());
        }

        let found = if tn.starts_with("Rust.") {
            let of = self.aliased.and_then(|a| a.get(base)).map(|alias| {
                let mut known: HashMap<_, _> =
                    alias.params.iter().map(|p| (p.clone(), self.fresh(Kind::Any, base))).collect();
                let usual = rust_types::without_lost_families(&alias.ty, &alias.params);
                let usual = self.conv_type(&usual, &known, base);
                let Some((params, open)) = &alias.open else { return usual };

                for p in params {
                    known.entry(p.clone()).or_insert_with(|| self.fresh(Kind::Any, base));
                }

                let open = self.conv_type(&rust_types::without_lost_families(open, params), &known, base);
                self.usual.push((open.clone(), usual, base.clone()));
                open
            });
            let is_guess = self.aliased.and_then(|a| a.get(base)).is_some_and(|alias| alias.is_guess);
            let of = of.filter(|of| !is_guess || self.says_which(&tn, name, of, span));
            let found = self.rust_method(name, of.as_ref(), &tn, span);

            if let (Some(_), Some(of)) = (&found, of) {
                self.asked.insert(base.clone(), of);
            }

            found
        } else {
            let id = self.methods.get(&tn).and_then(|ms| ms.iter().find(|(m, _)| m == name)).map(|(_, id)| *id);
            id.map(|id| (id, self.node_scheme_ty(id, span)))
        };

        if let Some((id, ft)) = found {
            self.private_method(&tn, id, name, span);
            let def = self.node_def(id);

            if def.params.is_empty() && def.receiver.is_none() {
                return self.call(&ft, vec![], span);
            }

            return ft;
        }

        if self.enums.get(&tn).is_some_and(|e| e.variants.iter().any(|v| v.name == name)) {
            let t = self.fresh(Kind::Any, span);
            let et = {
                let n = self.enums[&tn].params.len();
                let args = (0..n).map(|_| self.fresh(Kind::Any, span)).collect();
                Ty::Con(tn.clone(), args)
            };
            self.expect(&t, &et, span);
            return match self.variant_payload(name, &t, span) {
                Some((p, _)) if p.is_empty() => t,
                Some((p, _)) => fn_ty(p, t),
                None => Ty::Error,
            };
        }

        // One that the `impl` leaves to the trait.
        for tr in self.impls.get(&tn).cloned().unwrap_or_default() {
            if let Some(v) = self.trait_val(&tr, name) {
                let args = (0..self.arity(&tn)).map(|_| self.fresh(Kind::Any, span)).collect();
                return self.val_function(v, &Ty::Con(tn, args), span);
            }
        }

        if let Some(t) = self.lanes_function(&tn, name, span) {
            return t;
        }

        let is_hidden = tn == "Intrinsics" && !RAW_MEMORY.contains(&name) && !self.is_library(span);

        if let Some(sig) = builtin_static(&tn, name).filter(|_| !is_hidden) {
            match (tn.as_str(), name) {
                ("Intrinsics", "free") => self.need_unsafe(span, "freeing memory"),
                ("Intrinsics", "resize") => self.need_unsafe(span, "resizing memory"),
                ("Intrinsics", "c_list") => self.need_unsafe(span, "looking at memory of C"),
                _ => {}
            }

            if let Some(what) = outside::outside(&tn, name) {
                self.uses.push((span.clone(), outside::Use::Outside(what)));
            }

            let s = sig.replace("Self", &tn);
            let t = self.sig(&s, span);

            match (&t, tn.as_str(), name) {
                (Ty::Fn(ps, _), "Atomic", _) => self.need(&ps[0].ty, ATOMIC, span),
                (Ty::Fn(ps, result), "Task", _) => {
                    let Ty::Fn(given, body) = &ps[0].ty else { unreachable!() };
                    let (Ty::Con(_, error), Ty::Con(..)) = (&given[0].ty, &**result) else { unreachable!() };
                    let (result, error) = ((**body).clone(), error[0].clone());
                    self.deferred.push(Deferred::Scope { result, error, span: span.clone() });
                }
                (Ty::Fn(ps, _), "String", "from") => self.need(&ps[0].ty, "Display", span),
                (Ty::Fn(ps, _), _, "from" | "try_from" | "truncate_from") => {
                    let (span, to, name) = (span.clone(), tn.clone(), name.to_string());
                    self.conversions.push(Conversion { span, to, name, from: ps[0].ty.clone(), is_inside: false });
                }
                _ => {}
            }

            return t;
        }

        if let Some(t) = self.method_of_type(&tn, name, span) {
            return t;
        }

        if name == "drop" && self.has_destructor(&tn) {
            return self.dropped_by_hand(span);
        }

        match self.refused.and_then(|r| r.get(&format!("{tn}.{name}"))) {
            Some(why) => self.error("unsupported", span, format!("`{tn}.{name}` can't be used yet: {why}")),
            None => {
                let hint = if name == "default" && self.structs.contains_key(&tn) {
                    Some(Hint::words(format!("derive it: `struct {tn} deriving Default`")))
                } else {
                    self.function_hint(&tn, name)
                };

                let near = hint.as_ref().and_then(|h| h.name.clone());
                let misspelt = self.misspelt(&Ty::Con(tn.clone(), vec![]), name, false);
                let misspelt = misspelt.filter(|_| hint.is_none() || near.is_some());
                let is_own = hint.is_none() && self.structs.contains_key(&tn);
                let has = if is_own { self.what_it_has(&tn, span, false) } else { None };
                let variants = self.variants_of(&Ty::Con(tn.clone(), vec![]), span);
                let variants = variants.filter(|_| name.starts_with(char::is_uppercase));
                let (message, has) = match variants {
                    Some((of, all)) => (format!("`{of}` has no variant `{name}`"), Some(format!("it has {all}"))),
                    None => (format!("`{tn}.{name}` isn't defined"), has),
                };
                let e = self.error("unknown-name", span, message);
                e.help = has;
                e.offer(name, hint);
                e.misspelt = misspelt;

                if (tn.as_str(), name) == ("Io", "lines") {
                    e.fix = Fix::replace(Applies::Machine, span.clone(), "Io.read_all.lines");
                }

                return self.as_if(near, |c, near| c.associated(&tn, near, base, span));
            }
        };

        Ty::Error
    }

    fn indexes_text(&self, n: &str) -> bool {
        self.methods
            .get(n)
            .into_iter()
            .flatten()
            .any(|(m, id)| m == "index_text" && self.is_library(&self.node_def(*id).span))
    }

    pub(super) fn index_type(&mut self, b: &Ty, idx: &Ty, span: &Span) -> Ty {
        // A library collection can supply a checked place for each key.
        if let Ty::Con(n, _) = b {
            if self.indexes_text(n) {
                self.expect(&con("usize"), idx, span);
                return con("String");
            }

            if let Some(&(_, id)) = self.methods.get(n).and_then(|ms| ms.iter().find(|m| m.0 == "index_place")) {
                if self.is_library(&self.node_def(id).span) {
                    let Ty::Fn(ps, ret) = self.node_scheme_ty(id, span) else { return Ty::Error };
                    self.expect(&ps[0].ty, b, span);
                    self.expect(&ps[1].ty, idx, span);
                    let Ty::Con(_, items) = self.resolve(&ret) else { return Ty::Error };
                    return items[0].clone();
                }
            }
        }

        match b {
            Ty::Con(n, args) if n == "Vector" => {
                if let Ty::Con(r, ra) = self.resolve(idx) {
                    if r == "Range" {
                        self.expect(&con("usize"), &ra[0], span);
                        return b.clone();
                    }
                }

                self.expect(&con("usize"), idx, span);
                args[0].clone()
            }
            Ty::Con(n, _) if lanes(n).is_some_and(|(of, _)| of != "bool") => {
                self.expect(&con("usize"), idx, span);
                con(lanes(n).expect("a SIMD type").0)
            }
            Ty::Con(n, _) if self.has_entries(n) => {
                let _ = self.unify(idx, &Ty::Error, span);
                self.no_entry(span);
                Ty::Error
            }
            Ty::Error => {
                let _ = self.unify(idx, &Ty::Error, span);
                Ty::Error
            }
            other if self.is_rust(other) => {
                let one = matches!(self.resolve(idx), Ty::Var(v) if self.vars[v as usize].kind != Kind::Any);

                if one {
                    self.expect(&con("usize"), idx, span);
                }

                let given = [other.clone(), idx.clone()];

                if self.rust_impls(INDEX, &given, None, span).is_empty() {
                    if let Some(target) = self.rust_target(other, span) {
                        let target = self.resolve(&target);
                        return self.index_type(&target, idx, span);
                    }
                }

                self.rust_operator(INDEX, &given, span)
            }
            other => {
                let _ = self.unify(idx, &Ty::Error, span);
                let s = self.show(other);
                let has = |name| matches!(other, Ty::Con(n, _) if self.has_method(n, name));

                let help = match () {
                    _ if *other == con("String") && matches!(idx, Ty::Con(n, _) if n == "Range") => {
                        Some("`.get (a..b)` gives a part of it as an Option, counted in bytes")
                    }
                    _ if *other == con("String") => {
                        Some("use `s.chars.get 0` for a character, or `s.bytes.get 0` for a byte")
                    }
                    _ if has("get") => Some("write `.get key`, which returns an Option"),
                    _ if has("value") => Some("write `.value[…]`: `value` is what it holds"),
                    _ => None,
                };

                let inside = self.uncalled(other).or_else(|| self.taken_out(other).map(|held| held.0));
                let e = self.error("type-mismatch", span, format!("a `{s}` can't be indexed"));
                e.help = help.map(Into::into).or(inside);
                Ty::Error
            }
        }
    }

    /// The error for an `m[k]` that doesn't put anything there.
    pub(super) fn no_entry(&mut self, span: &Span) {
        let help = match self.changed_entries.get(span) {
            Some(Some(name)) if takes_out(name) => {
                format!("only what adds something starts a new entry: write `if let Some x = m.get_mut k then …`, and `x.{name}` there")
            }
            Some(_) => "write `if let Some x = m.get_mut k then …`, and change `x`: the key may be missing".into(),
            None => "write `m.get k`, which returns an Option, because the key may be missing".into(),
        };
        self.error("type-mismatch", span, "reading `m[k]` isn't allowed").help = Some(help);
    }

    pub(super) fn is_library(&self, span: &Span) -> bool {
        self.library.iter().any(|part| part.contains(&span.start))
    }

    /// What only the library may ask of a built-in type: `std/core/string.nz`
    /// of a Vector, and an iterator over a Set of a Map.
    fn core_method(&self, key: &str, name: &str, span: &Span) -> Option<&'static str> {
        if !self.is_library(span) {
            return None;
        }

        match (key, name) {
            ("Map", "entry_from") => return Some("Map<K, V> -> usize -> (usize, K, V)?"),
            ("Map", "change") => return Some("Map<K, V> -> K -> (V? -> V) -> ()"),
            _ => {}
        }

        let in_string = matches!(self.self_ty.last(), Some(Ty::Con(of, _)) if of == crate::link::CORE_STRING);

        if !in_string || key != "Vector" {
            return None;
        }

        Some(match name {
            "capacity" => "Vector<T> -> usize",
            "grow" => "Vector<u8> -> usize -> ()",
            "append" => "Vector<T> -> Vector<T> -> usize -> usize -> ()",
            "append_own" => "Vector<T> -> usize -> ()",
            "fill_next" => "Vector<T> -> T -> ()",
            "forget_items" => "Vector<T> -> ()",
            "shorten" => "Vector<T> -> usize -> ()",
            _ => return None,
        })
    }

    /// The guard of a lock has no `Clone`, so its `.clone` copies what it leads to, as in Rust.
    fn copied_behind(&mut self, t: &Ty, span: &Span) -> Option<Ty> {
        let mut t = t.clone();

        for steps in 0..8 {
            if !self.is_rust(&t) || self.implements(&t, "Clone") != Some(false) {
                return Some(t).filter(|_| steps > 0);
            }

            t = self.rust_target(&t, span)?;
            t = self.resolve(&t);
        }

        None
    }

    /// What `Deref` makes of a Rust value, if that has this field or method.
    fn behind(&mut self, t: &Ty, name: &str, span: &Span) -> Option<Ty> {
        let target = self.rust_target(t, span)?;

        let is_there = match &target {
            Ty::Con(n, _) if n.starts_with("Rust.") => {
                self.has_method(n, name) || self.structs.get(n).is_some_and(|s| s.fields.iter().any(|f| f.0 == name))
            }
            _ => true,
        };

        is_there.then_some(target)
    }
    /// `lock.read` on an `Arc<RwLock<T>>`: Rust also has a `read` for an `Arc<File>`. That one
    /// changes the `Arc`, and the one behind it only looks.
    fn is_meant_behind(&mut self, t: &Ty, name: &str, span: &Span) -> bool {
        let Ty::Con(tn, _) = t else { return false };

        self.takes_self(tn, name, Receiver::RefMut, span)
            && match self.rust_target(t, span).map(|t| self.resolve(&t)) {
                Some(Ty::Con(behind, _)) => self.takes_self(&behind, name, Receiver::Ref, span),
                _ => false,
            }
    }
    fn takes_self(&self, tn: &str, name: &str, how: Receiver, span: &Span) -> bool {
        self.versions_here(tn, name, span).into_iter().any(|id| self.node_def(id).receiver.as_ref() == Some(&how))
    }
    /// Can this method be called on a value?
    pub(super) fn has_self(&self, tn: &str, name: &str, span: &Span) -> bool {
        self.versions_here(tn, name, span).into_iter().any(|id| self.node_def(id).receiver.is_some())
    }

    pub(super) fn has_method(&self, tn: &str, name: &str) -> bool {
        self.methods.get(tn).is_some_and(|ms| ms.iter().any(|(m, _)| m == name))
    }

    /// `for x in team` goes over what `team.iter` gives, which can have an
    /// `iter` too.
    fn elem_of_iter(&mut self, c: &Ty, span: &Span) -> Ty {
        let mut seen = vec![c.clone()];

        loop {
            let items = self.library_member(seen.last().unwrap(), "iter", span);
            let items = self.resolve(&items);

            match &items {
                Ty::Var(_) => {
                    let elem = self.fresh(Kind::Any, span);
                    self.deferred.push(Deferred::Iter {
                        coll: items,
                        elem: elem.clone(),
                        is_moved: false,
                        span: span.clone(),
                    });
                    return elem;
                }
                Ty::Con(n, _) if !self.has_method(n, "next") && self.has_method(n, "iter") => {
                    if seen.contains(&items) {
                        let (of, items) = (self.show(c), self.show(&items));
                        let e = self.error("type-mismatch", span, format!("a `{of}` can't be looped over"));
                        e.help = Some(format!("its `iter` gives a `{items}` again, and never an `Iterator`"));
                        return Ty::Error;
                    }

                    seen.push(items);
                }
                _ => return self.elem_type(&items, span),
            }
        }
    }

    /// What the `next` of an iterator gives. That of a `Stream` is for an `await`.
    fn item_of_next(&mut self, t: &Ty, name: &str, span: &Span) -> Option<Ty> {
        if !self.has_method(name, "next") {
            return None;
        }

        let next = self.library_member(t, "next", span);

        if self.is_future(&next) || self.is_rust(&next) {
            return None;
        }

        let item = self.fresh(Kind::Any, span);
        self.expect(&Ty::Con("Option".into(), vec![item.clone()]), &next, span);
        Some(item)
    }

    pub(super) fn elem_type(&mut self, c: &Ty, span: &Span) -> Ty {
        match c {
            Ty::Con(n, args) if matches!(n.as_str(), "Vector" | "Range" | LAZY) => args[0].clone(),
            Ty::Con(n, args) if n == "Map" => Ty::Tuple(vec![args[0].clone(), args[1].clone()]),
            Ty::Con(n, _) if n == "String" => {
                let e = self.error("type-mismatch", span, super::habits::NO_LOOP_OVER_TEXT);
                e.help = Some("loop over `.chars`, `.bytes`, `.lines` or `.words`".into());
                Ty::Error
            }
            Ty::Con(n, _)
                if !self.has_method(n, "next") && (self.has_method(n, ITEM) || self.has_method(n, LENT_ITEM)) =>
            {
                let key = if self.has_method(n, ITEM) { ITEM } else { LENT_ITEM };
                self.library_member(c, key, span)
            }
            Ty::Con(n, _) if self.has_method(n, "next") => self.item_of_next(c, n, span).unwrap_or_else(|| {
                let message = format!("a `{}` can't be looped over", self.show(c));
                let help = "each item has to be awaited: write `while true`, and in it `let Some x = await items.next \
                            else break`";
                self.error("type-mismatch", span, message).help = Some(help.into());
                Ty::Error
            }),
            Ty::Con(n, _) if self.indexes_text(n) => con("String"),
            Ty::Con(n, _) if self.has_method(n, "iter") => self.elem_of_iter(c, span),
            Ty::Param(p) if self.with_supers(&self.params[*p as usize].bounds).iter().any(|b| b == "Iterator") => {
                self.item_of(c, "Item", span)
            }
            Ty::Error => Ty::Error,
            other => {
                if let Some(target) = self.rust_target(other, span) {
                    let target = self.resolve(&target);
                    return self.elem_type(&target, span);
                }

                let s = self.show(other);
                let is_own =
                    matches!(other, Ty::Con(n, _) if self.structs.contains_key(n) || self.enums.contains_key(n));
                let own = is_own.then(|| format!("give `{s}` a method `iter &self` that returns an `Iterator`"));
                let help = self.uncalled(other).or_else(|| self.taken_out(other).map(|held| held.0));
                let e = self.error("type-mismatch", span, format!("a `{s}` can't be looped over"));
                e.help = help.or(own);
                Ty::Error
            }
        }
    }
}

/// The methods of a String that look for a text or a character.
const SEARCHES: &[&str] = &[
    "contains",
    "starts_with",
    "ends_with",
    "find",
    "find_from",
    "rfind",
    "split",
    "split_once",
    "rsplit_once",
    "strip_prefix",
    "strip_suffix",
];

/// Every name that `builtin_method` or `builtin_static` knows, without those of
/// `Intrinsics`, which only the library uses.
const BUILT_IN: &str = "len is_empty lower upper trim trim_start trim_end clone share lines words chars bytes parse parse_base push_str push clear \
    contains starts_with ends_with split replace repeat find find_from get count pop first last iter collect sum product max min \
    reverse reversed sort enumerate insert remove map filter filter_map flat_map flatten chain inspect scan reduce unzip take_while skip_while chunks windows chunk_by step_by \
    fold any all join zip sort_by sort_with par_sort par_sort_by par_sort_with swap split_off \
    extend take skip read write drop_in_place add copy_from as_const is_null spawn spawn_isolated load store \
    fetch_add fetch_sub keys values contains_key abs pow mul_add sqrt floor ceil round trunc fract clamp ieee_eq total_cmp is_digit \
    is_alphabetic is_alphanumeric is_whitespace is_uppercase is_lowercase is_punctuation to_digit is_some is_none unwrap expect \
    unwrap_or unwrap_or_else is_ok is_err map_err new default from filled with_capacity from_utf8 cores scope \
    read_line read_all write_bytes null_mut null from_mut from_ref truncate_from try_from MAX MIN INFINITY PI get_mut last_mut \
    isqrt sin cos tan asin acos atan atan2 exp ln log2 log10 is_nan is_infinite is_finite count_ones leading_zeros trailing_zeros \
    rotate_left rotate_right div_ceil is_power_of_two next_power_of_two to_le_bytes to_be_bytes from_le_bytes from_be_bytes \
    checked_add checked_sub checked_mul saturating_add saturating_sub saturating_mul";

/// The names and signatures of what a built-in type has: its methods, or what
/// comes after its own name.
pub fn builtin_members(tn: &str, is_static: bool) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
    BUILT_IN.split_whitespace().filter_map(move |name| {
        let sig = if is_static { builtin_static(tn, name) } else { builtin_method(builtin_key(tn), name) };
        Some((name, sig?))
    })
}

pub fn builtin_signature(tn: &str, name: &str, is_static: bool) -> Option<&'static str> {
    if is_static {
        builtin_static(tn, name).or_else(|| builtin_method(builtin_key(tn), name))
    } else {
        builtin_method(builtin_key(tn), name)
    }
}

pub(super) fn builtin_key(tn: &str) -> &str {
    match tn {
        // `div_ceil` and the powers of two are for these alone, for now.
        "u8" | "u16" | "u32" | "u64" | "usize" => "uint",
        t if INTS.contains(&t) => "int",
        t if FLOATS.contains(&t) => "float",
        "Range" => "Vector",
        other => other,
    }
}

/// Signatures of the standard library stand-ins (`builtins.rs`); the
/// receiver is the first parameter.
pub(super) fn builtin_method(key: &str, name: &str) -> Option<&'static str> {
    Some(match (key, name) {
        ("String", "len") => "String -> usize",
        ("String", "is_empty") => "String -> bool",
        ("String", "lower" | "upper" | "clone" | "share") => "String -> String",
        ("String", "trim" | "trim_start" | "trim_end") => "String -> &String",
        ("String", "lines" | "words") => "String -> Vector<&String>",
        ("String", "chars") => "String -> Vector<char>",
        ("String", "bytes") => "String -> &Vector<u8>",
        ("String", "parse") => "String -> Result<N, String>",
        ("String", "push_str") => "String -> String -> ()",
        ("String", "push") => "String -> char -> ()",
        ("String", "pop") => "String -> char?",
        ("String", "insert") => "String -> usize -> char -> ()",
        ("String", "remove") => "String -> usize -> char",
        ("String", "clear") => "String -> ()",
        ("String", "contains" | "starts_with" | "ends_with") => "String -> String -> bool",
        ("String", "split") => "String -> String -> Vector<&String>",
        ("String", "replace") => "String -> String -> String -> String",
        ("String", "repeat") => "String -> usize -> String",
        ("String", "find") => "String -> String -> usize?",
        ("String", "find_from") => "String -> usize -> String -> usize?",
        ("String", "parse_base") => "String -> u32 -> Result<N, String>",
        ("String", "get") => "String -> Range<usize> -> &String?",
        ("Vector", "len" | "count") => "Vector<T> -> usize",
        ("Vector", "is_empty") => "Vector<T> -> bool",
        ("Vector", "pop" | "first" | "last" | "last_mut") => "Vector<T> -> T?",
        ("Vector", "clone" | "share" | "iter" | "collect" | "reversed") => "Vector<T> -> Vector<T>",
        ("Vector", "sum" | "product") => "Vector<T> -> T",
        ("Vector", "max" | "min") => "Vector<T> -> T?",
        ("Vector", "reverse" | "sort" | "par_sort") => "Vector<T> -> ()",
        ("Vector", "enumerate") => "Vector<T> -> Vector<(usize, T)>",
        ("Vector", "push") => "Vector<T> -> T -> ()",
        ("Vector", "get") => "Vector<T> -> usize -> T?",
        ("Vector", "contains") => "Vector<T> -> T -> bool",
        ("Vector", "insert") => "Vector<T> -> usize -> T -> ()",
        ("Vector", "remove") => "Vector<T> -> usize -> T",
        ("Vector", "map") => "Vector<T> -> (T -> U) -> Vector<U>",
        ("Vector", "filter") => "Vector<T> -> (T -> bool) -> Vector<T>",
        ("Vector", "fold") => "Vector<T> -> A -> (A -> T -> A) -> A",
        ("Vector", "any" | "all") => "Vector<T> -> (T -> bool) -> bool",
        ("Vector", "find") => "Vector<T> -> (T -> bool) -> T?",
        ("Vector", "join") => "Vector<T> -> String -> String",
        ("Vector", "zip") => "Vector<T> -> Vector<U> -> Vector<(T, U)>",
        ("Vector", "sort_by" | "par_sort_by") => "Vector<T> -> (T -> K) -> ()",
        ("Vector", "sort_with" | "par_sort_with") => "Vector<T> -> (T -> T -> i32) -> ()",
        ("Vector", "swap") => "Vector<T> -> usize -> usize -> ()",
        ("Vector", "split_off") => "Vector<T> -> usize -> Vector<T>",
        ("Vector", "extend") => "Vector<T> -> Vector<T> -> ()",
        ("Vector", "take" | "skip" | "step_by") => "Vector<T> -> usize -> Vector<T>",
        ("Vector", "take_while" | "skip_while") => "Vector<T> -> (T -> bool) -> Vector<T>",
        ("Vector", "filter_map") => "Vector<T> -> (T -> U?) -> Vector<U>",
        ("Vector", "flat_map") => "Vector<T> -> (T -> Vector<U>) -> Vector<U>",
        // For Options it is another one: see `known_method`.
        ("Vector", "flatten") => "Vector<Vector<U>> -> Vector<U>",
        ("Vector", "chain") => "Vector<T> -> Vector<T> -> Vector<T>",
        ("Vector", "inspect") => "Vector<T> -> (T -> ()) -> Vector<T>",
        ("Vector", "scan") => "Vector<T> -> A -> (A -> T -> (A, U)) -> Vector<U>",
        ("Vector", "reduce") => "Vector<T> -> (T -> T -> T) -> T?",
        ("Vector", "unzip") => "Vector<(A, B)> -> (Vector<A>, Vector<B>)",
        ("Vector", "chunks" | "windows") => "Vector<T> -> usize -> Vector<Vector<T>>",
        ("Vector", "chunk_by") => "Vector<T> -> (T -> T -> bool) -> Vector<Vector<T>>",
        ("MutPtr", "read") => "MutPtr<T> -> T",
        ("MutPtr", "write") => "MutPtr<T> -> T -> ()",
        ("MutPtr", "drop_in_place") => "MutPtr<T> -> ()",
        ("MutPtr", "add") => "MutPtr<T> -> usize -> MutPtr<T>",
        ("MutPtr", "copy_from") => "MutPtr<T> -> MutPtr<T> -> usize -> ()",
        ("MutPtr", "as_const") => "MutPtr<T> -> ConstPtr<T>",
        ("MutPtr", "is_null") => "MutPtr<T> -> bool",
        ("ConstPtr", "read") => "ConstPtr<T> -> T",
        ("ConstPtr", "add") => "ConstPtr<T> -> usize -> ConstPtr<T>",
        ("ConstPtr", "is_null") => "ConstPtr<T> -> bool",
        ("Tasks", "spawn" | "spawn_isolated") => "Tasks<E> -> async T -> ()",
        ("Atomic", "load") => "Atomic<T> -> Ordering -> T",
        ("Atomic", "store") => "Atomic<T> -> T -> Ordering -> ()",
        ("Atomic", "swap") => "Atomic<T> -> T -> Ordering -> T",
        ("Atomic", "fetch_add" | "fetch_sub") => "Atomic<N> -> N -> Ordering -> N",
        ("Map", "len") => "Map<K, V> -> usize",
        ("Map", "is_empty") => "Map<K, V> -> bool",
        ("Map", "keys") => "Map<K, V> -> Vector<K>",
        ("Map", "values") => "Map<K, V> -> Vector<V>",
        ("Map", "clone" | "share") => "Map<K, V> -> Map<K, V>",
        ("Map", "get" | "get_mut" | "remove") => "Map<K, V> -> K -> V?",
        ("Map", "insert") => "Map<K, V> -> K -> V -> V?",
        ("Map", "contains_key") => "Map<K, V> -> K -> bool",
        ("int" | "uint", "abs" | "isqrt") => "N -> N",
        ("int" | "uint", "pow") => "N -> u32 -> N",
        ("int" | "uint", "min" | "max") => "N -> N -> N",
        ("int" | "uint", "clamp") => "N -> N -> N -> N",
        ("int" | "uint", "checked_add" | "checked_sub" | "checked_mul") => "N -> N -> N?",
        ("int" | "uint", "saturating_add" | "saturating_sub" | "saturating_mul") => "N -> N -> N",
        ("int" | "uint", "count_ones" | "leading_zeros" | "trailing_zeros") => "N -> u32",
        ("int" | "uint", "rotate_left" | "rotate_right") => "N -> u32 -> N",
        ("int" | "uint", "to_le_bytes" | "to_be_bytes") => "N -> Vector<u8>",
        ("uint", "div_ceil") => "N -> N -> N",
        ("uint", "is_power_of_two") => "N -> bool",
        ("uint", "next_power_of_two") => "N -> N",
        ("float", "sqrt" | "abs" | "floor" | "ceil" | "round" | "trunc" | "fract") => "N -> N",
        ("float", "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "exp" | "ln" | "log2" | "log10") => "N -> N",
        ("float", "is_nan" | "is_infinite" | "is_finite") => "N -> bool",
        ("float", "ieee_eq") => "N -> N -> bool",
        ("float", "min" | "max" | "pow" | "atan2") => "N -> N -> N",
        ("float", "clamp") => "N -> N -> N -> N",
        ("float", "mul_add") => "N -> N -> N -> N",
        ("float", "total_cmp") => "N -> N -> i32",
        (
            "char",
            "is_digit" | "is_alphabetic" | "is_alphanumeric" | "is_whitespace" | "is_uppercase" | "is_lowercase"
            | "is_punctuation",
        ) => "char -> bool",
        ("char", "to_digit") => "char -> u32?",
        ("char", "lower" | "upper") => "char -> char",
        ("Option", "is_some" | "is_none") => "T? -> bool",
        ("Option", "unwrap") => "T? -> T",
        ("Option", "expect") => "T? -> String -> T",
        ("Option", "unwrap_or") => "T? -> T -> T",
        ("Option", "unwrap_or_else") => "T? -> (() -> T) -> T",
        ("Option", "map") => "T? -> (T -> U) -> U?",
        ("Result", "is_ok" | "is_err") => "Result<T, E> -> bool",
        ("Result", "unwrap") => "Result<T, E> -> T",
        ("Result", "expect") => "Result<T, E> -> String -> T",
        ("Result", "unwrap_or") => "Result<T, E> -> T -> T",
        ("Result", "unwrap_or_else") => "Result<T, E> -> (E -> T) -> T",
        ("Result", "map") => "Result<T, E> -> (T -> U) -> Result<U, E>",
        ("Result", "map_err") => "Result<T, E> -> (E -> F) -> Result<T, F>",
        _ => return None,
    })
}

pub(super) fn builtin_static(tn: &str, name: &str) -> Option<&'static str> {
    Some(match (tn, name) {
        ("Vector", "new" | "default") => "Vector<T>",
        ("Vector", "from") => "Vector<T> -> Vector<T>",
        ("Vector", "filled") => "usize -> T -> Vector<T>",
        ("Vector", "with_capacity") => "usize -> Vector<T>",
        ("Map", "new" | "default") => "Map<K, V>",
        ("Option", "default") => "Option<T>",
        ("String" | "bool" | "char", "default") => "Self",
        ("Atomic", "new") => "T -> Atomic<T>",
        ("String", "new") => "String",
        ("String", "with_capacity") => "usize -> String",
        ("String", "from") => "T -> String",
        ("String", "from_utf8") => "Vector<u8> -> String?",
        ("Task", "cores") => "usize",
        ("Task", "scope") => "(Tasks<E> -> T) -> async T",
        ("Io", "read_line") => "String?",
        ("Io", "read_all") => "String",
        ("Io", "write_bytes") => "Vector<u8> -> ()",
        ("Ptr", "null_mut") => "MutPtr<T>",
        ("Ptr", "null") => "ConstPtr<T>",
        ("Ptr", "from_mut") => "T -> MutPtr<T>",
        ("Ptr", "from_ref") => "T -> ConstPtr<T>",
        ("Intrinsics", "alloc") => "usize -> MutPtr<T>",
        ("Intrinsics", "alloc_filled") => "usize -> T -> MutPtr<T>",
        ("Intrinsics", "fills_page") => "T -> usize -> bool",
        ("Intrinsics", "debug_check") => "bool -> ()",
        ("Intrinsics", "refuse") => "String -> ()",
        ("Intrinsics", "free") => "MutPtr<T> -> usize -> ()",
        ("Intrinsics", "resize") => "MutPtr<T> -> usize -> usize -> MutPtr<T>",
        ("Intrinsics", "cast") => "MutPtr<T> -> MutPtr<U>",
        ("Intrinsics", "fit") => "T -> ()",
        ("Intrinsics", "rise") => "Vector<T> -> usize -> ()",
        ("Intrinsics", "sink") => "Vector<T> -> ()",
        ("Intrinsics", "room_for") => "T -> usize -> ()",
        ("Intrinsics", "limit_of") => "T -> u128",
        ("Intrinsics", "below_limit") => "u128 -> T",
        ("Intrinsics", "entropy") => "u32",
        ("Intrinsics", "rare") => "()",
        ("Intrinsics", "test_given") => "String",
        ("Intrinsics", "test_note") => "String -> ()",
        ("Intrinsics", "test_record") => "String -> String -> ()",
        ("Intrinsics", "now") => "u64",
        ("Intrinsics", "unix_millis") => "i64",
        ("Intrinsics", "sleep") => "u64 -> async u8",
        (SELECT, "select_2") => "async A -> async B -> async (A?, B?)",
        (SELECT, "select_3") => "async A -> async B -> async C -> async (A?, B?, C?)",
        (SELECT, "select_4") => "async A -> async B -> async C -> async D -> async (A?, B?, C?, D?)",
        (SELECT, "select_5") => "async A -> async B -> async C -> async D -> async E -> async (A?, B?, C?, D?, E?)",
        (SELECT, "select_6") => {
            "async A -> async B -> async C -> async D -> async E -> async F -> async (A?, B?, C?, D?, E?, F?)"
        }
        (SELECT, "select_7") => {
            "async A -> async B -> async C -> async D -> async E -> async F -> async G \
             -> async (A?, B?, C?, D?, E?, F?, G?)"
        }
        (SELECT, "select_8") => {
            "async A -> async B -> async C -> async D -> async E -> async F -> async G -> async H \
             -> async (A?, B?, C?, D?, E?, F?, G?, H?)"
        }
        ("Intrinsics", "turn") => "async u8",
        ("Intrinsics", "waiters_new") => "MutPtr<u8>",
        ("Intrinsics", "waiters_wait") => "MutPtr<u8> -> async u8",
        ("Intrinsics", "waiters_wake") => "MutPtr<u8> -> bool -> ()",
        ("Intrinsics", "waiters_free") => "MutPtr<u8> -> ()",
        ("Intrinsics", "core_waiter") => "usize",
        ("Intrinsics", "core_wait") => "usize -> async u8",
        ("Intrinsics", "core_wake" | "core_forget") => "usize -> ()",
        ("Intrinsics", "net_listen") => "String -> usize",
        ("Intrinsics", "net_listener_address") => "usize -> String",
        ("Intrinsics", "net_stop_listening") => "usize -> ()",
        ("Intrinsics", "lock_new") => "usize",
        ("Intrinsics", "lock_take" | "lock_give_back" | "lock_free") => "usize -> ()",
        ("Intrinsics", "net_connect") => "String -> async MutPtr<u8>",
        ("Intrinsics", "net_accept") => "usize -> async MutPtr<u8>",
        ("Intrinsics", "net_read" | "net_write" | "net_send" | "net_receive") => {
            "MutPtr<u8> -> Vector<u8> -> async bool"
        }
        ("Intrinsics", "net_write_text" | "net_connect_to") => "MutPtr<u8> -> String -> async bool",
        ("Intrinsics", "net_bind") => "String -> MutPtr<u8>",
        ("Intrinsics", "net_send_to") => "MutPtr<u8> -> Vector<u8> -> String -> async bool",
        ("Intrinsics", "net_receive_from") => "MutPtr<u8> -> Vector<u8> -> async String",
        ("Intrinsics", "net_finish") => "MutPtr<u8> -> bool",
        ("Intrinsics", "net_address" | "net_peer") => "MutPtr<u8> -> String",
        ("Intrinsics", "net_close") => "MutPtr<u8> -> ()",
        ("Intrinsics", "net_problem") => "u8",
        ("Intrinsics", "net_message") => "String",
        ("Intrinsics", "fs_read" | "fs_canonicalize") => "String -> Result<String, Io.Error>",
        ("Intrinsics", "fs_write" | "fs_append" | "fs_rename" | "fs_copy") => {
            "String -> String -> Result<(), Io.Error>"
        }
        ("Intrinsics", "fs_read_bytes") => "String -> Result<Vector<u8>, Io.Error>",
        ("Intrinsics", "fs_write_bytes" | "fs_append_bytes") => "String -> Vector<u8> -> Result<(), Io.Error>",
        ("Intrinsics", "fs_open") => "String -> u64 -> u64 -> Result<MutPtr<u8>, Io.Error>",
        ("Intrinsics", "fs_create") => "String -> Result<MutPtr<u8>, Io.Error>",
        ("Intrinsics", "fs_read_part" | "fs_write_part") => "MutPtr<u8> -> String -> Result<(), Io.Error>",
        ("Intrinsics", "fs_read_byte_part" | "fs_read_byte_lines" | "fs_write_byte_part") => {
            "MutPtr<u8> -> Vector<u8> -> Result<(), Io.Error>"
        }
        ("Intrinsics", "fs_flush") => "MutPtr<u8> -> Result<(), Io.Error>",
        ("Intrinsics", "fs_close" | "fs_finish") => "MutPtr<u8> -> ()",
        ("Intrinsics", "fs_metadata") => "String -> Result<(u64, u8, bool, i64), Io.Error>",
        ("Intrinsics", "fs_kind") => "String -> u8",
        ("Intrinsics", "fs_read_dir") => "String -> Result<Vector<(String, u8)>, Io.Error>",
        ("Intrinsics", "fs_mkdir_all" | "fs_remove" | "fs_remove_all" | "env_set_current_dir") => {
            "String -> Result<(), Io.Error>"
        }
        ("Intrinsics", "env_get") => "String -> String?",
        ("Intrinsics", "env_vars") => "Vector<(String, String)>",
        ("Intrinsics", "env_current_dir") => "Result<String, Io.Error>",
        ("Intrinsics", "env_args") => "Vector<String>",
        ("Intrinsics", "io_error") => "String -> Io.Error",
        ("Intrinsics", "process_run") => {
            "String -> Vector<String> -> String -> Vector<(String, String)> -> String \
             -> Result<(i32?, i32?, String, String), Io.Error>"
        }
        ("Intrinsics", "process_run_bytes") => {
            "String -> Vector<String> -> String -> Vector<(String, String)> -> Vector<u8> \
             -> Result<(i32?, i32?, Vector<u8>, Vector<u8>), Io.Error>"
        }
        ("Intrinsics", "running_start") => {
            "String -> Vector<String> -> String -> Vector<(String, String)> -> String \
             -> Result<MutPtr<u8>, Io.Error>"
        }
        ("Intrinsics", "running_read_line") => "MutPtr<u8> -> String -> async u8",
        ("Intrinsics", "running_wait") => "MutPtr<u8> -> String -> String -> async (i32?, i32?)",
        ("Intrinsics", "running_kill") => "MutPtr<u8> -> async bool",
        ("Intrinsics", "net_asked_to_stop") => "async ()",
        ("Intrinsics", "running_close") => "MutPtr<u8> -> ()",
        ("Intrinsics", "hash") => "T -> u64 -> u64",
        ("Intrinsics", "replace") => "T -> T -> T",
        ("Intrinsics", "part_of") => "T -> usize -> usize -> &T",
        ("Intrinsics", "c_start") => "Vector<T> -> ConstPtr<T>",
        ("Intrinsics", "c_start_mut") => "Vector<T> -> MutPtr<T>",
        ("Intrinsics", "c_list") => "ConstPtr<T> -> usize -> &Vector<T>",
        ("Intrinsics", "eight_bytes") => "Vector<u8> -> usize -> u64",
        ("Intrinsics", "trailing_zeros") => "u64 -> u32",
        ("Intrinsics", "nearest") => "u64 -> usize -> f64?",
        (t, "from") if INTS.contains(&t) || FLOATS.contains(&t) || t == "char" => "A -> Self",
        (t, "truncate_from") if INTS.contains(&t) => "A -> Self",
        (t, "from_le_bytes" | "from_be_bytes") if INTS.contains(&t) => "Vector<u8> -> Self",
        (t, "try_from") if INTS.contains(&t) || t == "char" => "A -> Result<Self, String>",
        (t, "default") if INTS.contains(&t) || FLOATS.contains(&t) => "Self",
        (t, "MAX" | "MIN") if INTS.contains(&t) => "Self",
        (t, "MAX" | "MIN" | "INFINITY" | "PI") if FLOATS.contains(&t) => "Self",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names in the arms of a function here: `("Vector", "pop" | "first")`.
    fn names_in_arms(function: &str) -> Vec<&'static str> {
        let source = include_str!("members.rs");
        let start = source.find(function).unwrap();
        let body = &source[start..start + source[start..].find("\n}\n").unwrap()];
        let arms = body.split(" => ").filter(|arm| !arm.contains("\"Intrinsics\", ") && !arm.contains("(SELECT, "));
        let names = arms.filter_map(|arm| Some(arm.rsplit_once(", \"")?.1.split(')').next()?.split('"').step_by(2)));
        names.flatten().filter(|n| !n.is_empty() && !n.contains([' ', '<'])).collect()
    }

    #[test]
    fn every_built_in_name_is_listed() {
        for function in ["fn builtin_method(", "fn builtin_static("] {
            let names = names_in_arms(function);
            assert!(names.len() > 15, "{names:?}");
            let missing: Vec<_> = names.iter().filter(|n| BUILT_IN.split_whitespace().all(|b| b != **n)).collect();
            assert!(missing.is_empty(), "{function} has names that `BUILT_IN` doesn't: {missing:?}");
        }
    }
}
