//! Methods of the built-in types.

use super::calls::{is_method_step, written_fn};
use super::rust_calls::{lists_gone_through, opened, with_own_iterator};
use super::statements::{is_changed_in, owners};
use super::*;

/// The items of a step such as `.map f`, one by one: it does nothing until
/// something asks for them. `items.collect` around it makes the Vector.
pub(super) fn step(name: &'static str, xs: Vec<Expr>, item: Ty, span: &Span) -> Expr {
    collect(ex(Kind::Std(name, xs), vector(item), span))
}
pub(super) fn collect(items: Expr) -> Expr {
    let (ty, span) = (items.ty.clone(), items.span.clone());
    ex(Kind::Std("items.collect", vec![items]), ty, &span)
}
/// What `items.collect` is about to collect. Other values stay as they are.
pub(super) fn lazy(e: Expr) -> Expr {
    match e.kind {
        Kind::Std("items.collect", mut xs) => xs.remove(0),
        _ => e,
    }
}
/// Is this the Vector that the steps of a chain would make?
pub(super) fn is_chain(e: &Expr) -> bool {
    matches!(e.kind, Kind::Std("items.collect", _))
}
fn is_parts(e: &Expr) -> bool {
    matches!(&e.kind, Kind::Std("string.each_word" | "string.each_line" | "string.each_part", _))
}
fn is_lazy(e: &Expr) -> bool {
    match &e.kind {
        Kind::Std(name, _) => name.starts_with("steps."),
        kind => matches!(kind, Kind::Each(..)),
    }
}

impl<'a> Lowerer<'a> {
    /// The steps of `(&mut xs).iter` only read the items.
    fn only_read(&mut self, recv: Expr) -> Expr {
        match recv.ty {
            Ty::RefMut(_) => self.borrow(deref(recv)),
            _ => recv,
        }
    }

    /// Where the steps of `recv.lazy` start.
    pub(super) fn lazy_start(&mut self, recv: Expr, span: &Span) -> Expr {
        let of = recv.ty.strip().clone();
        let is_iterator = matches!(recv.from_rust(), Some(RustTy::Iter(_)));

        match of {
            // A name would make a Vector of these, but the chain asks the iterator itself.
            Ty::Vector(_) if is_iterator => self.as_items(recv),
            Ty::Vector(_) | Ty::Range(_) => self.only_read(recv),
            _ if self.entries_of(&of).is_some() || self.is_set(&of) => self.entries(recv, span),
            _ => self.as_items(recv),
        }
    }

    /// A lazy chain that a name keeps: its steps, and not the Vector they would make.
    pub(super) fn kept_lazy(&mut self, mut chain: Expr) -> Expr {
        // Nothing keeps the lock that such a list is behind.
        self.copy_items(&mut chain);
        let span = chain.span.clone();
        let (Ty::Vector(t) | Ty::Range(t)) = chain.ty.strip().clone() else { return self.take(chain) };
        let (items, item) = self.items(chain, &t);
        ex(Kind::Std("lazy.kept", vec![items]), Ty::Lazy(bx(item)), &span)
    }

    /// The type of the chain that an argument is. Only its steps say if the items are borrowed.
    pub(super) fn chain_type(&mut self, a: &Arg<'a>) -> Ty {
        let e = match a {
            Arg::Ast(e) => *e,
            Arg::Core(x) => return self.kept_lazy(x.clone()).ty,
        };

        if let Some(t) = self.cx.chains.get(&(e as *const _)) {
            return t.clone();
        }

        let found = self.tried(|l| {
            let x = l.expr(e, None);
            Some(l.kept_lazy(x).ty)
        });
        let t = found.unwrap_or_else(|| self.type_of(e));
        self.cx.chains.insert(e, t.clone());
        t
    }

    /// The items of such a chain, which is used up. Other values stay as they are.
    pub(super) fn used_lazy(&mut self, x: Expr) -> Expr {
        if !matches!(x.ty.strip(), Ty::Lazy(_)) {
            return x;
        }

        let of = x.ty.strip().clone();
        let Ty::Lazy(item) = &of else { unreachable!() };
        let span = x.span.clone();
        let chain = self.own_as(x, &of);
        step("steps.of_lazy", vec![chain], (**item).clone(), &span)
    }

