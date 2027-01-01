//! The places in a program that have a type, written or not.

use super::*;

/// How the type is written there.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    /// `let name: T = …`
    Name,
    /// `(name: T)`
    Parameter,
    /// `~(name: T)`
    Label,
    /// The type of a constant, whose value starts here.
    Constant(usize),
    /// `name<T>`: the type parameters of a function, not its type.
    Generics,
    /// The result of a function whose body starts here.
    Result(usize),
    /// An argument that `Deref` is followed for this often.
    Behind(usize),
}

pub struct Open {
    pub place: Place,
    pub span: Span,
    ty: Ty,
    is_main: bool,
    /// `T: Ord`: the type parameters that a function has already.
    pub generics: String,
    /// What says where the borrows in a result are. `ty` has none.
    written: Option<Type>,
}

/// Each place of a program without errors, in order, with its type. `names`
/// gives the name that a type has where it is used, and `borrows` the borrows
/// in the types of names, by where those are written. In a function that
/// `holes` has, what can't be known is `_`.
pub fn open_types(
    file: &File,
    borrows: &HashMap<usize, Type>,
    holes: &[Span],
    name: impl Fn(&Span, &str) -> Option<String>,
) -> Vec<(Open, String)> {
    let mut c = Checker::new();
    c.open = Some(Vec::new());
    c.check(file);
    let mut open = c.open.take().unwrap_or_default();
    open.sort_by_key(|o| o.span.start);
    // A type that can be any type gets the name of a type parameter.
    let (mut names, mut letters, mut outer) = (HashMap::new(), Vec::new(), 0..0);
    let mut all = Vec::new();

    for o in open {
        if o.place == Place::Generics && o.span.start >= outer.end {
            (letters, outer) = (Vec::new(), o.span.clone());
        }

        let has_holes = holes.iter().any(|hole| hole.contains(&o.span.start));

        if has_holes {
            c.leave_open(&o.ty, &mut names);
        }

        // Only a function signature can introduce a type parameter. A local
        // variable such as the error of isolated tasks may stay unknown.
        if o.place != Place::Generics {
            let mut vars = Vec::new();
            c.free_vars(&o.ty, &mut vars);
            if vars.iter().any(|v| !names.contains_key(v) && c.vars[*v as usize].kind != Kind::Float) {
                continue;
            }
        }

        let new = c.name_vars(&o.ty, &mut names, &mut letters);

        if o.is_main && o.place != Place::Generics {
            // With a written type it would take fewer errors than without.
            let takes_every_error =
                matches!(c.resolve(&o.ty), Ty::Con(n, of) if n == "Result" && c.resolve(&of[1]) == con("Error"));
            if takes_every_error {
                continue;
            }
        } else if o.is_main {
            // Its arguments are text if nothing else says what they are.
            names.values_mut().filter(|t| new.iter().any(|n| **t == con(n))).for_each(|t| *t = con("String"));
            continue;
        }

        let text = if o.place == Place::Generics {
            new.join(", ")
        } else {
            let ty = renamed(&c.subst_vars(&o.ty, &names), &|n| name(&o.span, n));
            // Nothing says whether it borrows its argument.
            let is_param = matches!(o.place, Place::Parameter | Place::Label);

            if has_holes && is_param && !matches!(ty, Ty::Fn(..)) && !is_number_like(&ty) {
                all.push((o, "_".into()));
                continue;
            }

            let found = borrows.get(&o.span.start);
            let written = o.written.as_ref().map(|t| type_of_fun(t, found));
            c.show(&written.as_ref().or(found).into_iter().fold(ty, |ty, written| c.with_borrows(ty, written)))
        };

        all.push((o, text));
    }

    all
}

/// What a `fun` says that it borrows.
pub fn borrows_of_closure(value: &Expr) -> Option<Type> {
    match &value.kind {
        ExprKind::Closure { types, unit, body, .. } => {
            let mut params: Vec<Type> = types.iter().map(|t| t.clone().unwrap_or(Type::Infer)).collect();

            if *unit {
                params.insert(0, Type::Infer);
            }

            Some(Type::Fn { params, ret: Box::new(borrows_of_closure(body).unwrap_or(Type::Infer)) })
        }
        ExprKind::Block(stmts) => match stmts.last() {
            Some(Stmt::Expr(e)) => borrows_of_closure(e),
            _ => None,
        },
        ExprKind::Move(value) => borrows_of_closure(value),
        _ => None,
    }
}

