//! What the checker's types are in the core, and which type arguments a call uses.

use super::*;
use crate::rust_crates::{copied_items, is_family, text_name, unnamed};

impl<'a> Lowerer<'a> {
    pub(super) fn is_copy(&self, t: &Ty) -> bool {
        match t {
            Ty::Unit
            | Ty::Bool
            | Ty::Char
            | Ty::Int(_)
            | Ty::Float(_)
            | Ty::Lanes(..)
            | Ty::Range(_)
            | Ty::Ref(_)
            | Ty::Ptr(..) => true,
            Ty::Option(t) => self.is_copy(t),
            Ty::Result(a, b) => self.is_copy(a) && self.is_copy(b),
            Ty::Tuple(ts) => ts.iter().all(|t| self.is_copy(t)),
            Ty::Named(n, args) if is_rust(t) => {
                let needed = self.crates.types.get(n).map(|t| t.copy_if.as_slice()).unwrap_or_default();
                let all_can = needed.iter().zip(args).all(|(needed, t)| !needed || self.is_copy(t));
                self.derives(n, "Copy") && all_can || copied_items(t).is_some_and(|t| self.is_copy(t))
            }
            // `Pair<T>` can be copied only if `T` can.
            Ty::Named(n, args) => self.derives(n, "Copy") && (self.marker(n) || args.iter().all(|t| self.is_copy(t))),
            _ => false,
        }
    }
    /// Type arguments used only to distinguish types occupy no space.
    pub(super) fn marker(&self, n: &str) -> bool {
        self.structs.get(n).is_some_and(|s| s.fields.iter().all(|(_, t)| !mentions(t, &s.generics)))
    }

    pub(super) fn deriving(&self, name: &str) -> &[String] {
        match (self.structs.get(name), self.enums.get(name)) {
            (Some(s), _) => &s.deriving,
            (_, Some(e)) => &e.deriving,
            _ => &[],
        }
    }
    pub(super) fn derives(&self, name: &str, tr: &str) -> bool {
        self.deriving(name).iter().any(|d| d == tr)
    }