    /// A method the Rust stand-ins provide. `ty` is the result type the
    /// checker found.
    pub(super) fn std_method(&mut self, recv: Expr, name: &str, args: Args<'a>, ty: Ty, span: &Span) -> Expr {
        let base = recv.ty.strip().clone();
        let a = |i: usize| args[i].1.clone();
        let usize_ = Ty::Int("usize");
        let std = |n: &'static str, xs: Vec<Expr>, ty: Ty| ex(Kind::Std(n, xs), ty, span);

        if matches!(name, "clone" | "share") {
            // A `T` that is a borrow: its copy borrows the same value.
            if matches!(ty, Ty::Ref(_)) {
                return self.own_as(recv, &ty);
            }

            let is_library = self.library.iter().any(|part| part.contains(&span.start));
            let single = if is_library { None } else { self.single_in(&base, &mut HashSet::new()) };

            if matches!(&base, Ty::Named(n, _) if is_dyn(n)) {
                let e = self.error("missing-impl", span, format!("a `{base}` can't be copied"));
                e.help = Some("it can be a value of any type: borrow it with `&`".into());
            } else if matches!(base, Ty::Fn(..)) || !self.cloneable(&base, &mut HashSet::new()) {
                let e = self.error("missing-impl", span, "this can't be copied");
                e.help = Some("it holds a `&mut`, a future, a function, or a Rust value without `Clone`".into());
            } else if let Some(single) = single {
                let message = format!("a `{single}` can't be copied: it has an `impl Drop` and no `impl Clone`");
                let e = self.error("missing-impl", span, message);
                e.help = Some(format!("borrow it with `&`, or say how to copy it, with an `impl Clone for {single}`"));
            }

            self.check_clone(&recv, span);

            if let Some(copy) = self.copy_in_rust(&recv) {
                return copy;
            }

            let r = self.borrow(recv);
            return std("clone", vec![r], base);
        }

        if name == "cmp" {
            let other = self.lent_arg(&a(0), &base.clone().by_ref());
            return std("cmp", vec![self.borrow(recv), other], ty);
        }

        match &base {
            Ty::Str => {
                // `r` reads, `m` changes, `c` is a char, `n` a usize, `b` a base, `p` a part.
                let modes = match name {
                    "len" | "is_empty" | "trim" | "trim_start" | "trim_end" | "lines" | "words" | "chars" | "bytes" => {
                        "r"
                    }
                    "lower" | "upper" | "parse" => "r",
                    "push_str" => "mr",
                    "push" => "mc",
                    "insert" => "mnc",
                    "remove" => "mn",
                    "pop" | "clear" => "m",
                    "contains" | "starts_with" | "ends_with" | "split" | "find" => "rr",
                    "replace" => "rrr",
                    "repeat" => "rn",
                    "find_from" => "rnr",
                    "parse_base" => "rb",
                    "get" => "rp",
                    _ => return self.no_std(name, span),
                };

                let mut xs = vec![if modes.starts_with('m') { self.borrow_mut(recv) } else { self.borrow(recv) }];

                for (i, m) in modes[1..].chars().enumerate() {
                    let t = match m {
                        'c' => Ty::Char,
                        'n' => usize_.clone(),
                        'b' => Ty::Int("u32"),
                        'p' => Ty::Range(bx(usize_.clone())),
                        _ => Ty::Str.by_ref(),
                    };

                    xs.push(if m == 'r' { self.lent_arg(&a(i), &t) } else { self.arg_as(&a(i), &t) });
                }

                match name {
                    "lower" => std("string.lower", xs, ty),
                    "upper" => std("string.upper", xs, ty),
                    "parse" => match &ty {
                        Ty::Result(to, _) if matches!(**to, Ty::Named(..)) => self.rust_parse(xs.remove(0), to, span),
                        _ => std("string.parse", xs, ty),
                    },
                    "parse_base" => std("string.parse_base", xs, ty),
                    "find_from" => self.core_string("search_from", xs, ty, span),
                    "bytes" | "trim" | "trim_start" | "trim_end" => self.core_string(name, xs, ty.by_ref(), span),
                    "lines" | "words" | "split" => self.core_string(name, xs, vector(Ty::Str.by_ref()), span),
                    "get" => self.core_string(name, xs, option(Ty::Str.by_ref()), span),
                    "push_str" if parts::writes_scalars(&xs) => std("string.write", xs, ty),
                    _ => self.core_string(name, xs, ty, span),
                }
            }
            Ty::Ptr(t, _) => {
                let n = match name {
                    "read" => "ptr.read",
                    "write" => "ptr.write",
                    "drop_in_place" => "ptr.drop_in_place",
                    "add" => "ptr.add",
                    "copy_from" => "ptr.copy_from",
                    "as_const" => "ptr.as_const",
                    "is_null" => "ptr.is_null",
                    _ => return self.no_std(name, span),
                };

                let mut xs = vec![self.own_as(recv, &base)];

                match name {
                    "write" => xs.push(self.arg_as(&a(0), t)),
                    "add" => xs.push(self.arg_as(&a(0), &usize_)),
                    "copy_from" => xs.extend([self.arg_as(&a(0), &base), self.arg_as(&a(1), &usize_)]),
                    _ => {}
                }

                std(n, xs, ty)
            }
            Ty::Tasks(_) => self.spawn(recv, name, &a(0), span),
            Ty::Atomic(t) => {
                let n = match name {
                    "load" => "atomic.load",
                    "store" => "atomic.store",
                    "swap" => "atomic.swap",
                    "fetch_add" => "atomic.fetch_add",
                    "fetch_sub" => "atomic.fetch_sub",
                    _ => return self.no_std(name, span),
                };

                let Some((_, Arg::Ast(ast::Expr { kind: ExprKind::Variant(order), .. }))) = args.last() else {
                    self.unsupported(span, "an atomic operation without its memory ordering, such as `.Relaxed`,");
                    return unit(span);
                };
                let mut xs = vec![self.borrow(recv)];

                if args.len() == 2 {
                    xs.push(self.arg_as(&a(0), t));
                }

                xs.push(ex(Kind::Ordering(order.clone()), Ty::Unit, span));
                std(n, xs, ty)
            }
            Ty::Vector(t) | Ty::Range(t) => self.vector_method(recv, (**t).clone(), name, args, ty, span),
            Ty::Map(k, v) => {
                let (k, v) = ((**k).clone(), (**v).clone());
                let seen = |l: &Self, t: &Ty| if l.is_copy(t) { t.clone() } else { t.clone().by_ref() };

                if let Some(found) = self.found_in_rust(&recv, name, &args, &ty, span) {
                    return found;
                }

                match name {
                    "len" | "is_empty" => {
                        let r = self.borrow(recv);
                        self.core_map(name, vec![r], ty, span)
                    }
                    "get" => {
                        let t = seen(self, &v);
                        let (r, key) = (self.borrow(recv), self.lent_arg(&a(0), &k.by_ref()));
                        self.core_map("get", vec![r, key], option(t), span)
                    }
                    "get_mut" => {
                        let (r, key) = (self.borrow_mut(recv), self.lent_arg(&a(0), &k.by_ref()));
                        self.core_map("get_mut", vec![r, key], option(place_of(v)), span)
                    }
                    "entry_from" => {
                        let found = Ty::Tuple(vec![Ty::Int("usize"), seen(self, &k), seen(self, &v)]);
                        let (r, start) = (self.borrow(recv), self.arg_as(&a(0), &Ty::Int("usize")));
                        self.core_map("entry_from", vec![r, start], option(found), span)
                    }
                    "contains_key" => {
                        let (r, key) = (self.borrow(recv), self.lent_arg(&a(0), &k.by_ref()));
                        self.core_map("contains_key", vec![r, key], ty, span)
                    }
                    "remove" => {
                        let (r, key) = (self.borrow_mut(recv), self.lent_arg(&a(0), &k.by_ref()));
                        self.core_map("remove", vec![r, key], option(v), span)
                    }
                    "insert" => {
                        let r = self.borrow_mut(recv);
                        let (key, x) = (self.arg_as(&a(0), &k), self.arg_as(&a(1), &v));
                        self.core_map("insert", vec![r, key, x], option(v), span)
                    }
                    "change" => {
                        let r = self.borrow_mut(recv);
                        let key = self.arg_as(&a(0), &k);
                        let f = self.arg(&a(1), Some(&Ty::Fn(vec![option(v.clone())], bx(v))));
                        self.core_map("change", vec![r, key, f], Ty::Unit, span)
                    }
                    _ => self.no_std(name, span),
                }
            }
            Ty::Lanes(..) => {
                let n = match name {
                    "store" => "lanes.store",
                    "equal" => "lanes.equal",
                    "less" => "lanes.less",
                    "greater" => "lanes.greater",
                    "min" => "lanes.min",
                    "max" => "lanes.max",
                    "abs" => "lanes.abs",
                    "sqrt" => "lanes.sqrt",
                    "mul_add" => "lanes.mul_add",
                    "sum" => "lanes.sum",
                    "largest" => "lanes.largest",
                    "smallest" => "lanes.smallest",
                    "any" => "lanes.any",
                    "all" => "lanes.every",
                    "count" => "lanes.count",
                    "places" => "lanes.places",
                    "choose" => "lanes.choose",
                    _ => return self.no_std(name, span),
                };

                let mut xs = vec![self.own_as(recv, &base)];

                match name {
                    "store" => {
                        let items = self.arg(&a(0), None);
                        self.said_mut(&items, name);
                        xs.extend([self.mut_of_value(items), self.arg_as(&a(1), &usize_)]);
                    }
                    "choose" => xs.extend(args.iter().map(|x| self.arg_as(&x.1, &ty))),
                    _ => xs.extend(args.iter().map(|x| self.arg_as(&x.1, &base))),
                }

                std(n, xs, ty)
            }
            Ty::Int(_) | Ty::Float(_) | Ty::Char => {
                let n = match (&base, name) {
                    (Ty::Int(_), "abs") => "int.abs",
                    (Ty::Int(_), "pow") => "int.pow",
                    (Ty::Int(_), "isqrt") => "int.isqrt",
                    (Ty::Int(_), "min") => "int.min",
                    (Ty::Int(_), "max") => "int.max",
                    (Ty::Int(_), "clamp") => "int.clamp",
                    (Ty::Int(_), "checked_add") => "int.checked_add",
                    (Ty::Int(_), "checked_sub") => "int.checked_sub",
                    (Ty::Int(_), "checked_mul") => "int.checked_mul",
                    (Ty::Int(_), "saturating_add") => "int.saturating_add",
                    (Ty::Int(_), "saturating_sub") => "int.saturating_sub",
                    (Ty::Int(_), "saturating_mul") => "int.saturating_mul",
                    (Ty::Int(_), "count_ones") => "int.count_ones",
                    (Ty::Int(_), "leading_zeros") => "int.leading_zeros",
                    (Ty::Int(_), "trailing_zeros") => "int.trailing_zeros",
                    (Ty::Int(_), "rotate_left") => "int.rotate_left",
                    (Ty::Int(_), "rotate_right") => "int.rotate_right",
                    (Ty::Int(_), "div_ceil") => "int.div_ceil",
                    (Ty::Int(_), "is_power_of_two") => "int.is_power_of_two",
                    (Ty::Int(_), "next_power_of_two") => "int.next_power_of_two",
                    (Ty::Int(_), "to_le_bytes") => "int.to_le_bytes",
                    (Ty::Int(_), "to_be_bytes") => "int.to_be_bytes",
                    (Ty::Float(_), "sqrt") => "float.sqrt",
                    (Ty::Float(_), "abs") => "float.abs",
                    (Ty::Float(_), "floor") => "float.floor",
                    (Ty::Float(_), "ceil") => "float.ceil",
                    (Ty::Float(_), "round") => "float.round",
                    (Ty::Float(_), "trunc") => "float.trunc",
                    (Ty::Float(_), "fract") => "float.fract",
                    (Ty::Float(_), "sin") => "float.sin",
                    (Ty::Float(_), "cos") => "float.cos",
                    (Ty::Float(_), "tan") => "float.tan",
                    (Ty::Float(_), "asin") => "float.asin",
                    (Ty::Float(_), "acos") => "float.acos",
                    (Ty::Float(_), "atan") => "float.atan",
                    (Ty::Float(_), "atan2") => "float.atan2",
                    (Ty::Float(_), "exp") => "float.exp",
                    (Ty::Float(_), "ln") => "float.ln",
                    (Ty::Float(_), "log2") => "float.log2",
                    (Ty::Float(_), "log10") => "float.log10",
                    (Ty::Float(_), "pow") => "float.pow",
                    (Ty::Float(_), "mul_add") => "float.mul_add",
                    (Ty::Float(_), "is_nan") => "float.is_nan",
                    (Ty::Float(_), "is_infinite") => "float.is_infinite",
                    (Ty::Float(_), "is_finite") => "float.is_finite",
                    (Ty::Float(_), "ieee_eq") => "float.ieee_eq",
                    (Ty::Float(_), "min") => "float.min",
                    (Ty::Float(_), "max") => "float.max",
                    (Ty::Float(_), "clamp") => "float.clamp",
                    (Ty::Float(_), "total_cmp") => "float.total_cmp",
                    (Ty::Char, "is_digit") => "char.is_digit",
                    (Ty::Char, "is_alphabetic") => "char.is_alphabetic",
                    (Ty::Char, "is_alphanumeric") => "char.is_alphanumeric",
                    (Ty::Char, "is_whitespace") => "char.is_whitespace",
                    (Ty::Char, "is_uppercase") => "char.is_uppercase",
                    (Ty::Char, "is_lowercase") => "char.is_lowercase",
                    (Ty::Char, "is_punctuation") => "char.is_punctuation",
                    (Ty::Char, "to_digit") => "char.to_digit",
                    (Ty::Char, "lower") => "char.lower",
                    (Ty::Char, "upper") => "char.upper",
                    _ => return self.no_std(name, span),
                };

                let mut xs = vec![self.own_as(recv, &base)];
                let t = if matches!(n, "int.pow" | "int.rotate_left" | "int.rotate_right") {
                    Ty::Int("u32")
                } else {
                    base.clone()
                };

                for (_, x) in &args {
                    xs.push(self.arg_as(x, &t));
                }

                std(n, xs, ty)
            }
            Ty::Option(_) | Ty::Result(..) => {
                let inside = |of: &Ty| match of {
                    Ty::Option(t) | Ty::Result(t, _) => (**t).clone(),
                    _ => unreachable!(),
                };
                let (t, is_option) = (inside(&base), matches!(base, Ty::Option(_)));

                // They show the error when they stop the program.
                if let (Ty::Result(_, e), "unwrap" | "expect") = (&base, name) {
                    self.showable_type(e, span);
                }

                match name {
                    "is_some" | "is_none" | "is_ok" | "is_err" => {
                        let r = self.borrow(recv);

                        let n = match name {
                            "is_some" => "option.is_some",
                            "is_none" => "option.is_none",
                            "is_ok" => "result.is_ok",
                            _ => "result.is_err",
                        };

                        std(n, vec![r], Ty::Bool)
                    }
                    "unwrap" => {
                        let (r, iterator) = with_own_iterator(self.own_as(recv, &base));
                        let t = inside(&r.ty);
                        opened(std(if is_option { "option.unwrap" } else { "result.unwrap" }, vec![r], t), iterator)
                    }
                    "expect" => {
                        let (r, iterator) = with_own_iterator(self.own_as(recv, &base));
                        let m = self.lent_arg(&a(0), &Ty::Str.by_ref());
                        let t = inside(&r.ty);
                        opened(std(if is_option { "option.expect" } else { "result.expect" }, vec![r, m], t), iterator)
                    }
                    "unwrap_or" => {
                        let r = self.own_as(recv, &base);
                        let d = self.arg_as(&a(0), &t);
                        std(if is_option { "option.unwrap_or" } else { "result.unwrap_or" }, vec![r, d], t)
                    }
                    "unwrap_or_else" => {
                        let r = self.own_as(recv, &base);
                        let given = if let Ty::Result(_, e) = &base { vec![(**e).clone()] } else { vec![] };
                        let f = self.arg(&a(0), Some(&Ty::Fn(given, bx(t.clone()))));
                        std(if is_option { "option.unwrap_or_else" } else { "result.unwrap_or_else" }, vec![r, f], t)
                    }
                    "map" | "map_err" => {
                        let (r, base) = self.owned_or_lent(recv, base);

                        let (from, to) = match (&base, &ty) {
                            (Ty::Option(t), Ty::Option(u)) => (t, u),
                            (Ty::Result(_, t), Ty::Result(_, u)) if name == "map_err" => (t, u),
                            (Ty::Result(t, _), Ty::Result(u, _)) => (t, u),
                            _ => return self.no_std(name, span),
                        };

                        let to = self.held_result(&a(0), &[(**from).clone()], to);

                        let ty = match (&base, name) {
                            (Ty::Option(_), _) => option(to.clone()),
                            (Ty::Result(_, e), "map") => Ty::Result(bx(to.clone()), e.clone()),
                            (Ty::Result(t, _), _) => Ty::Result(t.clone(), bx(to.clone())),
                            _ => unreachable!("an Option or a Result"),
                        };

                        let f = self.arg(&a(0), Some(&Ty::Fn(vec![(**from).clone()], bx(to))));

                        let n = match name {
                            "map" if is_option => "option.map",
                            "map" => "result.map",
                            _ => "result.map_err",
                        };

                        std(n, vec![r, f], ty)
                    }
                    _ => self.no_std(name, span),
                }
            }
            Ty::Unit => self.open_method(name, span),
            _ => self.no_std(name, span),
        }
    }