/// The type of a `fun` by its written parameters, with what was found out about the rest: each
/// borrow that its calls give, and the borrows in its result.
pub fn type_of_fun(written: &Type, found: Option<&Type>) -> Type {
    let (Type::Fn { params, ret }, Some(Type::Fn { params: given, ret: result })) = (written, found) else {
        return written.clone();
    };
    let is_given = |t: &Type, given: &Type| matches!((t, given), (Type::Infer, Type::Ref { .. }));
    let all = params.iter().enumerate();
    let params = all.map(|(i, t)| given.get(i).filter(|given| is_given(t, given)).unwrap_or(t)).cloned().collect();
    let ret = if matches!(**ret, Type::Infer) { result } else { ret };
    Type::Fn { params, ret: ret.clone() }
}

/// `.name` and `_ + 1` are closures without a written parameter.
pub(super) fn is_shorthand(p: &Pat) -> bool {
    matches!(&p.kind, PatKind::Bind { name, .. } if is_made_up(name))
}

fn is_number_like(ty: &Ty) -> bool {
    matches!(ty, Ty::Con(n, _) if INTS.contains(&n.as_str()) || ["f32", "f64", "bool", "char"].contains(&n.as_str()))
}

fn renamed(ty: &Ty, name: &impl Fn(&str) -> Option<String>) -> Ty {
    let all = |types: &[Ty]| types.iter().map(|t| renamed(t, name)).collect();

    match ty {
        Ty::Con(n, items) => Ty::Con(name(n).unwrap_or_else(|| n.clone()), all(items)),
        Ty::Tuple(items) => Ty::Tuple(all(items)),
        Ty::Fn(params, result) => {
            let params = params.iter().map(|p| FnParam { ty: renamed(&p.ty, name), ..p.clone() }).collect();
            Ty::Fn(params, Box::new(renamed(result, name)))
        }
        other => other.clone(),
    }
}