    /// A checker type under the current type arguments.
    pub(super) fn ty(&mut self, t: &check::Ty) -> Ty {
        let subst = std::mem::take(&mut self.cx.subst);
        let r = self.ty_with(t, &subst);
        self.cx.subst = subst;
        r
    }
    pub(super) fn ty_with(&mut self, t: &check::Ty, s: &Subst) -> Ty {
        match t {
            check::Ty::Var(v) => s.vars.get(v).cloned().unwrap_or(Ty::Unit),
            check::Ty::Param(p) => match (s.params.get(p), self.t.param_items.get(p).cloned()) {
                (Some(t), _) => t.clone(),
                (None, Some((of, name))) => {
                    let of = self.ty_with(&check::Ty::Param(of), s);
                    self.item_of(&of, &name)
                }
                (None, None) => Ty::Unit,
            },
            check::Ty::Error => {
                self.notes.is_wrong = true;
                Ty::Unit
            }
            check::Ty::Tuple(ts) if ts.is_empty() => Ty::Unit,
            check::Ty::Tuple(ts) => {
                let ts: Vec<Ty> = ts.iter().map(|t| stored(self.ty_with(t, s))).collect();
                Ty::Tuple(ts)
            }
            check::Ty::Fn(ps, r) => {
                let mut ps: Vec<Ty> = ps.iter().map(|p| self.ty_with(&p.ty, s)).collect();

                if ps == [Ty::Unit] {
                    ps.clear();
                }

                function(ps, self.ty_with(r, s))
            }
            check::Ty::Con(n, args) => {
                // Nothing here says what the `S` of a `fmt::Layer<S>` is, but Rust can know it.
                let open = |a: &check::Ty| match a {
                    check::Ty::Var(v) if n.starts_with("Rust.") && !s.vars.contains_key(v) => Some(*v),
                    _ => None,
                };

                if self.is_used {
                    self.notes.open_types.extend(args.iter().filter_map(open));
                }

                let args: Vec<Ty> = args
                    .iter()
                    .map(|a| if open(a).is_some() { unnamed() } else { stored(self.ty_with(a, s)) })
                    .collect();
                self.named(n, args)
            }
        }
    }
    pub(super) fn named(&mut self, n: &str, mut args: Vec<Ty>) -> Ty {
        let mut next = || if args.is_empty() { bx(Ty::Unit) } else { bx(args.remove(0)) };

        match n {
            "bool" => Ty::Bool,
            "char" => Ty::Char,
            "f32" => Ty::Float("f32"),
            "f64" => Ty::Float("f64"),
            "String" | "str" => Ty::Str,
            "Error" | "Io.Error" => Ty::Error,
            "Vector" => Ty::Vector(next()),
            "Map" => {
                let (key, value) = (next(), next());

                if !self.lacks(crate::link::CORE_MAP) {
                    self.named(crate::link::CORE_MAP, vec![(*key).clone(), (*value).clone()]);
                }

                Ty::Map(key, value)
            }
            "Range" => Ty::Range(next()),
            "Atomic" => Ty::Atomic(next()),
            ast::ASYNC => Ty::Future(next()),
            ast::LAZY => Ty::Lazy(next()),
            "Tasks" => Ty::Tasks(next()),
            "MutPtr" => Ty::Ptr(next(), true),
            "ConstPtr" => Ty::Ptr(next(), false),
            "Option" => Ty::Option(next()),
            "Result" => Ty::Result(next(), next()),
            "Box" => *next(),
            _ if text_name(n).is_some() => Ty::Named(n.to_string(), args),
            _ => {
                if let Some(i) = INTS.iter().find(|i| **i == n) {
                    return Ty::Int(i);
                }

                if let Some((of, count)) = lanes(n) {
                    return Ty::Lanes(of, count);
                }

                let t = Ty::Named(n.to_string(), args);

                if !crate::rust_crates::is_number(n) && self.notes.types.add(&t, self.is_exact) {
                    self.note_type(&t, self.is_exact);
                }

                t
            }
        }
    }
    /// The program has this type, and those of its fields.
    pub(super) fn note_type(&mut self, t: &Ty, is_exact: bool) {
        if !self.known_types.insert(t.clone()) {
            return;
        }

        self.types.push(t.clone());
        self.say_of_type(|l| {
            let before = std::mem::replace(&mut l.is_exact, is_exact);
            l.variants(t);

            // Who has a value of it sees its parts like those of any other type.
            if std::mem::take(&mut l.is_exact) {
                l.variants(t);
            }

            l.is_exact = before;

            if let Ty::Named(n, args) = t {
                if n.starts_with("Rust.") {
                    l.need_twins_in(args);
                }
            }
        });
    }
    /// What is said about a type doesn't depend on the function that looks at it first.
    fn say_of_type<T>(&mut self, look: impl FnOnce(&mut Self) -> T) -> T {
        let of_function = std::mem::take(&mut self.notes);
        let found = look(self);
        let of_type = std::mem::replace(&mut self.notes, of_function);
        self.of_types.add(of_type);
        found
    }
    /// What the `impl` for the type `of` says its `Item` is.
    pub(super) fn item_of(&mut self, of: &Ty, name: &str) -> Ty {
        let (tn, args) = match of {
            Ty::Named(n, args) => (n.as_str(), args.clone()),
            _ => (builtin_name(of).unwrap_or_default(), builtin_args(of)),
        };

        let Some((imp, ty)) = self.t.items.get(&(tn.to_string(), name.to_string())).copied() else { return Ty::Unit };
        let names = check::impl_args(imp).zip(args).chain([("Self".into(), of.clone())]).collect();
        self.written(ty, &names)
    }
    /// A written type, for the fields of `Ty::Named`.
    pub(super) fn written(&mut self, t: &Type, generics: &HashMap<String, Ty>) -> Ty {
        match t {
            Type::Path { segments, args } => {
                let n = segments.join(".");

                if let Some(t) = generics.get(&n) {
                    return t.clone();
                }

                if let Some(t) = generics.get(&segments[0]) {
                    return segments[1..].iter().fold(t.clone(), |t, name| self.item_of(&t, name));
                }

                let args = self.in_brackets(&n, |l| args.iter().map(|a| l.written(a, generics)).collect());

                if matches!(n.as_str(), "Rc" | "Arc") {
                    self.unsupported(&(0..0), "`Rc` and `Arc`");
                }

                self.named(&n, args)
            }
            Type::Ref { mutable: true, inner } => place_of(self.written(inner, generics)),
            Type::Ref { inner, .. } => {
                let t = self.written(inner, generics);
                self.lent(t)
            }
            Type::Dyn(name) => self.named(&dyn_type(name), vec![]),
            Type::Ptr { mutable, inner } => Ty::Ptr(bx(self.written(inner, generics)), *mutable),
            Type::Tuple(ts) if ts.is_empty() => Ty::Unit,
            Type::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| self.written(t, generics)).collect()),
            Type::Array { elem, .. } | Type::Slice(elem) => vector(self.written(elem, generics)),
            Type::Option(t) => option(self.written(t, generics)),
            Type::Fn { params, ret } => {
                let mut ps: Vec<_> = params.iter().map(|p| self.written(p, generics)).collect();

                if ps == [Ty::Unit] {
                    ps.clear();
                }

                function(ps, self.written(ret, generics)).stored()
            }
            Type::Infer => {
                self.unsupported(&(0..0), "a function stored in another value");
                Ty::Unit
            }
        }
    }
    /// The variants of an enum type, or a struct as one variant.
    pub(super) fn variants(&mut self, t: &Ty) -> Vec<Variant> {
        #[cfg(test)]
        TYPE_STEPS.set(TYPE_STEPS.get() + 1);
        let one = |name: &str, t: &Ty| Variant {
            name: name.into(),
            record: false,
            fields: vec![Field { name: "0".into(), ty: t.clone(), boxed: false }],
        };

        match t {
            Ty::Option(x) => {
                return vec![one("Some", x), Variant { name: "None".into(), record: false, fields: vec![] }]
            }
            Ty::Result(x, y) => return vec![one("Ok", x), one("Err", y)],
            _ => {}
        }

        if is_rust(t) {
            return self.rust_variants(t);
        }

        let Ty::Named(n, args) = t else { return vec![] };
        let key = (t.clone(), self.is_exact);

        if let Some(cached) = self.variants_cache.get(&key) {
            return cached.clone();
        }

        let raw: Vec<(String, bool, Vec<(String, &'a Type)>)>;
        let generics: Vec<String>;

        if let Some(s) = self.structs.get(n) {
            let s: &'a StructDef = s;
            generics = s.generics.clone();
            raw = vec![(n.clone(), true, s.fields.iter().map(|(n, t)| (n.clone(), t)).collect())];
        } else if let Some(e) = self.enums.get(n) {
            let e: &'a EnumDef = e;
            generics = e.generics.clone();
            raw = e
                .variants
                .iter()
                .map(|v| {
                    let is_record = matches!(v.payload, VariantPayload::Record(_));
                    (v.name.clone(), is_record, super::borrows::payload(&v.payload))
                })
                .collect();
        } else {
            return vec![];
        }

        let is_generic = !generics.is_empty();
        let map: HashMap<String, Ty> = generics.into_iter().zip(args.iter().cloned()).collect();
        let result: Vec<Variant> = raw
            .into_iter()
            .map(|(name, record, fields)| Variant {
                name,
                record,
                fields: fields
                    .into_iter()
                    .map(|(name, ft)| {
                        let ty = self.say_of_type(|l| l.written(ft, &map));
                        let mut boxed = if is_generic {
                            self.contains(&ty, n, &mut HashSet::new())
                        } else {
                            self.contains_in_scc(&ty, n)
                        };

                        if let (Ty::Map(_, value), true) = (&ty, self.enums.contains_key(n)) {
                            boxed = self.contains(value, n, &mut HashSet::new());
                        }

                        Field { name, ty, boxed }
                    })
                    .collect(),
            })
            .collect();
        self.variants_cache.insert(key, result.clone());
        result
    }
    /// Uses precomputed inline-containment SCCs so non-generic mutual cycles
    /// are checked in O(1) instead of re-walking the type graph per field.
    fn contains_in_scc(&mut self, t: &Ty, target: &str) -> bool {
        if self.inline_sccs.is_none() {
            self.inline_sccs = Some(self.build_inline_sccs());
        }

        let (struct_scc, all_scc) = self.inline_sccs.as_ref().unwrap();
        let scc = if self.structs.contains_key(target) { struct_scc } else { all_scc };
        self.contains_via_scc(t, target, scc)
    }
    fn contains_via_scc(&self, t: &Ty, target: &str, scc: &HashMap<String, usize>) -> bool {
        match t {
            Ty::Option(t) => self.contains_via_scc(t, target, scc),
            Ty::Result(a, b) => self.contains_via_scc(a, target, scc) || self.contains_via_scc(b, target, scc),
            Ty::Tuple(ts) => ts.iter().any(|t| self.contains_via_scc(t, target, scc)),
            Ty::Named(n, args) => {
                if n == target {
                    return true;
                }

                if self.enums.contains_key(n) && self.structs.contains_key(target) {
                    return false;
                }

                if let (Some(a), Some(b)) = (scc.get(n), scc.get(target)) {
                    if a == b {
                        return true;
                    }
                }

                !self.marker(n) && args.iter().any(|a| self.contains_via_scc(a, target, scc))
            }
            _ => false,
        }
    }
    fn build_inline_sccs(&self) -> (HashMap<String, usize>, HashMap<String, usize>) {
        let mut struct_edges: HashMap<String, Vec<String>> = HashMap::new();
        let mut all_edges: HashMap<String, Vec<String>> = HashMap::new();

        for (name, s) in &self.structs {
            let mut targets = Vec::new();
            s.fields.iter().for_each(|(_, f)| written_inline_targets(f, &mut targets));
            let struct_targets = targets.iter().filter(|n| !self.enums.contains_key(*n)).cloned().collect();
            struct_edges.insert(name.clone(), struct_targets);
            all_edges.insert(name.clone(), targets);
        }

        for (name, e) in &self.enums {
            let mut targets = Vec::new();

            for v in &e.variants {
                match &v.payload {
                    VariantPayload::None => {}
                    VariantPayload::Tuple(ts) => ts.iter().for_each(|f| written_inline_targets(f, &mut targets)),
                    VariantPayload::Record(fs) => fs.iter().for_each(|(_, f)| written_inline_targets(f, &mut targets)),
                }
            }

            all_edges.insert(name.clone(), targets);
        }

        (kosaraju_sccs(&struct_edges), kosaraju_sccs(&all_edges))
    }
    /// Does a value of type `t` hold a `target` inline?
    pub(super) fn contains(&self, t: &Ty, target: &str, seen: &mut HashSet<String>) -> bool {
        #[cfg(test)]
        TYPE_STEPS.set(TYPE_STEPS.get() + 1);
        match t {
            Ty::Option(t) => self.contains(t, target, seen),
            Ty::Result(a, b) => self.contains(a, target, seen) || self.contains(b, target, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.contains(t, target, seen)),
            Ty::Named(n, args) => {
                if n == target {
                    return true;
                }

                // An enum on the way to a struct already has a box of its own.
                let is_boxed = self.enums.contains_key(n) && self.structs.contains_key(target);

                if is_boxed || !seen.insert(n.clone()) {
                    return false;
                }

                let mut fields: Vec<&Type> = Vec::new();

                if let Some(s) = self.structs.get(n) {
                    fields.extend(s.fields.iter().map(|f| &f.1));
                } else if let Some(e) = self.enums.get(n) {
                    for v in &e.variants {
                        match &v.payload {
                            VariantPayload::None => {}
                            VariantPayload::Tuple(ts) => fields.extend(ts),
                            VariantPayload::Record(fs) => fields.extend(fs.iter().map(|f| &f.1)),
                        }
                    }
                }

                !self.marker(n) && args.iter().any(|a| self.contains(a, target, seen))
                    || fields.iter().any(|f| self.written_contains(f, target, seen))
            }
            _ => false,
        }
    }
    pub(super) fn written_contains(&self, t: &Type, target: &str, seen: &mut HashSet<String>) -> bool {
        match t {
            Type::Path { segments, args } => {
                let n = segments.join(".");

                match n.as_str() {
                    "Vector" | "Map" => false,
                    "Option" | "Result" | "Box" => args.iter().any(|a| self.written_contains(a, target, seen)),
                    _ => {
                        self.contains(&Ty::Named(n, vec![]), target, seen)
                            || args.iter().any(|a| self.written_contains(a, target, seen))
                    }
                }
            }
            Type::Tuple(ts) => ts.iter().any(|t| self.written_contains(t, target, seen)),
            Type::Option(t) => self.written_contains(t, target, seen),
            _ => false,
        }
    }

    /// Learn type arguments by comparing a function's type with an actual one.
    pub(super) fn learn(&self, scheme: &check::Ty, actual: &Ty, s: &mut Subst) {
        self.learn_inside(scheme, actual.strip(), s);
    }
    /// A borrow inside another value is a part of its type.
    pub(super) fn learn_inside(&self, scheme: &check::Ty, actual: &Ty, s: &mut Subst) {
        match (scheme, actual) {
            (check::Ty::Var(v), a) => {
                s.vars.entry(*v).or_insert_with(|| a.clone());
            }
            (check::Ty::Param(p), a) => {
                s.params.entry(*p).or_insert_with(|| a.clone());
            }
            (_, Ty::Ref(a) | Ty::RefMut(a)) => self.learn(scheme, a, s),
            // It follows from the others.
            (check::Ty::Con(name, _), _) if is_family(name) => {}
            (check::Ty::Con(_, args), a) => {
                let actual: Vec<&Ty> = match a {
                    Ty::Vector(t) | Ty::Range(t) | Ty::Option(t) | Ty::Ptr(t, _) => vec![t],
                    Ty::Future(t) | Ty::Tasks(t) | Ty::Lazy(t) => vec![t],
                    Ty::Map(a, b) | Ty::Result(a, b) => vec![a, b],
                    Ty::Named(_, ts) => ts.iter().collect(),
                    _ => vec![],
                };

                for (x, y) in args.iter().zip(actual) {
                    self.learn_inside(x, y, s);
                }
            }
            (check::Ty::Tuple(xs), Ty::Tuple(ys)) => xs.iter().zip(ys).for_each(|(x, y)| self.learn_inside(x, y, s)),
            (check::Ty::Fn(..), Ty::Stored(f)) => self.learn_inside(scheme, f, s),
            (check::Ty::Fn(ps, r), Ty::Fn(qs, q)) => {
                ps.iter().zip(qs).for_each(|(p, q)| self.learn(&p.ty, q, s));
                self.learn_inside(r, q, s);
            }
            _ => {}
        }
    }
    pub(super) fn type_of(&mut self, e: E<'a>) -> Ty {
        self.at = e.span.clone();

        let types = Rc::clone(&self.types_of);
        types.get(&(e as *const _)).map_or(Ty::Unit, |t| self.ty(t))
    }
}

/// The name that an `impl` for a built-in type has it under.
pub(super) fn builtin_name(t: &Ty) -> Option<&'static str> {
    Some(match t {
        Ty::Vector(_) => "Vector",
        Ty::Map(..) => "Map",
        Ty::Str => "String",
        Ty::Option(_) => "Option",
        Ty::Result(..) => "Result",
        Ty::Int(n) | Ty::Float(n) => n,
        Ty::Bool => "bool",
        Ty::Char => "char",
        _ => return None,
    })
}
fn builtin_args(t: &Ty) -> Vec<Ty> {
    match t {
        Ty::Vector(t) | Ty::Option(t) => vec![(**t).clone()],
        Ty::Map(a, b) | Ty::Result(a, b) => vec![(**a).clone(), (**b).clone()],
        _ => vec![],
    }
}