    /// Of `show x`, where `show` calls a method and nothing says the type of `x`.
    fn open_method(&mut self, name: &str, span: &Span) -> Expr {
        let has_it = |tr: &String| {
            let mut all = self.t.methods.values().flatten();
            all.any(|(f, of)| f.name == name && of.as_ref() == Some(tr))
        };
        let at = self.t.open_calls.iter().find(|(_, tr)| has_it(tr)).map(|call| call.0.clone());

        if self.is_used {
            let e =
                self.error("annotation-needed", &at.unwrap_or(span.clone()), "the type of the value here isn't known");
            e.label = Some(format!("this calls its `{name}`"));
            e.help = Some("write the type where the value comes from, as in `let x: u32? = None`".into());
        }

        unit(span)
    }

    pub(super) fn no_std(&mut self, name: &str, span: &Span) -> Expr {
        self.unsupported(span, &format!("the method `{name}` on this type"));
        unit(span)
    }

    /// The key can be a borrow, as in `orders.sort_by (fun o -> &o.name)`. The second value says so:
    /// it can't be kept beside an item that moves.
    fn key_of_moved(&mut self, a: &Arg<'a>, item: &Ty) -> Option<(Expr, bool)> {
        let f = self.key_of(a, item.clone().by_ref())?;
        let is_lent = matches!(f.ty.strip(), Ty::Fn(_, key) if self.holds(key));
        Some((f, is_lent))
    }

