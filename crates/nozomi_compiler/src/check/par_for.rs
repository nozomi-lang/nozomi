//! What a `par for` may do: no jumps out, no shared changes.

use super::*;

impl<'a> Checker<'a> {
    /// The name a place starts at, if threads share it.
    pub(super) fn shared_root<'e>(&self, mut e: &'e Expr) -> Option<&'e str> {
        loop {
            match &e.kind {
                // What a method gives isn't shared. If it changes `b`, that is an
                // error of its own.
                ExprKind::Field(b, name) if self.known(b).is_some_and(|t| self.is_own_method(&t, name)) => return None,
                // Another error says already what is wrong with `b`.
                ExprKind::Field(b, _) | ExprKind::Index(b, _) | ExprKind::Unary(UnOp::Deref, b)
                    if self.known(b) == Some(Ty::Error) =>
                {
                    return None
                }
                ExprKind::Field(b, _) | ExprKind::Index(b, _) | ExprKind::Unary(UnOp::Deref, b) => e = b,
                ExprKind::Name(n) => {
                    let depth = self.scopes.iter().rposition(|s| s.contains_key(n))?;
                    return (0 < depth && depth < self.par_depth).then_some(n);
                }
                _ => return None,
            }
        }
    }
    pub(super) fn check_race(&mut self, place: &Expr, span: &Span) {
        let Some(name) = self.shared_root(place).map(str::to_string) else { return };
        let e = self.error(
            "data-race",
            span,
            format!("`{name}` is shared by every thread of this `par for`, so it can't be changed here"),
        );
        e.help = Some(RACE_HELP.into());
    }
    pub(super) fn check_jump(&mut self, what: &str, span: &Span) {
        let forbidden = match self.jumps {
            Jumps::OutsideLoops if matches!(what, "break" | "continue") => {
                self.error("outside-loop", span, format!("`{what}` only has a meaning in a loop"));
                false
            }
            Jumps::OutsideLoops | Jumps::InLoop => false,
            Jumps::InPar => true,
            Jumps::InInnerLoop => !matches!(what, "break" | "continue"),
        };

        if forbidden {
            let e = self.error(
                "jump-in-par-for",
                span,
                format!("`{what}` can't leave a `par for`: its items run at the same time"),
            );
            let help = match what {
                "continue" => "put the rest of the body in an `if`",
                "try" => {
                    "do what can fail before the loop, or look at the error right here, with a `match`. Or use a \
                     plain `for`"
                }
                _ => "use a plain `for`, or keep the result in an `Atomic`",
            };
            e.help = Some(help.into());
        }
    }
    /// A type that is already known.
    pub(super) fn known(&self, e: &Expr) -> Option<Ty> {
        let t = self.expr_types.get(&(e as *const _))?;
        Some(self.resolve(t))
    }
    fn is_own_method(&self, t: &Ty, name: &str) -> bool {
        matches!(t, Ty::Con(n, _) if self.methods.get(n).is_some_and(|ms| ms.iter().any(|(m, _)| m == name)))
    }
    /// Does this method change its receiver?
    pub(super) fn changes(&self, t: &Ty, name: &str) -> bool {
        let Ty::Con(n, _) = t else { return false };

        if let Some((_, id)) = self.methods.get(n).and_then(|ms| ms.iter().find(|(m, _)| m == name)) {
            return matches!(self.node_def(*id).receiver, Some(crate::ast::Receiver::RefMut));
        }

        changes_builtin(n, name)
    }
    /// `counter.fetch_add 1 .Relaxed`: note the integer type, so it traps
    /// at its limit, and check that the ordering fits.
    pub(super) fn atomic_call(&mut self, f: &Expr, args: &[crate::ast::Arg], span: &Span) {
        let ExprKind::Field(recv, op) = &f.kind else { return };
        let Some(Ty::Con(n, of)) = self.known(recv) else { return };

        if n != "Atomic" {
            return;
        }

        if matches!(op.as_str(), "fetch_add" | "fetch_sub") {
            self.int_ops.push((span.clone(), of[0].clone()));
        }

        let Some(last) = args.last() else { return };
        let ExprKind::Variant(order) = &last.value.kind else {
            if matches!(self.known(&last.value), Some(Ty::Con(n, _)) if n == "Ordering") {
                self.error("atomic-ordering", &last.value.span, "write the memory ordering here, as in `.Relaxed`");
            }

            return;
        };

        let fits = match op.as_str() {
            "load" => !matches!(order.as_str(), "Release" | "AcqRel"),
            "store" => !matches!(order.as_str(), "Acquire" | "AcqRel"),
            _ => true,
        };

        if !fits {
            let e = self.error("atomic-ordering", &last.value.span, format!("a `{op}` can't be `.{order}`"));
            e.help = Some(if op == "load" {
                "use `.Relaxed`, `.Acquire` or `.SeqCst`".into()
            } else {
                "use `.Relaxed`, `.Release` or `.SeqCst`".into()
            });
        }
    }

    pub(super) fn bind(&mut self, name: &str, t: Ty) {
        self.first_values.remove(name);
        self.variables += 1;
        let number = self.variables;
        let binding = Binding { scheme: Scheme::mono(t), auto_call: false, constant: None, of_let: None, number };
        self.scopes.last_mut().unwrap().insert(name.to_string(), binding);
    }

    pub(super) fn lookup(&self, name: &str) -> Option<Binding> {
        for s in self.scopes.iter().rev() {
            if let Some(b) = s.get(name) {
                return Some(b.clone());
            }
        }

        None
    }

    /// Strongly connected components of the call graph, callees first. A name is
    /// all it goes by, so it can have calls that aren't there, but the library
    /// never calls the program.
    pub(super) fn sccs(&self, nodes: &[NodeId], library: &[Span]) -> Vec<Vec<NodeId>> {
        let is_library = |n: NodeId| library.iter().any(|part| part.contains(&self.node_def(n).span.start));
        let in_library: Vec<bool> = nodes.iter().map(|n| is_library(*n)).collect();
        let index_of: HashMap<NodeId, usize> = nodes.iter().enumerate().map(|(i, n)| (*n, i)).collect();
        let mut methods_by_name: HashMap<&str, Vec<NodeId>> = HashMap::new();

        for &n in nodes.iter().filter(|n| matches!(n, NodeId::Method(_))) {
            methods_by_name.entry(self.node_def(n).name.as_str()).or_default().push(n);
        }

        let mut edges: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        // After the functions comes a node for all methods of one name, so that a program
        // with many of them doesn't need an edge from each call to each method.
        let mut all_called: HashMap<(String, bool, Option<&str>), usize> = HashMap::new();

        for (i, n) in nodes.iter().enumerate() {
            let mut names = Vec::new();
            let mut members = Vec::new();
            refs_fn(self.node_def(*n), &mut names, &mut members);
            let is_seen = |to: &usize| in_library[*to] || !in_library[i];
            let named = names.iter().filter_map(|name| self.free_by_name.get(name.as_str()));
            edges[i].extend(named.filter_map(|&f| index_of.get(&NodeId::Free(f)).copied()).filter(is_seen));

            for name in members {
                let Some(methods) = methods_by_name.get(name.as_str()) else { continue };
                let file = self.core_file(*n);
                let all = *all_called.entry((name, in_library[i], file)).or_insert_with(|| {
                    // Other files see the built-in `Vector`, not the one in
                    // `std/core/vector.nz`.
                    let used = file.map(crate::link::core_files_used_by).unwrap_or_default();
                    let methods = methods.iter().filter(|m| self.core_file(**m).is_none_or(|f| used.contains(f)));
                    edges.push(methods.filter_map(|m| index_of.get(m).copied()).filter(is_seen).collect());
                    edges.len() - 1
                });
                edges[i].push(all);
            }
        }

        let groups = tarjan(edges.len(), &edges).into_iter();
        let groups = groups.map(|g| g.into_iter().filter_map(|i| nodes.get(i).copied()).collect::<Vec<_>>());
        groups.filter(|g| !g.is_empty()).collect()
    }

    /// The file in `std/core` that a method is from.
    pub(super) fn core_file(&self, n: NodeId) -> Option<&'static str> {
        let NodeId::Method(i) = n else { return None };
        crate::link::core_files().find(|f| self.method_defs[i].0.starts_with(f))
    }

    /// A built program works out a constant at each use, and the interpreter only once.
    pub(super) fn call_in_constant(&mut self, n: NodeId, span: &Span) {
        if self.is_told_in_constant() {
            return;
        }

        let help = self.let_in_place();
        self.told_in_constant();
        let def = self.node_def(n);
        let is_foreign = crate::rust_crates::is_foreign(def);
        let e = self.error("const-call", span, crate::constants::cannot_use(crate::link::short_name(&def.name)));
        e.help = Some(help);

        if is_foreign {
            e.label = Some(crate::constants::NOT_CONST.into());
            e.help = Some(crate::constants::MAKE_IN_MAIN.into());
        }
    }

    pub(super) fn node_scheme_ty(&mut self, n: NodeId, span: &Span) -> Ty {
        self.uses.push((span.clone(), outside::Use::Function(n)));
        let t = self.written_scheme_ty(n, span);
        self.with_walks(n, t, span)
    }

    /// The type `t` of a function, where `numbers: impl Iterator<Item = u32>` of a Rust one
    /// can be more than the Vector that is written there.
    pub(super) fn with_walks(&mut self, n: NodeId, t: Ty, span: &Span) -> Ty {
        let def = self.node_def(n);
        let mut t = t;

        for i in &def.walks {
            let Ty::Fn(params, _) = &mut t else { continue };
            let param = &mut params[i + def.receiver.is_some() as usize].ty;
            let Ty::Con(_, args) = self.resolve(param) else { continue };
            *param = self.fresh(Kind::Any, span);
            let (given, elem) = (param.clone(), args[0].clone());
            self.deferred.push(Deferred::Items { given, elem, is_for_rust: true, span: span.clone() });
        }

        t
    }

    fn written_scheme_ty(&mut self, n: NodeId, span: &Span) -> Ty {
        let s = self.node_ty[&n].clone();

        if self.node_def(n).is_ignorable {
            self.ignorable.insert(span.clone());
        }

        let is_refused = self.in_constant.is_some() && !self.node_def(n).is_const && !self.only_wraps(n);

        if is_refused {
            self.call_in_constant(n, span);
        }

        if self.checked.contains(&n) {
            self.note_left_open(n, &s);
            return self.instantiate(&s, span);
        }

        if is_refused {
            return Ty::Error;
        }

        // With every type written there is nothing to work out first, so a
        // call may pick its own type arguments, as after the check.
        let def = self.node_def(n);

        if def.ret.is_some() && def.params.iter().all(|p| p.ty.is_some()) {
            let s = self.generalize(&s.ty);
            return self.instantiate(&s, span);
        }

        debug_assert!(!self.is_waiting(n) || self.now.contains(&n), "`{}` is called before its check", def.name);
        // What is known already is for any `T`; the rest is worked out along
        // with this function.
        let mut params = Vec::new();
        self.free_params(&s.ty, &mut params);
        self.instantiate(&Scheme { params, ..s }, span)
    }

    /// `let put<T: Clone> (x: &T) all = all.push x.clone`: a call says what `all` is, and so its
    /// type is the same for every call. It can't have the `T`, which is another one each time.
    fn note_left_open(&mut self, n: NodeId, s: &Scheme) {
        let Ty::Fn(params, _) = &s.ty else { return };
        let def = self.node_def(n);
        let here: Vec<&Ty> = self.generics.iter().flat_map(|g| g.values()).collect();
        let own: Vec<u32> = s.params.iter().copied().filter(|p| !here.contains(&&Ty::Param(*p))).collect();

        if own.is_empty() {
            return;
        }

        for (p, t) in def.params.iter().zip(&params[def.receiver.is_some() as usize..]) {
            let mut open = Vec::new();
            self.free_vars(&t.ty, &mut open);

            if p.ty.is_none() && open.iter().any(|v| !s.vars.contains(v)) {
                self.left_open.push((p.pat.span.clone(), def.name.clone(), t.ty.clone(), own.clone()));
            }
        }
    }

    pub(super) fn check_left_open(&mut self) {
        let mut seen = HashSet::new();

        for (span, function, ty, own) in std::mem::take(&mut self.left_open) {
            let mut inside = Vec::new();
            self.free_params(&ty, &mut inside);
            let Some(p) = inside.iter().find(|p| own.contains(p)) else { continue };

            if !seen.insert(span.start) {
                continue;
            }

            let (param, ty) = (self.params[*p as usize].name.clone(), self.show(&ty));
            let e = self.error("annotation-needed", &span, "the type of this parameter isn't known");
            e.label = Some(format!("a `{ty}`, and only `{function}` knows the `{param}`"));
            e.help = Some(format!("write its type: `{ty}`, with a `&` or a `&mut` if a call lends it"));
        }
    }
}

/// Not a trait: the constraint on the `T` of an `Atomic<T>`.
pub(super) const ATOMIC: &str = "atomic";

pub const RACE_HELP: &str = "count in an `Atomic`, or change the item itself with `par for mut`";