/// It borrows the functions it is called with, and gives away the one it returns.
fn function(params: Vec<Ty>, ret: Ty) -> Ty {
    let lent = |t: Ty| match t {
        Ty::Stored(t) => t.by_ref(),
        Ty::Fn(..) => t.by_ref(),
        t => t,
    };
    Ty::Fn(params.into_iter().map(lent).collect(), bx(ret.stored()))
}
/// A value inside another one owns its functions and borrows its `dyn`s.
fn stored(t: Ty) -> Ty {
    match &t {
        Ty::Named(n, _) if is_dyn(n) => t.by_ref(),
        _ => t.stored(),
    }
}

fn written_inline_targets(t: &Type, out: &mut Vec<String>) {
    match t {
        Type::Path { segments, args } => {
            let n = segments.join(".");

            match n.as_str() {
                "Vector" | "Map" => {}
                "Option" | "Result" | "Box" => args.iter().for_each(|a| written_inline_targets(a, out)),
                _ => {
                    out.push(n);
                    args.iter().for_each(|a| written_inline_targets(a, out));
                }
            }
        }
        Type::Tuple(ts) => ts.iter().for_each(|t| written_inline_targets(t, out)),
        Type::Option(t) => written_inline_targets(t, out),
        _ => {}
    }
}

/// Iterative Kosaraju's algorithm for strongly connected components.
fn kosaraju_sccs(edges: &HashMap<String, Vec<String>>) -> HashMap<String, usize> {
    let mut visited: HashSet<&str> = HashSet::new();
    let mut order: Vec<&str> = Vec::with_capacity(edges.len());

    for start in edges.keys() {
        if !visited.insert(start.as_str()) {
            continue;
        }

        let mut stack: Vec<(&str, usize)> = vec![(start.as_str(), 0)];

        while let Some((node, idx)) = stack.last_mut() {
            let neighbors = edges.get(*node).map(Vec::as_slice).unwrap_or(&[]);

            if *idx < neighbors.len() {
                let next = neighbors[*idx].as_str();
                *idx += 1;

                if edges.contains_key(next) && visited.insert(next) {
                    stack.push((next, 0));
                }
            } else {
                order.push(*node);
                stack.pop();
            }
        }
    }

    let mut reverse: HashMap<&str, Vec<&str>> = HashMap::new();

    for (u, vs) in edges {
        for v in vs {
            if edges.contains_key(v.as_str()) {
                reverse.entry(v.as_str()).or_default().push(u.as_str());
            }
        }
    }

    let mut comp: HashMap<String, usize> = HashMap::new();
    let mut id = 0;

    while let Some(start) = order.pop() {
        if comp.contains_key(start) {
            continue;
        }

        let mut stack = vec![start];
        comp.insert(start.to_string(), id);

        while let Some(node) = stack.pop() {
            if let Some(prevs) = reverse.get(node) {
                for &prev in prevs {
                    if !comp.contains_key(prev) {
                        comp.insert(prev.to_string(), id);
                        stack.push(prev);
                    }
                }
            }
        }

        id += 1;
    }

    comp
}

// For each thread, because other tests run at the same time.
#[cfg(test)]
thread_local! {
    static TYPE_STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::TYPE_STEPS;

    fn mutual_types_program(n: usize) -> String {
        let mut s = String::new();

        for i in 0..n {
            let next = (i + 1) % n;
            s.push_str(&format!("struct T{i}\n  next: T{next}?\n\n"));
        }

        s.push_str("let main () =\n  let a = T0 { next: None }\n  print a.next.is_none\n");
        s
    }

    fn steps_for(n: usize) -> usize {
        let source = mutual_types_program(n);
        TYPE_STEPS.set(0);
        let built = crate::build::to_rust("main.nz", &source).unwrap_or_else(|_| panic!("mutual types should lower"));
        let steps = TYPE_STEPS.get();
        assert!(built.source.contains("Box<"), "mutual cycle fields must stay boxed");
        steps
    }

    #[test]
    fn mutual_types_scale_linearly() {
        let small = steps_for(100);
        let large = steps_for(200);
        assert!(small > 0, "the work isn't counted on this thread");
        assert!(
            large <= small * 3,
            "lowering mutual types grew faster than linear: N=100 took {small} steps, N=200 took {large} steps"
        );
    }
}