    /// The function that gives the key of an item. The key can be a borrow, as in
    /// `tasks.max_by (fun t -> &t.name)`.
    fn key_of(&mut self, a: &Arg<'a>, item: Ty) -> Option<Expr> {
        let of = match self.arg_type(a) {
            Ty::Stored(function) => *function,
            of => of.strip().clone(),
        };
        let Ty::Fn(_, key) = of else { return None };
        let key = self.held_result(a, &[item.clone()], &key);
        let key = if self.is_field_of(a, &item, &key) { key.by_ref() } else { key };
        let before = self.notes.errors.len();
        let f = self.arg(a, Some(&Ty::Fn(vec![item], bx(key))));

        // Only a key that is compared often would be copied as often.
        for e in self.notes.errors[before..].iter_mut().filter(|e| e.code == "move-out-of-borrow") {
            let lent = "a key can be a borrow, so nothing is copied: `fun x -> &x.name`";
            let whole = "this function takes the item itself, so each one would be copied: let it take a `&`";

            (e.help, e.fix) = match a {
                Arg::Ast(f) if f.span != e.span => {
                    (Some(lent.into()), Fix::insert(Applies::Machine, e.span.start, "&"))
                }
                Arg::Ast(f) if matches!(f.kind, ExprKind::Closure { .. }) => (Some(lent.into()), None),
                _ => (Some(whole.into()), None),
            };
        }

        Some(f)
    }

    /// Is it the `.name` of `orders.sort_by .name`, which would copy a text? Then the key is lent.
    fn is_field_of(&mut self, a: &Arg<'a>, item: &Ty, key: &Ty) -> bool {
        let Arg::Ast(f) = a else { return false };
        let ExprKind::Closure { params, body, .. } = &f.kind else { return false };
        let is_field = is_method_step(params) && matches!(body.kind, ExprKind::Field(..));

        if !is_field || self.is_copy(key) {
            return false;
        }

        let lent = self.tried(|l| {
            l.cx.ret.push(key.clone());

            let is_lent = l.scoped(|l| {
                l.pat(&params[0], item);
                let field = l.expr(body, None);
                // The text of a crate's type isn't a place, and can be lent all the same.
                is_place(&field) || field.from_rust().is_some_and(RustTy::is_lent_as_it_is)
            });
            l.cx.ret.pop();
            is_lent.then(|| key.clone())
        });
        lent.is_some()
    }

    pub(super) fn vector_method(&mut self, recv: Expr, t: Ty, name: &str, args: Args<'a>, ty: Ty, span: &Span) -> Expr {
        if let Some(x) = self.step_in_place(&recv, &t, name, &args, &ty, span) {
            return x;
        }

        let mut x = self.vector_step(recv, t, name, args, ty, span);

        // `held.sites.map fun s -> …` can change something else in what `held` leads to.
        if self.crates.is_used() && lists_gone_through(&x).into_iter().any(|list| is_changed_in(&x, &owners(list))) {
            self.copy_items(&mut x);
        }

        x
    }

    /// `r.start <= x && x < r.end`: a range can be too long to look at each number.
    fn is_in_range(&mut self, range: Expr, of: &Ty, x: &Arg<'a>, span: &Span) -> Expr {
        let ty = range.ty.strip().clone();
        let range = self.own_as(range, &ty);
        let x = self.arg_as(x, of);

        let (range_name, x_name) = (self.fresh("range"), self.fresh("number"));
        let first = vec![self.let_name(&range_name, range), self.let_name(&x_name, x)];

        let mut end = |name| {
            let range = self.local(&range_name, span);
            self.borrow(ex(Kind::Std(name, vec![range]), of.clone(), span))
        };
        let (start, end) = (end("range.start"), end("range.end"));
        let x = self.local(&x_name, span);
        let x = self.borrow(x);

        let is = |op, a, b| ex(Kind::Compare(op, bx(a), bx(b)), Ty::Bool, span);
        let from = is(BinOp::Le, start, x.clone());
        let until = is(BinOp::Lt, x, end);
        let both = ex(Kind::And(bx(from), bx(until)), Ty::Bool, span);
        ex(Kind::Block(first, Some(bx(both))), Ty::Bool, span)
    }

