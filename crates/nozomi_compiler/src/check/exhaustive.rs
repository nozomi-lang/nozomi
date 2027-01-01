//! Which cases a `match` leaves out.

use super::patterns::written_number;
use super::*;

/// A pattern reduced to what exhaustiveness needs.
#[derive(Clone, Debug)]
pub(super) enum SPat {
    Wild,
    /// A constructor: a variant, `true`/`false`, a tuple, a list of a fixed
    /// length.
    Ctor(String, Vec<SPat>),
    /// The fields of a struct that the pattern names.
    Fields(Vec<(String, SPat)>),
    /// A text or a float.
    Lit(String),
    /// The whole numbers or characters from the first to the last.
    Range(Whole, Whole),
    /// `[a, .., b]`: at least `before + after` items.
    SliceRest(Vec<SPat>, Vec<SPat>),
    /// The sides of a `|`, and where each one stands.
    Or(Vec<(Span, SPat)>),
}

/// A pattern without `|`, and the sides that were chosen for it.
type Chosen = (SPat, Vec<Span>);

/// The patterns without `|` that this one stands for, in the order they are tried.
pub(super) fn expand_or(p: &SPat) -> Vec<Chosen> {
    let each = |parts: &[SPat], whole: &dyn Fn(Vec<SPat>) -> SPat| -> Vec<Chosen> {
        let none = vec![(vec![], vec![])];

        let rows = parts.iter().fold(none, |rows: Vec<(Vec<SPat>, Vec<Span>)>, part| {
            let sides = expand_or(part);
            let with = |row: &(Vec<SPat>, Vec<Span>), side: &Chosen| {
                ([row.0.as_slice(), &[side.0.clone()]].concat(), [row.1.as_slice(), &side.1].concat())
            };
            rows.iter().flat_map(|row| sides.iter().map(|side| with(row, side))).collect()
        });

        rows.into_iter().map(|(parts, chosen)| (whole(parts), chosen)).collect()
    };

    match p {
        SPat::Or(sides) => {
            let of = |(at, side): &(Span, SPat)| {
                let rows = expand_or(side).into_iter();
                rows.map(|(p, chosen)| (p, [&[at.clone()], chosen.as_slice()].concat())).collect::<Vec<_>>()
            };
            sides.iter().flat_map(of).collect()
        }
        SPat::Ctor(name, parts) => each(parts, &|parts| SPat::Ctor(name.clone(), parts)),
        SPat::Fields(fields) => {
            let (names, parts): (Vec<String>, Vec<SPat>) = fields.iter().cloned().unzip();
            each(&parts, &|parts| SPat::Fields(names.iter().cloned().zip(parts).collect()))
        }
        SPat::SliceRest(before, after) => each(&[before.as_slice(), after].concat(), &|all| {
            SPat::SliceRest(all[..before.len()].to_vec(), all[before.len()..].to_vec())
        }),
        SPat::Wild | SPat::Lit(_) | SPat::Range(..) => vec![(p.clone(), vec![])],
    }
}

/// Is there a `|` in this pattern?
pub(super) fn has_sides(p: &Pat) -> bool {
    let mut found = Vec::new();
    sides(p, &mut found);
    !found.is_empty()
}

/// Each side of a `|` in this pattern, an outer one before those in it, with what goes if it is
/// taken out.
fn sides(p: &Pat, out: &mut Vec<(Span, Span)>) {
    match &p.kind {
        PatKind::Or(all) => {
            for (i, side) in all.iter().enumerate() {
                let without = match i {
                    0 => side.span.start..all[1].span.start,
                    _ => all[i - 1].span.end..side.span.end,
                };
                out.push((side.span.clone(), without));
                sides(side, out);
            }
        }
        PatKind::Tuple(parts) => parts.iter().for_each(|p| sides(p, out)),
        PatKind::Variant { args, record, .. } => {
            let fields = record.iter().flat_map(|(fields, _)| fields.iter().map(|f| &f.1));
            args.iter().chain(fields).for_each(|p| sides(p, out));
        }
        PatKind::Struct { fields, .. } => fields.iter().for_each(|(_, p)| sides(p, out)),
        PatKind::Slice { before, after, .. } => before.iter().chain(after).for_each(|p| sides(p, out)),
        PatKind::As(inner, _) => sides(inner, out),
        PatKind::Wild | PatKind::Bind { .. } | PatKind::Lit(_) | PatKind::Range { .. } | PatKind::Unit => {}
    }
}

