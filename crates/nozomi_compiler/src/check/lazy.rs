//! `orders.lazy.filter .is_active`: the steps of a chain as a value, which run when something
//! asks for the items.

use super::*;
use crate::prelude::gives_steps;

/// The expressions that give a lazy chain, and those whose chain has a place to go.
#[derive(Default)]
pub(super) struct Chains<'a> {
    made: Vec<(&'a Expr, Ty)>,
    taken: HashSet<*const Expr>,
    /// The functions that are called right there.
    called: HashSet<*const Expr>,
    /// The arguments for a parameter whose type isn't known yet: of which function, and its number.
    given: Vec<(&'a Expr, NodeId, usize)>,
}

impl<'a> Checker<'a> {
    /// `orders.lazy`, and the methods of such a chain: its steps give a chain again.
    pub(super) fn lazy_member(&mut self, t: &Ty, name: &str, span: &Span) -> Option<Ty> {
        let Ty::Con(of, args) = t else { return None };
        let lazy = |item: Ty| Ty::Con(LAZY.into(), vec![item]);

        if !self.is_chain(t) {
            let can_start = matches!(of.as_str(), "Vector" | "Map") || self.has_items(t);
            return (name == "lazy" && can_start).then(|| lazy(self.elem_type(t, span)));
        }

        if matches!(name, "lazy" | "clone") {
            return Some(t.clone());
        }

        if !self.is_iterator_method(name) {
            let help = match name {
                "len" => "`.count` runs the steps, and counts the items",
                _ => "`.collect` runs the steps, and makes a Vector of the items",
            };
            let message = format!("a `{}` has no `{name}`", self.show(t));
            self.error("type-mismatch", span, message).help = Some(help.into());
            return Some(Ty::Error);
        }

        let given = self.member(&Ty::Con("Vector".into(), args.clone()), name, span);
        let is_step = gives_steps(name);
        let made = |t: Ty| match t {
            Ty::Con(n, args) if is_step && n == "Vector" => Ty::Con(LAZY.into(), args),
            t => t,
        };
        Some(match given {
            Ty::Fn(params, ret) => Ty::Fn(params, made(*ret).into()),
            t => made(t),
        })
    }

    pub(super) fn note_chain(&mut self, e: &'a Expr, t: &Ty) {
        // What it is can come out later.
        if matches!(t, Ty::Var(_) | Ty::Fn(..)) || self.is_chain(t) {
            self.chains.made.push((e, t.clone()));
        }
    }

    /// What is around `e` knows what to do with a lazy chain.
    pub(super) fn takes_chain(&mut self, e: &'a Expr) {
        self.chains.taken.insert(e);
    }

    /// A call of `f`, which can have parameters for lazy chains. `piped` is the first argument.
    pub(super) fn gives_chains(&mut self, f: &'a Expr, ft: &Ty, piped: Option<&'a Expr>, args: &'a [Arg]) {
        self.chains.called.insert(f);
        let Ty::Fn(params, _) = self.resolve(ft) else { return };
        let mut places = (0..params.len()).filter(|&i| params[i].label.is_none());
        let mut given = Vec::new();

        if let Some(x) = piped {
            given.push((x, places.next()));
        }

        for a in args {
            let labelled = || params.iter().position(|p| p.label == a.label);
            given.push((&a.value, if a.label.is_none() { places.next() } else { labelled() }));
        }

        for (x, i) in given.into_iter().filter_map(|(x, i)| Some((x, i?))) {
            match (self.resolve(&params[i].ty), &f.kind) {
                (Ty::Var(_), ExprKind::Name(name)) => {
                    let function = self.free_by_name.get(name.as_str()).map(|&n| NodeId::Free(n));
                    self.chains.given.extend(function.map(|n| (x, n, i)));
                }
                (t, _) if self.is_chain(&t) => self.takes_chain(x),
                _ => {}
            }
        }
    }

    /// The result of a function can be a lazy chain.
    pub(super) fn returns_chain(&mut self, body: &'a Expr) {
        self.takes_chain(body);

        if let ExprKind::Block(stmts) = &body.kind {
            if let Some(Stmt::Expr(last)) = stmts.last() {
                self.returns_chain(last);
            }
        }
    }

    /// The written type of a parameter, a result or a name. All of it can be a `Lazy<T>`, but
    /// no part of it.
    pub(super) fn whole_type(&mut self, t: &Type, params: &HashMap<String, Ty>, span: &Span) -> Ty {
        match t {
            Type::Path { segments, args } if *segments == [LAZY] && args.len() == 1 => {
                Ty::Con(LAZY.into(), vec![self.conv_type(&args[0], params, span)])
            }
            t => self.conv_type(t, params, span),
        }
    }

    /// Rust has no name for the type of the steps. So a chain can be in a name, and go into a
    /// function and out of it, but not into another value.
    pub(super) fn check_chains(&mut self) {
        let Chains { made, mut taken, called, given } = std::mem::take(&mut self.chains);

        for (x, function, i) in given {
            if matches!(&self.node_ty[&function].ty, Ty::Fn(params, _) if params.get(i).is_some_and(|p| self.is_chain(&p.ty)))
            {
                taken.insert(x);
            }
        }

        for (e, t) in made {
            let has_place = match self.resolve(&t) {
                _ if self.is_chain(&t) => taken.contains(&(e as *const _)),
                t @ Ty::Fn(..) => called.contains(&(e as *const _)) || !self.has_chain(&t),
                _ => true,
            };

            // Looking through all that nothing uses for each chain would take long in a large program.
            if has_place {
                continue;
            }

            // A chain that nothing uses gets another error.
            let is_ignored = self.ignored.iter().any(|(span, ..)| *span == e.span);

            if !is_ignored && !self.errors.iter().any(|other| other.span == e.span) {
                self.no_chain_here(&e.span);
            }
        }
    }

    /// The type `t` of a function. The ones that others call by a trait, from C or as a future have
    /// a fixed type in Rust.
    pub(super) fn check_chain_passed(&mut self, def: &FnDef, t: &Ty, is_of_trait: bool) {
        let Ty::Fn(params, ret) = t else { return };
        let ret = match self.resolve(ret) {
            Ty::Con(n, mut given) if n == ASYNC => given.remove(0),
            t => t,
        };
        let why = match def {
            _ if is_of_trait => "a method of a trait",
            def if def.is_async => "an `async` function",
            def if def.is_c => "a function of C",
            def if self.is_main(def) => "`main`",
            _ => return,
        };
        let how = match params.iter().any(|p| self.is_chain(&p.ty)) {
            true => "take",
            false if self.is_chain(&ret) => "give",
            false => return,
        };

        if !self.errors.iter().any(|e| e.span == def.span) {
            let error = self.error("unsupported", &def.span, format!("{why} can't {how} a lazy chain yet"));
            error.help = Some("make a Vector of its items with `.collect`".into());
        }
    }

    pub(super) fn no_chain_here(&mut self, span: &Span) {
        let error = self.error("unsupported", span, "a lazy chain can't go here yet");
        error.help = Some("keep it in a `let`, or make a Vector of its items with `.collect`".into());
    }

    pub(super) fn is_chain(&self, t: &Ty) -> bool {
        matches!(self.resolve(t), Ty::Con(n, items) if n == LAZY && items.len() == 1)
    }

    /// Is there a lazy chain in this type?
    pub(super) fn has_chain(&self, t: &Ty) -> bool {
        match self.resolve(t) {
            t if self.is_chain(&t) => true,
            Ty::Con(_, items) | Ty::Tuple(items) => items.iter().any(|t| self.has_chain(t)),
            Ty::Fn(params, result) => params.iter().any(|p| self.has_chain(&p.ty)) || self.has_chain(&result),
            Ty::Var(_) | Ty::Param(_) | Ty::Error => false,
        }
    }
}