    pub(super) fn vector_step(&mut self, recv: Expr, t: Ty, name: &str, args: Args<'a>, ty: Ty, span: &Span) -> Expr {
        let a = |i: usize| args[i].1.clone();
        let usize_ = Ty::Int("usize");
        let std = |n: &'static str, xs: Vec<Expr>, ty: Ty| ex(Kind::Std(n, xs), ty, span);
        let range = matches!(recv.ty.strip(), Ty::Range(_));

        match name {
            "len" | "count" if range => return std("range.len", vec![recv], ty),
            "start" if range => return std("range.start", vec![recv], ty),
            "end" if range => return std("range.end", vec![recv], ty),
            "iter" | "collect" if range => return collect(self.items(recv, &t).0),
            "iter" | "collect" => return self.only_read(recv),
            "len" | "count" if Self::one_by_one(&recv).is_some() => {
                return std("items.count", vec![Self::one_by_one(&recv).unwrap()], ty);
            }
            "len" | "count" if is_chain(&recv) => {
                return std("items.count", vec![lazy(recv)], ty);
            }
            "is_empty" if range || is_chain(&recv) => return std("items.is_empty", vec![self.items(recv, &t).0], ty),
            "len" | "count" | "is_empty" if !range => {
                if let Some(count) = self.count_in_rust(&recv, name, &ty, span) {
                    return count;
                }

                let r = self.borrow(recv);
                return self.core_vector(if name == "is_empty" { name } else { "len" }, vec![r], ty, span);
            }
            "contains" if range => return self.is_in_range(recv, &t, &a(0), span),
            "contains" if is_chain(&recv) => {
                let items = self.items(recv, &t).0;
                let x = self.lent_arg(&a(0), &t.by_ref());
                return std("items.contains", vec![items, x], ty);
            }
            // For `std/core/string.nz` only.
            "capacity" => {
                let v = self.borrow(recv);
                return self.core_vector("capacity", vec![v], ty, span);
            }
            "forget_items" | "shorten" | "append_own" | "fill_next" => {
                let mut xs = vec![self.borrow_mut(recv)];

                match name {
                    "shorten" | "append_own" => xs.push(self.arg_as(&a(0), &usize_)),
                    "fill_next" => xs.push(self.arg_as(&a(0), &t)),
                    _ => {}
                }

                return self.core_vector(name, xs, ty, span);
            }
            "grow" => {
                let (v, more) = (self.borrow_mut(recv), self.arg_as(&a(0), &usize_));
                return std("vector.grow", vec![v, more], Ty::Unit);
            }
            "append" => {
                let (v, from) = (self.borrow_mut(recv), self.lent_arg(&a(0), &vector(t).by_ref()));
                let (start, end) = (self.arg_as(&a(1), &usize_), self.arg_as(&a(2), &usize_));
                return std("vector.append", vec![v, from, start, end], Ty::Unit);
            }
            "push" | "insert" | "remove" | "swap" | "split_off" | "pop" | "last_mut" | "reverse" | "sort"
            | "extend" | "sort_by" | "sort_with" | "par_sort" | "par_sort_by" | "par_sort_with" => {
                let is_part = check::changes_part(name) && is_part_of_vector(&recv);
                let v = if is_part { self.borrow_part_mut(recv) } else { self.borrow_mut(recv) };
                return match name {
                    "push" => {
                        let x = self.arg_as(&a(0), &t);
                        self.core_vector("push", vec![v, x], Ty::Unit, span)
                    }
                    "insert" => {
                        let (i, x) = (self.arg_as(&a(0), &usize_), self.arg_as(&a(1), &t));
                        std("vector.insert", vec![v, i, x], Ty::Unit)
                    }
                    "remove" => {
                        let i = self.arg_as(&a(0), &usize_);
                        std("vector.remove", vec![v, i], t)
                    }
                    "swap" => {
                        let (i, j) = (self.arg_as(&a(0), &usize_), self.arg_as(&a(1), &usize_));
                        std(if is_part { "part.swap" } else { "vector.swap" }, vec![v, i, j], Ty::Unit)
                    }
                    "split_off" => {
                        let i = self.arg_as(&a(0), &usize_);
                        std("vector.split_off", vec![v, i], vector(t))
                    }
                    "pop" => self.core_vector("pop", vec![v], option(t), span),
                    "last_mut" if matches!(t, Ty::RefMut(_)) => std("vector.last_held", vec![v], option(t)),
                    "last_mut" => self.core_vector("last_mut", vec![v], option(place_of(t)), span),
                    "reverse" if is_part => std("part.reverse", vec![v], Ty::Unit),
                    "reverse" => self.core_vector("reverse", vec![v], Ty::Unit, span),
                    "sort" if matches!(t, Ty::Int(_) | Ty::Char) => std("vector.sort_numbers", vec![v], Ty::Unit),
                    "sort" => std("vector.sort", vec![v], Ty::Unit),
                    "par_sort" if matches!(t, Ty::Int(_) | Ty::Char) => {
                        std("vector.par_sort_numbers", vec![v], Ty::Unit)
                    }
                    "par_sort" => std("vector.par_sort", vec![v], Ty::Unit),
                    "extend" => {
                        let more = match self.arg_type(&a(0)).strip() {
                            Ty::Named(..) | Ty::Lazy(_) => {
                                let x = self.arg(&a(0), None);
                                Arg::Core(self.as_items(x))
                            }
                            _ => self.lent_iter(&a(0), &t).map_or_else(|| a(0), Arg::Core),
                        };

                        let errors = self.notes.errors.len();
                        let is_cheap = self.is_copy(&t);
                        let x = self.arg_as(&more, &vector(t));

                        // A `.clone` would take memory for a copy that nobody keeps.
                        if let Some(e) = self.notes.errors.get_mut(errors).filter(|_| is_cheap) {
                            let is_clone = |fix: &&mut Fix| matches!(&fix.edits[..], [edit] if edit.new == ".clone");

                            if let Some(fix) = e.fix.as_mut().filter(is_clone) {
                                fix.edits[0].new = ".iter".into();
                                e.help = Some("write `.iter`, which adds its items and leaves it as it is".into());
                            }
                        }

                        let x = self.temp_mut(x);
                        self.core_vector("extend", vec![v, x], Ty::Unit, span)
                    }
                    "sort_with" | "par_sort_with" => {
                        let t = t.by_ref();
                        let f = self.arg(&a(0), Some(&Ty::Fn(vec![t.clone(), t], bx(Ty::Int("i32")))));
                        let of = if name == "sort_with" { "vector.sort_with" } else { "vector.par_sort_with" };
                        std(of, vec![v, f], Ty::Unit)
                    }
                    _ => {
                        let Some((f, is_lent)) = self.key_of_moved(&a(0), &t) else { return self.no_std(name, span) };
                        let name = match (name, is_lent) {
                            ("sort_by", false) => "vector.sort_by",
                            ("sort_by", true) => "vector.sort_by_lent",
                            (_, false) => "vector.par_sort_by",
                            _ => "vector.par_sort_by_lent",
                        };
                        std(name, vec![v, f], Ty::Unit)
                    }
                };
            }
            "fill" if is_part_of_vector(&recv) => {
                let (v, x) = (self.borrow_part_mut(recv), self.arg_as(&a(0), &t));
                return std("part.fill", vec![v, x], Ty::Unit);
            }
            "contains" => {
                let v = self.borrow(recv);
                let x = self.lent_arg(&a(0), &t.by_ref());
                return self.core_vector("contains", vec![v, x], Ty::Bool, span);
            }
            _ => {}
        }

        // Parts of a Vector that stays.
        if matches!(name, "chunks" | "windows" | "chunk_by")
            && (is_place(&recv) || !matches!(recv.ty, Ty::Vector(_)))
            && !range
        {
            if name == "chunk_by" {
                let f = self.arg(&a(0), Some(&Ty::Fn(vec![t.clone().by_ref(), t.clone().by_ref()], bx(Ty::Bool))));
                return step("steps.chunk_by_of", vec![self.borrow(recv), f], vector(t).by_ref(), span);
            }
            let n = self.arg_as(&a(0), &usize_);
            let name = if name == "chunks" { "steps.chunks_of" } else { "steps.windows_of" };
            return step(name, vec![self.borrow(recv), n], vector(t).by_ref(), span);
        }

        // The rest walk over the elements: copies of `Copy` values, the
        // elements of a temporary, or borrows.
        let (items, elem) = self.items(recv, &t);
        let copy = self.is_copy(&elem);
        // Functions that keep the element see it by reference.
        let looked_at = if copy { elem.clone() } else { elem.clone().by_ref() };

        match name {
            "all_ok" | "all_some" => {
                // A chain of steps over a Vector that stays lends its items: clone them.
                let items = match &elem {
                    Ty::Ref(inner) if matches!(&**inner, Ty::Result(..) | Ty::Option(_)) => {
                        let item = self.fresh("arg");
                        let local = ex(Kind::Local(item.clone()), elem.clone(), span);
                        let body = self.std_method(local, "clone", vec![], (**inner).clone(), span);
                        let to_owned = Ty::Fn(vec![elem.clone()], bx((**inner).clone()));
                        let f = ex(
                            Kind::Closure { params: vec![(item, elem.clone())], body: bx(body), moves: false },
                            to_owned,
                            span,
                        );
                        lazy(step("steps.map", vec![items, f], (**inner).clone(), span))
                    }
                    _ => items,
                };
                // The items know which borrows are in them.
                let ty = match elem.strip() {
                    Ty::Result(t, e) => Ty::Result(bx(vector((**t).clone())), e.clone()),
                    Ty::Option(t) => option(vector((**t).clone())),
                    _ => ty,
                };
                std(if name == "all_ok" { "items.all_ok" } else { "items.all_some" }, vec![items], ty)
            }
            "len" | "count" => std("items.count", vec![items], ty),
            "sum" => std("items.sum", vec![items], elem.strip().clone()),
            "product" => std("items.product", vec![items], elem.strip().clone()),
            "max" | "min" => std(if name == "max" { "items.max" } else { "items.min" }, vec![items], option(elem)),
            "first" => std("items.first", vec![items], option(elem)),
            // The parts of a text can only be found from its start.
            "last" => std(
                if is_lazy(&items) || is_parts(&items) { "steps.last" } else { "items.last" },
                vec![items],
                option(elem),
            ),
            "get" => {
                let i = self.arg_as(&a(0), &usize_);
                std("items.get", vec![items, i], option(elem))
            }
            "enumerate" => step("steps.enumerate", vec![items], Ty::Tuple(vec![usize_, elem]), span),
            "reversed" => {
                // Steps, the parts of a text and the places of a mask only go forwards.
                let only_forwards = is_lazy(&items) || is_parts(&items);
                let has_end = !only_forwards && !matches!(items.kind, Kind::Std("lanes.each_place", _));
                let items = match has_end {
                    true => items,
                    false => ex(Kind::Std("items.owned", vec![collect(items)]), vector(elem.clone()), span),
                };
                step("steps.reversed", vec![items], elem, span)
            }
            "take" | "skip" | "step_by" => {
                let n = self.arg_as(&a(0), &usize_);
                let name = match name {
                    "take" => "steps.take",
                    "skip" => "steps.skip",
                    _ => "steps.step_by",
                };
                step(name, vec![items, n], elem, span)
            }
            "zip" => {
                let o = self.arg(&a(0), None);
                let o = self.as_items(o);
                let (Ty::Vector(u) | Ty::Range(u)) = o.ty.strip().clone() else { return self.no_std(name, span) };
                let (other, oe) = self.items(o, &u);
                let in_turn = is_lazy(&items) || is_lazy(&other);
                let name = if in_turn { "steps.zip_in_turn" } else { "steps.zip" };
                step(name, vec![items, other], Ty::Tuple(vec![elem, oe]), span)
            }
            "join" => {
                let sep = self.lent_arg(&a(0), &Ty::Str.by_ref());
                let Some(fmt) = self.own_display(&elem) else {
                    return std("items.join", vec![items, sep], Ty::Str);
                };
                let item = self.fresh("arg");
                let text = self.shown_by(fmt, ex(Kind::Local(item.clone()), elem.clone(), span));
                let to_text = Ty::Fn(vec![elem.clone()], bx(text.ty.clone()));
                let f = ex(Kind::Closure { params: vec![(item, elem)], body: bx(text), moves: false }, to_text, span);
                let texts = lazy(step("steps.map", vec![items, f], Ty::Str, span));
                std("items.join", vec![texts, sep], Ty::Str)
            }
            "map" => {
                let Ty::Vector(u) = &ty else { return self.no_std(name, span) };
                let u = self.held_result(&a(0), &[elem.clone()], u);
                let f = self.arg(&a(0), Some(&Ty::Fn(vec![elem], bx(u.clone()))));
                step("steps.map", vec![items, f], u, span)
            }
            "filter" | "find" => {
                let f = self.arg(&a(0), Some(&Ty::Fn(vec![looked_at], bx(Ty::Bool))));

                match (name, copy) {
                    ("filter", true) => step("steps.filter_copied", vec![items, f], elem, span),
                    ("filter", false) => step("steps.filter", vec![items, f], elem, span),
                    (_, true) => std("items.find_copied", vec![items, f], option(elem)),
                    _ => std("items.find", vec![items, f], option(elem)),
                }
            }
            "filter_map" => {
                let Ty::Vector(u) = &ty else { return self.no_std(name, span) };
                let found = match self.held_result(&a(0), &[elem.clone()], &option((**u).clone())) {
                    // An optional value that stays lends what is in it.
                    Ty::Ref(kept) if matches!(*kept, Ty::Option(_)) => option(u.clone().by_ref()),
                    found => found,
                };
                let f = self.arg(&a(0), Some(&Ty::Fn(vec![elem], bx(found.clone()))));
                let Ty::Option(u) = found else { return self.no_std(name, span) };
                step("steps.filter_map", vec![items, f], *u, span)
            }
            "flat_map" => {
                let all = self.held_result(&a(0), &[elem.clone()], &ty);
                let f = self.arg(&a(0), Some(&Ty::Fn(vec![elem], bx(all.clone()))));

                self.all_items(vec![items, f], all, name, span)
            }
            "flatten" => {
                // `flat_map` or `filter_map` with a function that gives back what it gets.
                let arg = self.fresh("arg");
                let given = ex(Kind::Local(arg.clone()), elem.clone(), span);
                let (all, is_lent) = (elem.strip().clone(), matches!(elem, Ty::Ref(_)));
                let found = match &all {
                    Ty::Option(u) if is_lent => option((**u).clone().by_ref()),
                    _ if is_lent => all.by_ref(),
                    _ => all,
                };
                let body = self.own_as(given, &found);
                let of = Ty::Fn(vec![elem.clone()], bx(found.clone()));
                let f = ex(Kind::Closure { params: vec![(arg, elem)], body: bx(body), moves: false }, of, span);

                match found {
                    Ty::Option(u) => step("steps.filter_map", vec![items, f], *u, span),
                    all => self.all_items(vec![items, f], all, name, span),
                }
            }
            "chain" => {
                let o = match &a(0) {
                    Arg::Ast(e) if empty::is_empty(e) => self.arg_as(&a(0), &vector(elem.clone())),
                    other => self.arg(other, None),
                };
                let o = self.as_items(o);
                let (Ty::Vector(u) | Ty::Range(u)) = o.ty.strip().clone() else { return self.no_std(name, span) };
                let (mut other, oe) = self.items(o, &u);
                let (mut items, mut elem) = (items, elem);

                // One side gives its items away, so the other one can't lend them.
                if oe != elem {
                    elem = borrows::without_borrows(&elem);
                    items = self.own_as(items, &vector(elem.clone()));
                    other = self.own_as(other, &vector(elem.clone()));
                }

                step("steps.chain", vec![items, other], elem, span)
            }
            "inspect" => {
                let f = self.arg(&a(0), Some(&Ty::Fn(vec![looked_at], bx(Ty::Unit))));
                let name = if copy { "steps.inspect_copied" } else { "steps.inspect" };
                step(name, vec![items, f], elem, span)
            }
            "scan" => {
                let Ty::Vector(u) = &ty else { return self.no_std(name, span) };
                let state = self.carried(&a(0), &a(1), &elem, None, Some(u));
                let start = self.arg_as(&a(0), &state);
                let takes = vec![state.clone(), elem];
                let plain = Ty::Tuple(vec![borrows::without_borrows(&state), (**u).clone()]);
                let u = match self.held_result(&a(1), &takes, &plain) {
                    Ty::Tuple(made) => made[1].clone(),
                    _ => (**u).clone(),
                };
                let f = self.arg_giving(&a(1), takes, Ty::Tuple(vec![state, u.clone()]));
                step("steps.scan", vec![items, start, f], u, span)
            }
            "reduce" => {
                let two = vec![elem.clone(), elem.clone()];

                if let Ty::Ref(own) = &elem {
                    if !self.is_copy(own) && self.held_result(&a(0), &two, own) == **own {
                        let at = if let Arg::Ast(f) = &a(0) { &f.span } else { span };
                        let what = "this makes a new value, but the items here are borrowed";
                        self.error("borrow-outlives-value", at, what).help = Some(
                            "copy them first, with `.map .clone`, or start with a value of your own: `.fold start f`"
                                .into(),
                        );
                    }
                }

                let f = self.arg_giving(&a(0), two, elem.clone());
                std("items.reduce", vec![items, f], option(elem))
            }
            "unzip" => {
                let Ty::Tuple(ts) = elem.strip().clone() else { return self.no_std(name, span) };

                if !matches!(elem, Ty::Ref(_)) {
                    return std("items.unzip", vec![items], Ty::Tuple(ts.into_iter().map(vector).collect()));
                }

                // A pair that stays lends its two parts.
                let arg = self.fresh("arg");
                let pair = deref(ex(Kind::Local(arg.clone()), elem.clone(), span));
                let parts: Vec<Expr> = (0..)
                    .zip(ts)
                    .map(|(i, t)| {
                        let is_copy = self.is_copy(&t);
                        let part = ex(Kind::Field(bx(pair.clone()), i.to_string()), t, span);
                        if is_copy {
                            part
                        } else {
                            self.borrow(part)
                        }
                    })
                    .collect();
                let ts: Vec<Ty> = parts.iter().map(|x| x.ty.clone()).collect();
                let pair = ex(Kind::Tuple(parts), Ty::Tuple(ts.clone()), span);
                let of = Ty::Fn(vec![elem.clone()], bx(pair.ty.clone()));
                let f = ex(Kind::Closure { params: vec![(arg, elem)], body: bx(pair), moves: false }, of, span);
                let pairs = lazy(step("steps.map", vec![items, f], Ty::Tuple(ts.clone()), span));
                std("items.unzip", vec![pairs], Ty::Tuple(ts.into_iter().map(vector).collect()))
            }
            "take_while" | "skip_while" => {
                let f = self.arg(&a(0), Some(&Ty::Fn(vec![looked_at], bx(Ty::Bool))));
                let name = match (name, copy) {
                    ("take_while", true) => "steps.take_while_copied",
                    ("take_while", false) => "steps.take_while",
                    (_, true) => "steps.skip_while_copied",
                    _ => "steps.skip_while",
                };
                step(name, vec![items, f], elem, span)
            }
            "chunks" | "windows" => {
                let n = self.arg_as(&a(0), &usize_);

                if name == "windows" && !copy {
                    self.copied_windows.insert(span.clone());
                }

                step(
                    if name == "chunks" { "steps.chunks" } else { "steps.windows" },
                    vec![items, n],
                    vector(elem),
                    span,
                )
            }
            "chunk_by" => {
                let f =
                    self.arg(&a(0), Some(&Ty::Fn(vec![elem.clone().by_ref(), elem.clone().by_ref()], bx(Ty::Bool))));
                step("steps.chunk_by", vec![items, f], vector(elem), span)
            }
            "position" | "partition" => {
                let f = self.arg(&a(0), Some(&Ty::Fn(vec![looked_at], bx(Ty::Bool))));
                match (name, copy) {
                    ("position", true) => std("items.position_copied", vec![items, f], ty),
                    ("position", false) => std("items.position", vec![items, f], ty),
                    (_, true) => std("items.partition_copied", vec![items, f], Ty::Tuple(vec![vector(elem); 2])),
                    _ => std("items.partition", vec![items, f], Ty::Tuple(vec![vector(elem); 2])),
                }
            }
            "max_by" | "min_by" if copy => {
                let Some(f) = self.key_of(&a(0), looked_at) else { return self.no_std(name, span) };
                let name = if name == "max_by" { "items.max_by_copied" } else { "items.min_by_copied" };
                std(name, vec![items, f], option(elem))
            }
            "max_by" | "min_by" => {
                let Some((f, is_lent)) = self.key_of_moved(&a(0), &elem) else { return self.no_std(name, span) };
                let name = match (name, is_lent) {
                    ("max_by", false) => "items.max_by",
                    ("max_by", true) => "items.max_by_lent",
                    (_, false) => "items.min_by",
                    _ => "items.min_by_lent",
                };
                std(name, vec![items, f], option(elem))
            }
            "top_by" => {
                let n = self.arg_as(&a(0), &usize_);

                if copy {
                    let Some(f) = self.key_of(&a(1), looked_at) else { return self.no_std(name, span) };
                    return std("items.top_by_copied", vec![items, n, f], vector(elem));
                }

                let Some((f, is_lent)) = self.key_of_moved(&a(1), &elem) else { return self.no_std(name, span) };
                std(if is_lent { "items.top_by_lent" } else { "items.top_by" }, vec![items, n, f], vector(elem))
            }
            "max_with" | "min_with" => {
                let f = self.arg(&a(0), Some(&Ty::Fn(vec![looked_at; 2], bx(Ty::Int("i32")))));
                let name = match (name, copy) {
                    ("max_with", true) => "items.max_with_copied",
                    ("max_with", false) => "items.max_with",
                    (_, true) => "items.min_with_copied",
                    _ => "items.min_with",
                };
                std(name, vec![items, f], option(elem))
            }
            "any" | "all" => {
                let f = self.arg(&a(0), Some(&Ty::Fn(vec![elem], bx(Ty::Bool))));
                std(if name == "any" { "items.any" } else { "items.all" }, vec![items, f], Ty::Bool)
            }
            "fold" => {
                let ty = self.carried(&a(0), &a(1), &elem, Some(ty), None);
                let init = self.arg_as(&a(0), &ty);
                let f = self.arg_giving(&a(1), vec![ty.clone(), elem], ty.clone());
                std("items.fold", vec![items, init, f], ty)
            }
            _ => self.no_std(name, span),
        }
    }