/// A struct has one constructor. Its name says in which order the fields are.
fn struct_ctor(fields: &[(String, &Type)]) -> String {
    format!("{{{}}}", fields.iter().map(|f| f.0.as_str()).collect::<Vec<_>>().join(","))
}
fn struct_fields(ctor: &str) -> Option<Vec<&str>> {
    Some(ctor.strip_prefix('{')?.strip_suffix('}')?.split(',').collect())
}

/// The 3 of the type `[3]`, see `with_length`.
fn fixed_length(name: &str) -> Option<usize> {
    name.strip_prefix('[')?.strip_suffix(']')?.parse().ok()
}

type Piece = (Whole, Whole);

/// All values of a type of whole numbers, or of characters.
fn values_of(t: &Ty) -> Option<Vec<Piece>> {
    let Ty::Con(name, _) = t else { return None };

    match name.as_str() {
        "char" => Some(vec![(0.into(), 0xd7ff.into()), (0xe000.into(), 0x10ffff.into())]),
        name if INTS.contains(&name) => Some(vec![int_range(name)]),
        _ => None,
    }
}

/// Cuts the values where a range of the column starts or ends, so that a row has all of a
/// piece or nothing of it. A piece that only the rows with `_` have speaks for all others,
/// as those have the same rows and more.
fn pieces(values: &[Piece], column: &[SPat]) -> Vec<Piece> {
    let mut cuts = Vec::new();

    for p in column {
        if let SPat::Range(from, to) = p {
            cuts.extend([*from, to.next()]);
        }
    }

    cuts.sort_unstable();
    cuts.dedup();
    let mut pieces = Vec::new();

    for &(first, last) in values {
        let mut from = first;

        for &cut in cuts.iter().filter(|&&cut| first < cut && cut <= last) {
            pieces.push((from, cut.previous()));
            from = cut;
        }

        pieces.push((from, last));
    }

    let is_open = |piece: &&Piece| !column.iter().any(|p| matches!(p, SPat::Range(..)) && has(p, **piece));
    pieces.iter().find(is_open).map_or_else(|| pieces.clone(), |&piece| vec![piece])
}

/// Does `p` match the values of this piece?
fn has(p: &SPat, piece: Piece) -> bool {
    match p {
        SPat::Wild => true,
        SPat::Range(from, to) => (from..=to).contains(&&piece.0),
        _ => false,
    }
}

/// The rows that match this piece in their first column, without that column.
fn rows_at(rows: &[Vec<SPat>], piece: Piece) -> Vec<Vec<SPat>> {
    rows.iter().filter(|r| has(&r[0], piece)).map(|r| r[1..].to_vec()).collect()
}

/// `10..=255`, or `_` if that would be a number with many digits, or everything.
fn show_piece(t: &Ty, values: &[Piece], (from, to): Piece) -> String {
    let is_small = matches!(t, Ty::Con(n, _) if n == "u8" || n == "i8");
    let (is_first, is_last) = (values.iter().any(|v| v.0 == from), values.iter().any(|v| v.1 == to));

    if is_first && is_last || !is_small && (is_first && from.is_negative() || is_last) {
        return "_".into();
    }

    let show = |n: Whole| match u32::try_from(n).ok().and_then(char::from_u32) {
        Some(c) if *t == con("char") => format!("{c:?}"),
        _ => n.to_string(),
    };

    if from == to {
        show(from)
    } else {
        format!("{}..={}", show(from), show(to))
    }
}

