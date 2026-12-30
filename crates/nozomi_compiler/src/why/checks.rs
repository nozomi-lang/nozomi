//! The overflow and index checks that `ranges.rs` leaves in a function, and why.

use super::{text, walk, Found, Node};
use crate::ast::{BinOp, Span};
use crate::core::{is_changed_part, Expr, Function, Kind, Program, Stmt, Ty};
use crate::link::Sources;
use crate::ranges::{arith, range_of, within, Index, Notes, Number, Range};
use nozomi_syntax::table::{HashMap, New};

pub(super) fn find(f: &Function, notes: Option<&Notes>, sources: &Sources, program: &Program) -> Vec<Found> {
    let empty = Notes::default();
    let notes = notes.unwrap_or(&empty);
    let mut finder = Finder { found: vec![], in_loop: false, in_blocks: HashMap::new(), notes, sources, program };

    walk(&mut f.body.clone(), false, &mut |node, in_loop| {
        finder.in_loop = in_loop;
        finder.see(node);
    });

    finder.found
}

struct Finder<'a> {
    found: Vec<Found>,
    in_loop: bool,
    /// The steps that `change_all` only checks for large numbers, and the largest one without.
    in_blocks: HashMap<Span, i128>,
    notes: &'a Notes,
    sources: &'a Sources,
    program: &'a Program,
}