    /// The type of what `fold` and `scan` hand on from item to item. For `scan`, `made` is the
    /// other half of what the function gives.
    fn carried(&mut self, start: &Arg<'a>, f: &Arg<'a>, elem: &Ty, wanted: Option<Ty>, made: Option<&Ty>) -> Ty {
        let e = match start {
            Arg::Ast(e) => *e,
            Arg::Core(x) => return wanted.unwrap_or_else(|| x.ty.clone()),
        };
        let state = if empty::is_empty(e) {
            let wanted = wanted.unwrap_or_else(|| self.type_of(e));
            self.fold_starts_with(e, f, wanted)
        } else {
            self.held_type(e)
        };

        if !borrows::can_be_lent(e) || self.holds(&state) {
            return state;
        }

        // `""` and `None` are values and borrows alike, so the function says which one it needs.
        let plain = made.map_or(state.clone(), |made| Ty::Tuple(vec![state.clone(), made.clone()]));
        let next = |l: &mut Self, state: &Ty| match (l.held_result(f, &[state.clone(), elem.clone()], &plain), made) {
            (Ty::Tuple(parts), Some(_)) => parts[0].clone(),
            (next, _) => next,
        };
        let from_value = next(self, &state);
        let borrowed = [from_value, borrows::lent_start(e, &state)].into_iter().find(|t| {
            let is_borrow = *t != state && borrows::adds_borrows(t, &state);
            is_borrow && next(self, t) == *t
        });
        borrowed.unwrap_or(state)
    }