impl<'a> Checker<'a> {
    pub(super) fn simplify(&self, p: &Pat) -> SPat {
        match &p.kind {
            PatKind::Wild | PatKind::Bind { .. } => SPat::Wild,
            PatKind::Unit => SPat::Ctor("()".into(), vec![]),
            PatKind::As(inner, _) => self.simplify(inner),
            PatKind::Or(alts) => SPat::Or(alts.iter().map(|a| (a.span.clone(), self.simplify(a))).collect()),
            PatKind::Lit(e) => match &e.kind {
                ExprKind::Bool(b) => SPat::Ctor(b.to_string(), vec![]),
                _ => match written_number(e) {
                    Some(n) => SPat::Range(n, n),
                    None => SPat::Lit(crate::print::expr(e)),
                },
            },
            PatKind::Range { start, end, inclusive } => match (written_number(start), written_number(end)) {
                (Some(start), Some(end)) => SPat::Range(start, if *inclusive { end } else { end.previous() }),
                _ => SPat::Wild,
            },
            PatKind::Tuple(items) => {
                SPat::Ctor(format!("({})", items.len()), items.iter().map(|i| self.simplify(i)).collect())
            }
            PatKind::Variant { name, args, record, .. } => {
                if let Some((fields, _)) = record {
                    // An enum can have a variant with the name of a struct.
                    if self.structs.contains_key(name) && !self.variant_enums.contains_key(&p.span) {
                        return self.simplify_fields(fields);
                    }

                    // Record payloads: order the sub-patterns as declared.
                    let of = self.variant_enums.get(&p.span).and_then(|e| self.enums.get(e));
                    let Some(v) = of.and_then(|e| e.variants.iter().find(|v| &v.name == name)) else {
                        return SPat::Wild;
                    };

                    if let Some(decl) = &v.record {
                        let subs = decl
                            .iter()
                            .map(|d| {
                                fields.iter().find(|(f, _)| f == d).map(|(_, p)| self.simplify(p)).unwrap_or(SPat::Wild)
                            })
                            .collect();
                        return SPat::Ctor(name.clone(), subs);
                    }

                    // `.Circle { .. }`, whose value has no name.
                    return SPat::Ctor(name.clone(), vec![SPat::Wild; v.payload.len()]);
                }

                let subs = args.iter().map(|a| self.simplify(a));

                if self.tuple_structs.contains(&p.span) {
                    return SPat::Fields(subs.enumerate().map(|(i, s)| (i.to_string(), s)).collect());
                }

                SPat::Ctor(name.clone(), subs.collect())
            }
            PatKind::Struct { fields, .. } => self.simplify_fields(fields),
            PatKind::Slice { before, rest, after } => {
                let b: Vec<SPat> = before.iter().map(|x| self.simplify(x)).collect();
                let a: Vec<SPat> = after.iter().map(|x| self.simplify(x)).collect();

                if rest.is_some() {
                    SPat::SliceRest(b, a)
                } else {
                    let mut all = b;
                    all.extend(a);
                    SPat::Ctor(format!("[{}]", all.len()), all)
                }
            }
        }
    }

    fn simplify_fields(&self, fields: &[(String, Pat)]) -> SPat {
        SPat::Fields(fields.iter().map(|(name, p)| (name.clone(), self.simplify(p))).collect())
    }

    /// The constructors of a type and their argument types, or None when
    /// the type has too many to list (numbers, strings).
    pub(super) fn ctors(&mut self, t: &Ty, column: &[SPat]) -> Option<Vec<(String, Vec<Ty>)>> {
        match t {
            Ty::Con(n, _) if n == "bool" => Some(vec![("true".into(), vec![]), ("false".into(), vec![])]),
            Ty::Tuple(items) if items.is_empty() => Some(vec![("()".into(), vec![])]),
            Ty::Tuple(items) => Some(vec![(format!("({})", items.len()), items.clone())]),
            Ty::Con(n, args) if n == "Vector" => {
                // Each length up to `top`, which also stands for every longer
                // one: it is past the lengths that are written out, and there
                // no start of one pattern overlaps the end of another.
                let (mut written, mut before, mut after) = (0, 0, 0);

                for p in column {
                    match p {
                        SPat::Ctor(c, subs) if c.starts_with('[') => written = written.max(subs.len() + 1),
                        SPat::SliceRest(b, a) => {
                            written = written.max(b.len() + a.len() + 1);
                            (before, after) = (before.max(b.len()), after.max(a.len()));
                        }
                        _ => {}
                    }
                }

                let top = written.max(before + after).max(1);
                Some((0..=top).map(|k| (format!("[{k}]"), vec![args[0].clone(); k])).collect())
            }
            Ty::Con(n, args) if fixed_length(n).is_some() => {
                let k = fixed_length(n)?;
                Some(vec![(n.clone(), vec![args[0].clone(); k])])
            }
            Ty::Con(n, args) if self.structs.contains_key(n) => {
                let info = &self.structs[n];
                let map: HashMap<String, Ty> = info.params.iter().cloned().zip(args.iter().cloned()).collect();
                let fields = info.fields.clone();
                let types = fields.iter().map(|f| {
                    let t = self.conv_type(f.1, &map, &(0..0));
                    self.with_length(t, &format!("{n}.{}", f.0))
                });
                Some(vec![(struct_ctor(&fields), types.collect())])
            }
            Ty::Con(n, args) if self.enums.contains_key(n) => {
                let info = &self.enums[n];
                let params = info.params.clone();
                let vs: Vec<(String, Vec<Type>)> =
                    info.variants.iter().map(|v| (v.name.clone(), v.payload.clone())).collect();
                let map: HashMap<String, Ty> = params.into_iter().zip(args.iter().cloned()).collect();
                let mut types = |name: &str, ps: &[Type]| {
                    let each = ps.iter().enumerate().map(|(i, p)| {
                        let t = self.conv_type(p, &map, &(0..0));
                        self.with_length(t, &format!("{n}.{name}.{i}"))
                    });
                    each.collect()
                };
                Some(vs.into_iter().map(|(name, ps)| (name.clone(), types(&name, &ps))).collect())
            }
            _ => None,
        }
    }

