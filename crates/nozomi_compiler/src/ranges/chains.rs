//! Bounds for the items and length of a chain over a fixed range.
use super::*;

#[derive(Clone)]
enum Bound {
    Number(Range),
    Tuple(Vec<Bound>),
    Items(Box<Bound>, i128),
}

impl Bound {
    fn number(self) -> Option<Range> {
        if let Self::Number(r) = self {
            Some(r)
        } else {
            None
        }
    }

    fn items(self) -> Option<(Bound, i128)> {
        if let Self::Items(item, n) = self {
            Some((*item, n))
        } else {
            None
        }
    }
}

pub(super) fn prove(body: &mut Expr, names: &Names) {
    Chains { names, fixed: HashMap::new() }.visit(body);
}

struct Chains<'a> {
    names: &'a Names,
    fixed: HashMap<String, Bound>,
}

impl Chains<'_> {
    fn visit(&mut self, e: &mut Expr) {
        if let Kind::Block(stmts, _) = &mut e.kind {
            for s in stmts {
                if let Stmt::Let { pat, value, else_: None } = s {
                    if let Some(b) = self.bound(value) {
                        self.bind(pat, b);
                    }
                }
            }
        }

        if let Kind::Std(name @ "items.sum", xs) = &mut e.kind {
            if let Some((Bound::Number((lo, hi)), n)) = self.bound(&mut xs[0]).and_then(Bound::items) {
                // Any prefix, including the empty one, may have up to n items.
                let sum = arith(BinOp::Mul, (lo, hi), (0, n));

                if sum.zip(range_of(&e.ty)).is_some_and(|(r, ty)| within(r, ty)) {
                    *name = "items.sum_fits";
                }
            }
        }

        if let Kind::Std(name @ "steps.zip_in_turn", xs) = &mut e.kind {
            // Rust's zip can skip a step when the other side runs out.
            if xs.iter_mut().all(|x| self.bound(x).is_some() && harmless(x)) {
                *name = "steps.zip";
            }
        }

        e.parts(&mut |x| self.visit(x));
    }

    fn remember(&mut self, name: &str, b: Bound) {
        if !self.names.assigned.contains(name) && !self.names.shared.contains(name) {
            self.fixed.insert(name.to_owned(), b);
        }
    }

    fn bind(&mut self, pat: &Pat, b: Bound) {
        match (pat, b) {
            (Pat::Bind(name, ..), b) => self.remember(name, b),
            (Pat::Tuple(_, ps), Bound::Tuple(bs)) => {
                for (p, b) in ps.iter().zip(bs) {
                    self.bind(p, b);
                }
            }
            _ => {}
        }
    }

    fn bound(&mut self, e: &mut Expr) -> Option<Bound> {
        use Bound::*;

        match &mut e.kind {
            Kind::Int(n) => {
                let n = n.to_string().parse().ok()?;
                Some(Number((n, n)))
            }
            Kind::Local(name) => self.fixed.get(name).cloned(),
            Kind::Copy(x) | Kind::Move(x) | Kind::Ref(x) => self.bound(x),
            Kind::Tuple(xs) => xs.iter_mut().map(|x| self.bound(x)).collect::<Option<_>>().map(Tuple),
            Kind::Arith(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul), a, b, fits) => {
                let r = arith(*op, self.bound(a)?.number()?, self.bound(b)?.number()?)?;

                if !within(r, range_of(&e.ty)?) {
                    return None;
                }

                *fits = true;
                Some(Number(r))
            }
            Kind::Range(a, b, inclusive) => {
                range_of(&a.ty)?;
                let lo = self.bound(a)?.number()?.0;
                let hi = self.bound(b)?.number()?.1 - i128::from(!*inclusive);
                (lo <= hi).then(|| Items(Box::new(Number((lo, hi))), hi - lo + 1))
            }
            Kind::Std(
                "items.range"
                | "items.collect"
                | "items.copied"
                | "steps.filter_copied"
                | "steps.inspect_copied"
                | "steps.reversed",
                xs,
            ) => self.bound(&mut xs[0]),
            Kind::Std("steps.zip" | "steps.zip_in_turn", xs) => {
                let (a, n) = self.bound(&mut xs[0])?.items()?;
                let (b, m) = self.bound(&mut xs[1])?.items()?;
                Some(Items(Box::new(Tuple(vec![a, b])), n.min(m)))
            }
            Kind::Std("steps.map", xs) => {
                let (item, n) = self.bound(&mut xs[0])?.items()?;
                let Kind::Closure { params, body, .. } = &mut xs[1].kind else { return None };
                let [(name, _)] = params.as_slice() else { return None };
                self.remember(name, item);
                Some(Items(Box::new(self.bound(body)?), n))
            }
            Kind::Block(stmts, Some(last)) => {
                for s in stmts {
                    let Stmt::Let { pat, value, else_: None } = s else { return None };
                    let b = self.bound(value)?;
                    self.bind(pat, b);
                }

                self.bound(last)
            }
            _ => None,
        }
    }
}

fn harmless(e: &Expr) -> bool {
    match &e.kind {
        Kind::Std("items.copied", _) | Kind::Local(_) | Kind::Int(_) => true,
        Kind::Copy(x) | Kind::Closure { body: x, .. } => harmless(x),
        Kind::Std("steps.map", xs) => xs.iter().all(harmless),
        Kind::Arith(_, a, b, true) => harmless(a) && harmless(b),
        Kind::Block(stmts, Some(last)) => {
            stmts.iter().all(|s| matches!(s, Stmt::Let { value, else_: None, .. } if harmless(value))) && harmless(last)
        }
        _ => false,
    }
}