impl Finder<'_> {
    fn see(&mut self, node: Node) {
        let e = match node {
            Node::Expr(e) => e,
            Node::Stmt(Stmt::Update(place, op, value, span, false)) => {
                return self.add(op.text(), span, span, self.arithmetic(*op, &place.ty, [place, value], span));
            }
            Node::Stmt(_) => return,
        };

        match &e.kind {
            Kind::Std("items.change_all", xs) => {
                let most = literal(&xs[3]).unwrap_or_default();

                walk(&mut xs[2].clone(), true, &mut |node, _| match node {
                    Node::Expr(Expr {
                        kind: Kind::Arith(BinOp::Add | BinOp::Sub | BinOp::Mul, _, _, false),
                        span,
                        ..
                    }) => {
                        self.in_blocks.insert(span.clone(), most);
                    }
                    _ => {}
                });
            }
            Kind::Arith(op, a, b, false) => {
                self.add(op.text(), &e.span, &e.span, self.arithmetic(*op, &e.ty, [a, b], &e.span));
            }
            Kind::Neg(_) if matches!(e.ty.strip(), Ty::Int(_) | Ty::Lanes(..)) && !is_float(&e.ty) => {
                let why = format!("the smallest `{}` has no positive one, so this is always checked", e.ty.strip());
                self.add("neg", &e.span, &e.span, Some(("overflow", why)));
            }
            // The library looks for an item in a Pool.
            Kind::Index(list, _) if self.program.index_places.contains_key(&list.ty) => {}
            Kind::Index(..) if is_changed_part(e) => {
                self.add("[..]", &e.span, &e.span, Some(("range", RANGE.into())));
            }
            Kind::Index(list, index) if !matches!(index.kind, Kind::Std("index.inside", _)) => {
                self.add("[]", &index.span, &e.span, Some(("index", self.index(list, index, &e.span))));
            }
            // `LETTERS[i]` with a `const` takes an item out of a new list.
            Kind::Std("vector.remove", xs) if e.span == xs[1].span => {
                let why = "a list that is made in this place is always checked".to_string();
                self.add("remove", &e.span, &e.span, Some(("index", why)));
            }
            Kind::Std(name, xs) => {
                if let Some((sign, what, why)) = of_library(name, xs) {
                    self.add(sign, &e.span, &e.span, Some((what, why.to_string())));
                }
            }
            _ => {}
        }
    }

    /// `why` is what can go wrong in this code, and why nothing rules it out. `None`: nothing can.
    fn add(&mut self, sign: &'static str, at: &Span, code: &Span, why: Option<(&str, String)>) {
        let Some((what, why)) = why else { return };
        let what = format!("{what} in `{}`", self.text(code));
        self.found.push(Found { sign, at: at.clone(), in_loop: self.in_loop, what, why });
    }

    fn text(&self, at: &Span) -> String {
        text(self.sources, at)
    }

    fn arithmetic(&self, op: BinOp, ty: &Ty, sides: [&Expr; 2], at: &Span) -> Option<(&'static str, String)> {
        use BinOp::*;
        let ty = ty.strip();

        if is_float(ty) {
            return None;
        }

        let by = literal(sides[1]);
        let always = |what, why: &str| Some((what, why.to_string()));

        match op {
            Add | Sub | Mul => Some(("overflow", self.overflow(op, ty, sides, at))),
            Div | Rem if by.is_some_and(|n| n > 0) => None,
            Div | Rem => always("division by 0", "only a division by a plain number needs no check"),
            Shr | WrapShl if by.is_some_and(|n| (0..bits(ty)).contains(&n)) => None,
            Shl => always("overflow", "nothing shows that this shift loses no bits"),
            Shr | WrapShl => always("overflow", "nothing shows that this is less than the number of bits"),
            _ => None,
        }
    }

    fn overflow(&self, op: BinOp, ty: &Ty, [a, b]: [&Expr; 2], at: &Span) -> String {
        let all = match (ty, range_of(ty)) {
            (Ty::Int(_), Some(all)) => all,
            (Ty::Int(_), None) => return "Nozomi doesn't follow numbers with 128 bits".into(),
            _ => return format!("Nozomi doesn't follow numbers of type `{ty}`"),
        };

        if let Some(most) = self.in_blocks.get(at) {
            let most = with_gaps(*most);
            return format!("only large numbers and the last few are checked, not a block of numbers up to {most}");
        }

        let Some([x, y]) = self.notes.numbers.get(at) else { return "Nozomi knows nothing about its numbers".into() };
        let (Some(from), Some(by)) = (x.range, y.range) else { return "Nozomi knows nothing about its numbers".into() };
        let (left, right) = (self.shown(a, at), self.shown(b, at));
        let is_enough = |from, by| arith(op, from, by).is_some_and(|r| within(r, all));
        let removes = |test: String| format!(": a test for `{test}` before it removes the check");

        // Below 0.
        if op == BinOp::Sub && all.0 == 0 {
            let is_comparable = self.notes.comparable.contains(at);
            let compared = || removes(format!("{} >= {}", self.text(&a.span), self.text(&b.span)));

            let help = if is_comparable && literal(a).or(literal(b)).is_none() {
                compared()
            } else if can_limit(a, x) && by.1 <= from.1 && by.1 < all.1 && is_enough((by.1, from.1), by) {
                removes(format!("{} >= {}", self.text(&a.span), by.1))
            } else if can_limit(b, y) && from.0 > 0 && is_enough(from, (by.0, from.0)) {
                removes(format!("{} <= {}", self.text(&b.span), from.0))
            } else if is_comparable {
                compared()
            } else if let Some((e, _)) = [(a, x), (b, y)].iter().find(|(_, n)| n.is_shared) {
                format!(", and {} can change through a `&mut` or in a closure", self.shown(e, at))
            } else {
                ", and Nozomi only follows the limits of variables".into()
            };
            return format!("nothing shows that {left} is at least {right}{help}");
        }

        let known: Vec<String> =
            [(a, x, from), (b, y, by)].iter().filter_map(|(e, n, r)| self.known(e, at, n, *r, all, ty)).collect();
        let known = match known.is_empty() {
            true => format!("the result doesn't fit in `{ty}`"),
            false => known.join(", and "),
        };

        // Some limit that is easy to read, if a limit of one side is all that it needs.
        for limit in [1_000_000, 1_000, 100, 10] {
            let below = |r: Range| (r.0, r.1.min(limit - 1));
            let above = |r: Range| (r.0.max(1 - limit), r.1);

            for (e, n, r, is_left) in [(a, x, from, true), (b, y, by, false)] {
                let fits = |r: Range| r.0 <= r.1 && if is_left { is_enough(r, by) } else { is_enough(from, r) };
                let name = self.text(&e.span);
                let limit = with_gaps(limit);

                if can_limit(e, n) && fits(below(r)) {
                    return format!("{known}: any limit removes the check, such as a test for `{name} < {limit}`");
                }

                if can_limit(e, n) && fits(above(r)) {
                    return format!("{known}: any limit removes the check, such as a test for `{name} > -{limit}`");
                }
            }
        }

        known
    }

    /// What Nozomi knows about a number, unless it is written there.
    fn known(&self, e: &Expr, at: &Span, number: &Number, (least, most): Range, all: Range, ty: &Ty) -> Option<String> {
        const LARGE: i128 = 1 << 53;
        let name = self.shown(e, at);
        let is_any = most == all.1 || most >= LARGE;

        Some(match (least == all.0 || least <= -LARGE, is_any) {
            _ if literal(e).is_some() => return None,
            _ if number.is_shared => format!("{name} can change through a `&mut` or in a closure"),
            (true, true) if is_behind_a_borrow(e) => {
                format!("{name} is behind a borrow, and Nozomi doesn't follow how large it is")
            }
            (true, true) if (least, most) == all => format!("{name} can be any `{ty}`"),
            (_, true) if least == 0 => format!("{name} can be very large"),
            (_, true) => format!("{name} can be any number from {least}"),
            (true, false) => format!("{name} can be up to {most}"),
            _ => format!("{name} can be {least} to {most}"),
        })
    }

    fn index(&self, list: &Expr, index: &Expr, at: &Span) -> String {
        // The items of a constant are written somewhere else, and its name is right before the `[`.
        let is_here = at.contains(&list.span.start);
        let name = if is_here { list.span.clone() } else { at.start..index.span.start.saturating_sub(1).max(at.start) };
        let (name, i) = (self.text(&name), self.text(&index.span));
        let shared = "can change through a `&mut` or in a closure";

        match self.notes.indices.get(&index.span) {
            Some(Index::Untested) if literal(index).is_some() => {
                let test = format!("a test for `{name}.len > {i}` before it removes the check");
                format!("nothing shows that `{name}.len` is more than {i}: {test}")
            }
            Some(Index::Untested) => {
                let test = format!("a test for `{i} < {name}.len` before it removes the check");
                format!("nothing shows that the index is less than `{name}.len`: {test}")
            }
            Some(Index::UnknownList) => {
                format!("Nozomi only knows how long a variable or a field is, so `{name}` needs a name of its own")
            }
            Some(Index::Address) => format!("a raw pointer leads to `{name}`, so its length can change at any time"),
            Some(Index::UnknownIndex) if !matches!(list.ty, Ty::Vector(_)) => {
                format!("Nozomi doesn't follow how long a `{}` is", list.ty.strip())
            }
            Some(Index::UnknownIndex) if variable(index).is_some() => format!("`{i}` {shared}"),
            _ => {
                let test = format!("a test for `i < {name}.len` removes the check");
                format!("Nozomi only follows variables: with `let i = {i}`, {test}")
            }
        }
    }

    /// One side of the arithmetic at `at`.
    fn shown(&self, e: &Expr, at: &Span) -> String {
        match literal(e) {
            Some(n) => n.to_string(),
            // The place in `counts[key] += 1` may stand for all of it.
            None if e.span == *at => {
                let text = self.text(at);
                format!(
                    "`{}`",
                    ["+=", "-=", "*="].iter().fold(&*text, |t, sign| t.split(sign).next().unwrap_or(t)).trim()
                )
            }
            None => format!("`{}`", self.text(&e.span)),
        }
    }
}