    /// The type `[3]` for a list of a Rust crate that always has three items.
    fn with_length(&self, t: Ty, field: &str) -> Ty {
        let length = self.lengths.and_then(|all| all.get(field)?.parse::<usize>().ok());

        match (t, length) {
            (Ty::Con(n, args), Some(k)) if n == "Vector" => Ty::Con(format!("[{k}]"), args),
            (t, _) => t,
        }
    }

    /// A value the rows don't match, written as a pattern, or None.
    pub(super) fn missing(&mut self, rows: &[Vec<SPat>], tys: &[Ty]) -> Option<Vec<String>> {
        if tys.is_empty() {
            return if rows.is_empty() { Some(vec![]) } else { None };
        }

        let t = self.zonk(&tys[0]);
        let column: Vec<SPat> = rows.iter().map(|r| r[0].clone()).collect();

        if let Some(values) = values_of(&t) {
            return pieces(&values, &column).into_iter().find_map(|piece| {
                let mut out = vec![show_piece(&t, &values, piece)];
                out.extend(self.missing(&rows_at(rows, piece), &tys[1..])?);
                Some(out)
            });
        }

        let max_len = match &t {
            Ty::Con(n, _) if n == "Vector" => self.ctors(&t, &column).map(|c| c.len() - 1).unwrap_or(0),
            _ => 0,
        };

        match self.ctors(&t, &column) {
            Some(ctors) => {
                // Which constructors the arms name. Only when they name
                // every one is each checked in turn; otherwise the rows
                // with `_` first decide, and the witness is a constructor
                // no arm names. (Expanding `_` alone would never end on a
                // recursive type.)
                let used = |name: &str| {
                    column.iter().any(|p| match p {
                        SPat::Wild => false,
                        p => specialize(std::slice::from_ref(p), name, 0, 0).is_some(),
                    })
                };

                if !ctors.iter().all(|(n, _)| used(n)) {
                    let default: Vec<Vec<SPat>> =
                        rows.iter().filter(|r| matches!(r[0], SPat::Wild)).map(|r| r[1..].to_vec()).collect();
                    let w = self.missing(&default, &tys[1..])?;
                    let (name, arg_tys) = ctors.iter().find(|(n, _)| !used(n)).unwrap();
                    let args = vec!["_".to_string(); arg_tys.len()];
                    let mut out = vec![self.show_ctor(&t, name, &args, max_len)];
                    out.extend(w);
                    return Some(out);
                }

                for (name, arg_tys) in ctors {
                    let arity = arg_tys.len();
                    let spec: Vec<Vec<SPat>> =
                        rows.iter().filter_map(|r| specialize(r, &name, arity, max_len)).collect();
                    let mut sub_tys = arg_tys.clone();
                    sub_tys.extend_from_slice(&tys[1..]);

                    if let Some(w) = self.missing(&spec, &sub_tys) {
                        let (args, rest) = w.split_at(arity);
                        let mut out = vec![self.show_ctor(&t, &name, args, max_len)];
                        out.extend_from_slice(rest);
                        return Some(out);
                    }
                }

                None
            }
            None => {
                let default: Vec<Vec<SPat>> =
                    rows.iter().filter(|r| matches!(r[0], SPat::Wild)).map(|r| r[1..].to_vec()).collect();
                let w = self.missing(&default, &tys[1..])?;
                let mut out = vec!["_".to_string()];
                out.extend(w);
                Some(out)
            }
        }
    }