    /// A function that has to give exactly this. Others can lend what they should give.
    fn arg_giving(&mut self, f: &Arg<'a>, takes: Vec<Ty>, gives: Ty) -> Expr {
        let around = std::mem::replace(&mut self.gives_this, written_fn(f));
        let f = self.arg(f, Some(&Ty::Fn(takes, bx(gives))));
        self.gives_this = around;
        f
    }

    /// The items of the Vectors that a function gives for each item. `all` is such a Vector.
    fn all_items(&mut self, given: Vec<Expr>, all: Ty, name: &str, span: &Span) -> Expr {
        match all {
            Ty::Vector(u) => step("steps.flat_map", given, *u, span),
            // The items of a Vector that stays are copied or borrowed, as `items` does.
            Ty::Ref(list) => {
                let Ty::Vector(u) = *list else { return self.no_std(name, span) };
                let copy = self.is_copy(&u);
                let u = if copy { *u } else { u.by_ref() };
                step(if copy { "steps.flat_map_copied" } else { "steps.flat_map_lent" }, given, u, span)
            }
            _ => self.no_std(name, span),
        }
    }

    /// The items of a value of the program's own type, which has a `next`, or
    /// an `iter` that leads to one.
    pub(super) fn own_items(&mut self, x: Expr) -> Option<Expr> {
        let mut items = None;

        while let Some(next) = self.items_of(items.as_ref().unwrap_or(&x)) {
            items = Some(next);
        }

        let of_iter = items.clone();
        let x = items.unwrap_or(x);
        let (t, span) = (x.ty.strip().clone(), x.span.clone());
        let Ty::Named(n, _) = &t else { return of_iter };
        let Some(def) = self.method_of(n, "next") else { return of_iter };
        let x = self.own_as(x, &t);
        let (next, _, ret) = self.instance(def, Some(n.clone().into()), None, vec![t.clone()], None);
        let Ty::Option(item) = &ret else { return None };
        let walk = self.fresh("walk");
        let lent = Ty::RefMut(bx(t));
        let body = ex(Kind::Call(next, vec![ex(Kind::Local(walk.clone()), lent.clone(), &span)]), ret.clone(), &span);
        let ty = Ty::Fn(vec![lent.clone()], bx(ret.clone()));
        let next = ex(Kind::Closure { params: vec![(walk, lent)], body: bx(body), moves: false }, ty, &span);
        Some(step("steps.next", vec![x, next], (**item).clone(), &span))
    }