const RANGE: &str = "a range is always checked, once for all of its items";

/// The checks inside a function of the library that the build writes out at the call: the
/// sign, what can go wrong, and why it stays.
fn of_library(name: &str, xs: &[Expr]) -> Option<(&'static str, &'static str, &'static str)> {
    let is_float = xs.iter().any(|x| match x.ty.strip() {
        Ty::Vector(item) => is_float(item.strip()),
        t => is_float(t),
    });

    Some(match name {
        "sum.add_all" => ("sum", "overflow", "this sum is checked once for each block of numbers, not for each one"),
        _ if is_float => return None,
        "vector.part" if matches!(xs[1].kind, Kind::Std("index.inside", _)) => return None,
        "items.sum" => ("sum", "overflow", "nothing limits this sum, so each number is added with a check"),
        "items.product" => {
            ("product", "overflow", "nothing limits this product, so each number is multiplied with a check")
        }
        "lanes.sum" => ("sum", "overflow", "this sum is always checked"),
        "int.pow" => ("pow", "overflow", "`pow` is always checked"),
        "int.abs" | "lanes.abs" => {
            ("abs", "overflow", "the smallest number has no positive one, so `abs` is always checked")
        }
        "vector.part" | "vector.part_from" | "vector.slice" | "vector.slice_from" | "vector.cut"
        | "vector.cut_from" | "string.part" => ("[..]", "range", RANGE),
        "vector.swap" | "part.swap" => ("swap", "index", "`swap` always checks both indices"),
        "vector.insert" => ("insert", "index", "`insert` always checks its index"),
        "vector.remove" => ("remove", "index", "`remove` always checks its index"),
        "vector.split_off" => ("split_off", "index", "`split_off` always checks its index"),
        "lanes.load" | "lanes.store" => ("lanes", "index", "lanes are always checked, once for all of them"),
        "lanes.at" => ("lanes", "index", "the number of a lane is always checked"),
        _ => return None,
    })
}

/// Would a test of this variable be remembered?
fn can_limit(e: &Expr, number: &Number) -> bool {
    variable(e).is_some() && !number.is_shared
}

fn variable(e: &Expr) -> Option<&str> {
    match &e.kind {
        Kind::Local(name) => Some(name),
        Kind::Copy(x) => variable(x),
        _ => None,
    }
}

fn is_behind_a_borrow(e: &Expr) -> bool {
    match &e.kind {
        Kind::Deref(x) => variable(x).is_some(),
        Kind::Copy(x) => is_behind_a_borrow(x),
        _ => false,
    }
}

fn literal(e: &Expr) -> Option<i128> {
    match &e.kind {
        Kind::Int(n) => n.to_string().parse().ok(),
        Kind::Copy(x) => literal(x),
        _ => None,
    }
}

fn is_float(ty: &Ty) -> bool {
    matches!(ty.strip(), Ty::Float(_) | Ty::Lanes("f32" | "f64", _))
}

fn bits(ty: &Ty) -> i128 {
    match ty {
        Ty::Int("i128" | "u128") => 128,
        _ => range_of(ty).map_or(0, |(least, most)| i128::from(128 - (most - least).leading_zeros())),
    }
}

/// `1_000_000`
fn with_gaps(n: i128) -> String {
    let digits = n.to_string();
    let groups: Vec<&str> = digits.as_bytes().rchunks(3).rev().map(|g| std::str::from_utf8(g).unwrap_or("")).collect();
    groups.join("_")
}