    /// Is there a value that `row` matches and none of `rows` does?
    pub(super) fn is_useful(&mut self, rows: &[Vec<SPat>], row: &[SPat], tys: &[Ty]) -> bool {
        let Some(first) = row.first() else { return rows.is_empty() };
        let t = self.zonk(&tys[0]);
        let mut column: Vec<SPat> = rows.iter().map(|r| r[0].clone()).collect();

        if let Some(mut values) = values_of(&t) {
            if let SPat::Range(from, to) = first {
                values = vec![(*from, *to)];
            }

            let mut pieces = pieces(&values, &column).into_iter();
            return pieces.any(|p| self.is_useful(&rows_at(rows, p), &row[1..], &tys[1..]));
        }

        column.push(first.clone());
        let is_wild = |p: &SPat| matches!(p, SPat::Wild);
        // As in `missing`, a type is only taken apart where a pattern does it.
        let ctors = self.ctors(&t, &column).filter(|_| !column.iter().all(is_wild));
        let Some(ctors) = ctors else {
            let same = rows.iter().filter(|r| match (&r[0], first) {
                (SPat::Wild, _) => true,
                (SPat::Lit(a), SPat::Lit(b)) => a == b,
                _ => false,
            });
            let same: Vec<Vec<SPat>> = same.map(|r| r[1..].to_vec()).collect();
            return self.is_useful(&same, &row[1..], &tys[1..]);
        };
        ctors.into_iter().any(|(name, parts)| {
            let part_of = |r: &[SPat]| specialize(r, &name, parts.len(), 0);
            let Some(row) = part_of(row) else { return false };
            let rows: Vec<Vec<SPat>> = rows.iter().filter_map(|r| part_of(r)).collect();
            self.is_useful(&rows, &row, &[parts.as_slice(), &tys[1..]].concat())
        })
    }

    /// Adds what `p` takes to `rows`, and says which sides of a `|` in it can never match because
    /// of what is before them. With a `when`, a later side is for what an earlier one has too.
    /// Gives `false` if nothing in `p` can match.
    pub(super) fn add_arm(&mut self, rows: &mut Vec<Vec<SPat>>, p: &Pat, ty: &Ty, has_when: bool) -> bool {
        if !has_sides(p) {
            let row = vec![self.simplify(p)];
            let is_reached = self.is_useful(rows, &row, std::slice::from_ref(ty));

            if !has_when {
                rows.push(row);
            }

            return is_reached;
        }

        let all = expand_or(&self.simplify(p));
        let mut reached = HashSet::new();
        let mut is_reached = false;

        for (row, chosen) in &all {
            let is_known = is_reached && chosen.iter().all(|side| reached.contains(side));

            if !is_known && self.is_useful(rows, std::slice::from_ref(row), std::slice::from_ref(ty)) {
                is_reached = true;
                reached.extend(chosen.iter().cloned());
            }

            if !has_when {
                rows.push(vec![row.clone()]);
            }
        }

        if !is_reached {
            return false;
        }

        let mut found = Vec::new();
        sides(p, &mut found);
        let mut last = 0..0;

        for (side, without) in found.into_iter().filter(|(side, _)| !reached.contains(side)) {
            // The sides in it can't match either.
            if last.start <= side.start && side.end <= last.end {
                continue;
            }

            let rows = all.iter().filter(|(_, chosen)| chosen.contains(&side)).map(|(row, _)| row.clone()).collect();
            self.never_matches("side", &side, rows, ty).fix = Fix::replace(Applies::Machine, without, "");
            last = side;
        }

        true
    }

    /// The error for an arm, or a side of a `|`, that stands for these rows.
    pub(super) fn never_matches(&mut self, what: &str, span: &Span, rows: Vec<SPat>, ty: &Ty) -> &mut CheckError {
        if let Some(length) = rows.iter().find_map(|row| self.never_as_long(row, ty)) {
            let items = format!("{length} item{}", if length == 1 { "" } else { "s" });
            let message = format!("this {what} never matches: the list always has {items}");
            let e = self.error("unreachable-arm", span, message);
            e.help = Some(format!("write {items}, or fewer and a `..`"));
            return e;
        }

        let e = self.error("unreachable-arm", span, format!("this {what} never matches"));
        let (label, help) = match what {
            "arm" => ("the arms above it take all of this", "remove it, or move it up"),
            _ => ("what comes before it takes all of this", "remove it"),
        };
        e.label = Some(label.into());
        e.help = Some(help.into());
        e
    }