    /// What an iterator gives, as a Vector. Another value stays as it is.
    pub(super) fn as_items(&mut self, x: Expr) -> Expr {
        let x = self.used_lazy(x);

        if let (Some(RustTy::Iter(_)), Some((each, item))) = (x.from_rust(), lent_items(&x)) {
            let (ty, span) = (x.ty.clone(), x.span.clone());
            return collect(ex(Kind::Each(item, bx(each)), ty, &span));
        }

        let of = x.ty.strip().clone();
        let Some(item) = self.rust_item(&of) else { return self.own_items(x.clone()).unwrap_or(x) };
        let span = x.span.clone();
        let x = self.own_as(x, &of);
        let items = vector(self.taken(&item, &span));
        collect(ex(Kind::Each(item, bx(x)), items, &span))
    }

    /// `ys.iter` in `xs.extend ys.iter`, if `ys` can keep its items: they are as cheap to copy
    /// as a number, or `xs` has borrows.
    fn lent_iter(&mut self, given: &Arg<'a>, item: &Ty) -> Option<Expr> {
        let Arg::Ast(e) = given else { return None };
        let ExprKind::Field(of, name) = &e.kind else { return None };
        let Ty::Vector(t) = self.type_of(of).strip().clone() else { return None };

        if name != "iter"
            || !self.is_copy(item)
            || !matches!(of.kind, ExprKind::Name(_) | ExprKind::Field(..) | ExprKind::Index(..))
        {
            return None;
        }

        let from = self.expr(of, None);
        let (items, given) = self.items(from, &t);
        (given == *item).then(|| collect(items))
    }

    /// What the `iter` of a type gives.
    pub(super) fn items_of(&mut self, x: &Expr) -> Option<Expr> {
        let t @ Ty::Named(of, _) = x.ty.strip() else { return None };

        if self.method_of(of, "next").is_some() {
            return None;
        }

        let def = self.method_of(of, "iter")?;

        if is_rust(t) {
            // Rust itself can say what a loop over this goes over.
            let has_loop = self.rust_loop(x.clone(), t).is_some();
            let of = Some(of.clone().into());
            return (!has_loop).then(|| self.call_rust(def, of, Some(x.clone()), vec![], None, None, &x.span));
        }

        let (name, _, items) = self.instance(def, Some(of.clone().into()), None, vec![t.clone()], None);
        // A `&mut` is lent again, so that it can't change as long as the items are there.
        let x = match x.ty {
            Ty::Ref(_) => x.clone(),
            Ty::RefMut(_) if def.receiver == Some(Receiver::RefMut) => self.borrow_mut(x.clone()),
            _ => self.borrow(x.clone()),
        };
        let span = x.span.clone();
        Some(ex(Kind::Call(name, vec![x]), items, &span))
    }

    /// What a String gives as a Vector, one at a time: `text.chars`.
    pub(super) fn one_by_one(e: &Expr) -> Option<Expr> {
        if let Kind::Std("lanes.places", xs) = &e.kind {
            return Some(ex(Kind::Std("lanes.each_place", xs.clone()), e.ty.clone(), &e.span));
        }

        let Kind::Call(name, xs) = &e.kind else { return None };

        let each = match name.as_str() {
            "string_chars" => "string.each_char",
            "string_words" => "string.each_word",
            "string_lines" => "string.each_line",
            "string_split" => "string.each_part",
            _ => return None,
        };

        Some(ex(Kind::Std(each, xs.clone()), e.ty.clone(), &e.span))
    }

    /// An iterator over a Vector's or a Range's elements, and their type.
    pub(super) fn items(&mut self, recv: Expr, t: &Ty) -> (Expr, Ty) {
        let span = recv.span.clone();

        if let Ty::Range(_) = recv.ty.strip() {
            let ty = recv.ty.strip().clone();
            let r = self.own_as(recv, &ty);
            return (ex(Kind::Std("items.range", vec![r]), vector(t.clone()), &span), t.clone());
        }

        if let Some((items, item)) = items_in_rust(&recv) {
            let ty = recv.ty.strip().clone();
            return (ex(Kind::Each(item, bx(items)), ty, &span), t.clone());
        }

        let recv = lazy(recv);

        if is_lazy(&recv) || matches!(recv.kind, Kind::Std("items.range", _)) {
            return (recv, t.clone());
        }

        let owned = !is_place(&recv) && matches!(recv.ty, Ty::Vector(_));

        if let Some(each) = Self::one_by_one(&recv).filter(|_| self.is_copy(t)) {
            return (each, t.clone());
        }

        if owned {
            return (ex(Kind::Std("items.owned", vec![recv]), vector(t.clone()), &span), t.clone());
        }

        let r = self.borrow(recv);

        if self.is_copy(t) {
            (ex(Kind::Std("items.copied", vec![r]), vector(t.clone()), &span), t.clone())
        } else {
            let e = t.clone().by_ref();
            (ex(Kind::Std("items.borrowed", vec![r]), vector(e.clone()), &span), e)
        }
    }
}