impl Checker<'_> {
    pub(super) fn note_open(&mut self, place: Place, span: &Span, ty: &Ty) {
        if let Some(open) = &mut self.open {
            open.push(Open {
                place,
                span: span.clone(),
                ty: ty.clone(),
                is_main: false,
                generics: String::new(),
                written: None,
            });
        }
    }

    pub(super) fn note_result(&mut self, def: &FnDef, ty: &Ty) {
        self.note_open(Place::Result(def.body.span.start), &def.span, ty);
        let item = || match self.self_ty.last()? {
            Ty::Con(of, _) if def.name == "next" => self.items.get(&(of.clone(), "Item".into())),
            _ => None,
        };
        let promised = || self.promised.get(&(def as *const _)).map(|v| &v.ret);
        let next = || Some(Type::Option(Box::new(item()?.1.clone())));
        let given = || borrows_of_closure(&def.body);
        let written = def.ret.clone().or_else(next).or_else(|| promised().cloned()).or_else(given);
        let is_main = self.is_main(def);

        if let Some(open) = self.open.as_mut().and_then(|all| all.last_mut()) {
            open.written = written;
            open.is_main = is_main;
        }
    }

    /// The last place is the parameter `n` of a method whose trait says what it borrows. The
    /// function itself doesn't show that when the borrow is of a number or another small value.
    pub(super) fn note_promised(&mut self, def: &FnDef, n: usize) {
        let Some(val) = self.promised.get(&(def as *const _)) else { return };

        if let Some(open) = self.open.as_mut().and_then(|all| all.last_mut()) {
            open.written = val.params.get(n).map(|p| p.ty.clone());
        }
    }

    /// The last place is a name for this value: a `fun` says in its parameters
    /// what it borrows.
    pub(super) fn note_borrows_of(&mut self, value: &Expr) {
        let written = borrows_of_closure(value);

        if let Some(open) = self.open.as_mut().and_then(|all| all.last_mut()) {
            open.written = written.or(open.written.take());
        }
    }

    /// The type with the borrows that the written one has. The rest of it can
    /// differ: `Self`, or another name for a type.
    fn with_borrows(&self, ty: Ty, written: &Type) -> Ty {
        let all = |types: Vec<Ty>, written: &[Type]| {
            types.into_iter().zip(written).map(|(t, w)| self.with_borrows(t, w)).collect()
        };

        match (ty, written) {
            (ty, Type::Ref { mutable, inner }) => {
                let ty = self.with_borrows(ty, inner);

                let inner = match ty {
                    Ty::Fn(..) => format!("({})", self.show(&ty)),
                    _ => self.show(&ty),
                };

                con(&crate::print::borrow_of(*mutable, inner))
            }
            (Ty::Con(n, items), Type::Path { args, .. }) if items.len() == args.len() => Ty::Con(n, all(items, args)),
            (Ty::Con(n, items), Type::Option(t)) if n == "Option" => Ty::Con(n, all(items, std::slice::from_ref(t))),
            (Ty::Tuple(items), Type::Tuple(written)) => Ty::Tuple(all(items, written)),
            // `()` is the one parameter of a function without any.
            (Ty::Fn(params, result), Type::Fn { params: written, ret })
                if params.len() == written.len() || written.is_empty() =>
            {
                let borrow = |(p, w): (FnParam, &Type)| FnParam { ty: self.with_borrows(p.ty, w), ..p };
                let params = match written.as_slice() {
                    [] => params,
                    written => params.into_iter().zip(written).map(borrow).collect(),
                };
                Ty::Fn(params, Box::new(self.with_borrows(*result, ret)))
            }
            (ty, _) => ty,
        }
    }

    pub(super) fn note_generics(&mut self, def: &FnDef, params: &[FnParam], result: &Ty) {
        let is_main = self.is_main(def);

        if let Some(open) = &mut self.open {
            let ty = Ty::Fn(params.to_vec(), Box::new(result.clone()));
            let bounds = |t: &String| def.bounds.iter().find(|b| b.param == *t).map_or(vec![], |b| b.traits.clone());
            let generic = |t: &String| match bounds(t).as_slice() {
                [] => t.clone(),
                traits => format!("{t}: {}", traits.join(" + ")),
            };
            let generics = def.generics.iter().map(generic).collect::<Vec<_>>().join(", ");
            open.push(Open { place: Place::Generics, span: def.span.clone(), ty, is_main, generics, written: None });
        }
    }

    fn leave_open(&self, ty: &Ty, names: &mut HashMap<u32, Ty>) {
        match self.resolve(ty) {
            Ty::Var(v) => drop(names.entry(v).or_insert_with(|| con("_"))),
            Ty::Con(_, items) | Ty::Tuple(items) => items.iter().for_each(|t| self.leave_open(t, names)),
            Ty::Fn(params, result) => {
                params.iter().map(|p| &p.ty).chain([&*result]).for_each(|t| self.leave_open(t, names))
            }
            Ty::Param(_) | Ty::Error => {}
        }
    }

    /// Names the types that can be any type, and gives the new names.
    fn name_vars(&self, ty: &Ty, names: &mut HashMap<u32, Ty>, letters: &mut Vec<String>) -> Vec<String> {
        match self.resolve(ty) {
            Ty::Var(v) if names.contains_key(&v) => vec![],
            Ty::Var(v) if self.vars[v as usize].kind == Kind::Float => {
                names.insert(v, con("f64"));
                vec![]
            }
            Ty::Var(v) => {
                let letter = self.free_letter(letters);
                names.insert(v, con(&letter));
                letters.push(letter.clone());
                vec![letter]
            }
            Ty::Con(_, items) | Ty::Tuple(items) => {
                items.iter().flat_map(|t| self.name_vars(t, names, letters)).collect()
            }
            Ty::Fn(params, result) => {
                let types = params.iter().map(|p| &p.ty).chain([&*result]);
                types.flat_map(|t| self.name_vars(t, names, letters)).collect()
            }
            Ty::Param(_) | Ty::Error => vec![],
        }
    }

    fn free_letter(&self, letters: &[String]) -> String {
        let is_free = |name: &String| !letters.contains(name) && !self.params.iter().any(|p| p.name == *name);
        let all = ('A'..='Z').map(String::from);
        all.chain((1..).map(|n| format!("T{n}"))).find(is_free).expect("an endless list")
    }
}