    /// The length of a list in it that always has another one than `p` says.
    pub(super) fn never_as_long(&mut self, p: &SPat, t: &Ty) -> Option<usize> {
        if matches!(p, SPat::Wild) {
            return None;
        }

        let t = self.zonk(t);
        let row = std::slice::from_ref(p);

        if let Ty::Con(name, _) = &t {
            if let Some(length) = fixed_length(name).filter(|&k| specialize(row, name, k, 0).is_none()) {
                return Some(length);
            }
        }

        self.ctors(&t, row)?.iter().find_map(|(name, types)| {
            let parts = specialize(row, name, types.len(), 0)?;
            parts.iter().zip(types).find_map(|(p, t)| self.never_as_long(p, t))
        })
    }

    /// `{ x: 0, .. }`: the fields that matter.
    fn show_fields<'n>(&self, names: impl Iterator<Item = &'n str>, args: &[String]) -> String {
        let shown = names.zip(args).filter(|(_, a)| *a != "_").map(|(n, a)| format!("{n}: {a}"));
        let mut shown: Vec<String> = shown.collect();

        if shown.len() < args.len() {
            shown.push("..".into());
        }

        format!("{{ {} }}", shown.join(", "))
    }

    pub(super) fn show_ctor(&self, t: &Ty, name: &str, args: &[String], max_len: usize) -> String {
        let wrap = |a: &String| {
            if a.contains(' ') && !a.starts_with('(') && !a.starts_with('[') {
                format!("({a})")
            } else {
                a.clone()
            }
        };

        match t {
            Ty::Con(n, _) if n == "bool" => name.to_string(),
            Ty::Tuple(_) => format!("({})", args.join(", ")),
            Ty::Con(n, _) if n == "Vector" => {
                let k: usize = name.trim_matches(|c| c == '[' || c == ']').parse().unwrap_or(0);

                if k > max_len || (k == max_len + 1) {
                    let mut items: Vec<String> = args.to_vec();
                    items.push("..".into());
                    format!("[{}]", items.join(", "))
                } else {
                    format!("[{}]", args.join(", "))
                }
            }
            Ty::Con(n, _) if fixed_length(n).is_some() => format!("[{}]", args.join(", ")),
            Ty::Con(n, _) if struct_fields(name).is_some() => {
                let names = struct_fields(name).unwrap_or_default();

                if names[0] == "0" {
                    let args: Vec<String> = args.iter().map(wrap).collect();
                    return format!("{} {}", written_name(n), args.join(" "));
                }

                format!("{} {}", written_name(n), self.show_fields(names.into_iter(), args))
            }
            Ty::Con(n, _) if n == "Option" || n == "Result" => {
                if args.is_empty() {
                    name.to_string()
                } else {
                    format!("{name} {}", args.iter().map(wrap).collect::<Vec<_>>().join(" "))
                }
            }
            _ => {
                let of = if let Ty::Con(n, _) = t { self.enums.get(n) } else { None };
                let record = of.and_then(|e| e.variants.iter().find(|v| v.name == name)?.record.as_ref());

                if let Some(names) = record {
                    return format!(".{name} {}", self.show_fields(names.iter().map(String::as_str), args));
                }

                if args.is_empty() {
                    if name == "_" {
                        name.to_string()
                    } else {
                        format!(".{name}")
                    }
                } else {
                    format!(".{name} {}", args.iter().map(wrap).collect::<Vec<_>>().join(" "))
                }
            }
        }
    }
}

/// The rows that match constructor `name` (of `arity` arguments), with
/// its arguments in place of the first column.
pub(super) fn specialize(row: &[SPat], name: &str, arity: usize, max_len: usize) -> Option<Vec<SPat>> {
    let mut out = match &row[0] {
        SPat::Wild => vec![SPat::Wild; arity],
        SPat::Ctor(c, subs) if c == name => subs.clone(),
        SPat::Ctor(..) | SPat::Lit(_) | SPat::Range(..) => return None,
        SPat::Fields(fields) => {
            let of = |name: &&str| fields.iter().find(|f| f.0 == *name).map_or(SPat::Wild, |f| f.1.clone());
            struct_fields(name)?.iter().map(of).collect()
        }
        SPat::SliceRest(before, after) => {
            let k: usize = name.trim_matches(|c| c == '[' || c == ']').parse().ok()?;
            let _ = max_len;

            if before.len() + after.len() > k {
                return None;
            }

            let mut v = before.clone();
            v.extend(std::iter::repeat_n(SPat::Wild, k - before.len() - after.len()));
            v.extend(after.iter().cloned());
            v
        }
        SPat::Or(_) => return None,
    };

    out.extend_from_slice(&row[1..]);
    Some(out)
}
