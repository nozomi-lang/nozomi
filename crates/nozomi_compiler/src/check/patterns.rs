//! Patterns.

use super::module::{few, list, values};
use super::*;

/// The number of a written number or character.
pub(super) fn written_number(e: &Expr) -> Option<Whole> {
    match &e.kind {
        ExprKind::Int(n, _) => Some(*n),
        ExprKind::Char(c) => Some(u32::from(*c).into()),
        _ => None,
    }
}

/// The type of the language that this is a variant of.
pub(super) fn of_library(variant: &str) -> Option<&'static str> {
    match variant {
        "Some" | "None" => Some("Option"),
        "Ok" | "Err" => Some("Result"),
        _ => None,
    }
}

impl<'a> Checker<'a> {
    pub(super) fn pat(&mut self, p: &'a Pat, t: &Ty, binds: &mut Vec<(String, Ty)>) {
        self.pats.push((p.span.clone(), t.clone()));

        match &p.kind {
            PatKind::Wild => {}
            PatKind::Bind { name, .. } => binds.push((name.clone(), t.clone())),
            PatKind::Unit => self.expect(t, &unit(), &p.span),
            PatKind::Lit(e) => {
                let lt = self.infer(e);

                if !self.is_byte(e, t) {
                    self.expect(t, &lt, &p.span);
                }
            }
            PatKind::Range { start, end, inclusive } => {
                for e in [start, end] {
                    let found = self.infer(e);

                    if !self.is_byte(e, t) {
                        self.expect(t, &found, &e.span);
                    }
                }

                if self.resolve(t) != con("char") {
                    self.require_kind(t, Kind::Int, &p.span, "a range in a pattern");
                }

                self.not_empty(start, end, *inclusive, &p.span);
            }
            PatKind::Tuple(items) if matches!(self.resolve(t), Ty::Con(n, _) if n == "Vector") => {
                let Ty::Con(_, of) = self.resolve(t) else { return };
                let shown = self.show(t);
                let name = |p: &Pat| match &p.kind {
                    PatKind::Bind { name, .. } => name.clone(),
                    PatKind::Wild => "_".to_string(),
                    _ => "…".to_string(),
                };
                let inside = items.iter().map(name).collect::<Vec<_>>().join(", ");
                let message = format!("a `{shown}` can have any number of items, and a tuple has {}", items.len());
                let is_pair = items.len() == 2 && self.show(&of[0]).trim_start_matches('&') == "String";
                let or_once = if is_pair { ". For a text, `split_once` gives a pair, as an Option" } else { "" };
                let e = self.error("type-mismatch", &p.span, message);
                e.help = Some(format!("take it apart with `let [{inside}] = … else …`{or_once}"));
                items.iter().for_each(|i| self.pat(i, &of[0], binds));
            }
            PatKind::Tuple(items) => {
                let ts: Vec<Ty> = items.iter().map(|i| self.fresh(Kind::Any, &i.span)).collect();
                self.expect(t, &Ty::Tuple(ts.clone()), &p.span);

                for (i, it) in items.iter().zip(ts) {
                    self.pat(i, &it, binds);
                }
            }
            PatKind::Variant { path, name, args, record } => {
                let of_crate = path.first().filter(|_| path.last().is_some_and(String::is_empty));

                if let Some(of) = of_crate.filter(|of| self.is_that_struct(of, name, t)) {
                    self.tuple_struct(of, args, t, &p.span, binds);
                    return;
                }

                if of_crate.is_none() && !path.is_empty() && !self.enum_of_path(path, name, t, &p.span) {
                    self.broken_pats(args, binds);
                    record.iter().for_each(|(fields, _)| {
                        fields.iter().for_each(|(_, p)| self.broken_pats(std::slice::from_ref(p), binds))
                    });
                    return;
                }

                // A struct pattern written with its name: `Point { x, .. }`.
                if self.structs.contains_key(name) && !self.enum_with_variant(name, t).is_some() {
                    let st = self.struct_type(name, &p.span);
                    self.expect(t, &st, &p.span);

                    if let Some((fields, rest)) = record {
                        self.fields_of_struct(fields, *rest, &st, &p.span, binds);
                    }

                    return;
                }

                if self.is_for_another(name, t, &p.span) {
                    self.broken_pats(args, binds);
                    return;
                }

                let Some((payload, names)) = self.variant_payload(name, t, &p.span) else {
                    self.broken_pats(args, binds);
                    return;
                };

                if let Some((fields, rest)) = record {
                    let is_tuple = names.is_none() && !payload.is_empty();
                    let names = names.unwrap_or_default();
                    self.given_once(fields, |p| &p.span);

                    if !rest && is_tuple && fields.is_empty() {
                        self.error_of_rest(&p.span, format!("this leaves out what `.{name}` holds"));
                    } else if !rest {
                        self.leaves_out(&format!(".{name}"), &names, fields, &p.span);
                    }

                    for (f, fp) in fields {
                        match names.iter().position(|n| n == f) {
                            Some(i) => self.pat(fp, &payload[i].clone(), binds),
                            None => {
                                self.no_field(&format!(".{name}"), f, &names, &fp.span);
                                self.broken_pats(std::slice::from_ref(fp), binds);
                            }
                        }
                    }

                    return;
                }

                if let Some((inner, parts)) = self.variant_apart(args, &payload) {
                    let whole = args[0].span.start..args[args.len() - 1].span.end;
                    let message = format!("`.{name}` holds {}, but the pattern names {}", values(1), args.len());
                    let e = self.error("type-mismatch", &p.span, message);
                    let help = format!("put `.{inner}` in parentheses with what it holds: `.{name} (.{inner} …)`");
                    e.help = Some(help);
                    e.fix = Fix::around(Applies::Machine, whole);

                    for (a, at) in args[1..].iter().zip(parts) {
                        self.pat(a, &at, binds);
                    }

                    return;
                }

                if args.len() != payload.len() {
                    let holds = match payload.len() {
                        0 => "nothing".to_string(),
                        n => values(n),
                    };

                    let message = format!("`.{name}` holds {holds}, but the pattern names {}", args.len());
                    let e = self.error("type-mismatch", &p.span, message);

                    if payload.is_empty() {
                        e.help = Some(format!("write `.{name}` alone"));
                    } else if args.is_empty() {
                        e.help = Some(format!("if you don't need what it holds, write `.{name} {{ .. }}`"));
                    } else if args.len() < payload.len() {
                        e.help = Some("write `_` for a value that you don't need".into());
                        e.fix = Fix::insert(Applies::Maybe, p.span.end, " _".repeat(payload.len() - args.len()));
                    }

                    self.broken_pats(args, binds);
                    return;
                }

                for (a, at) in args.iter().zip(payload) {
                    self.pat(a, &at, binds);
                }
            }
            PatKind::Struct { fields, rest, .. } => match self.resolve(t) {
                Ty::Con(n, _) if self.structs.contains_key(&n) => {
                    self.fields_of_struct(fields, *rest, t, &p.span, binds);
                }
                Ty::Var(_) => {
                    self.error(
                        "annotation-needed",
                        &p.span,
                        "the type of this value isn't known here, so its fields can't be matched",
                    );
                }
                other => {
                    let s = self.show(&other);
                    self.error("type-mismatch", &p.span, format!("a field pattern needs a struct, found `{s}`"));
                }
            },
            PatKind::Slice { before, rest, after } => {
                let elem = self.fresh(Kind::Any, &p.span);
                let vt = Ty::Con("Vector".into(), vec![elem.clone()]);
                self.expect(t, &vt, &p.span);

                for i in before.iter().chain(after.iter()) {
                    self.pat(i, &elem, binds);
                }

                if let Some(Rest { name: Some(name), .. }) = rest {
                    binds.push((name.clone(), vt));
                }
            }
            PatKind::Or(alts) => {
                let mut first: Option<Vec<(String, Ty)>> = None;

                for a in alts {
                    let mut b = Vec::new();
                    self.pat(a, t, &mut b);

                    match &first {
                        None => first = Some(b),
                        Some(f) => {
                            let is_in = |n: &String, other: &[(String, Ty)]| other.iter().any(|o| o.0 == *n);
                            let missing = f.iter().find(|x| !is_in(&x.0, &b)).or(b.iter().find(|x| !is_in(&x.0, f)));

                            if let Some((n, _)) = missing {
                                let message = format!("`{n}` isn't bound by every pattern between the `|`");
                                self.error("unknown-name", &a.span, message);
                            }

                            for (n, ty) in &b {
                                if let Some((_, ft)) = f.iter().find(|(m, _)| m == n) {
                                    let ft = ft.clone();
                                    self.expect(&ft, ty, &a.span);
                                }
                            }
                        }
                    }
                }

                binds.extend(first.unwrap_or_default());
            }
            PatKind::As(inner, name) => {
                self.pat(inner, t, binds);
                binds.push((name.clone(), t.clone()));
            }
        }
    }

    /// `Some x` and `None` for a value that is no Option, or `Ok` and `Err` for one that is no Result.
    fn is_for_another(&mut self, name: &str, t: &Ty, span: &Span) -> bool {
        let value = self.resolve(t);
        let Some(of) = of_library(name).filter(|_| matches!(value, Ty::Con(..)) && !self.is_rust(&value)) else {
            return false;
        };
        let open = (0..if of == "Option" { 1 } else { 2 }).map(|_| self.fresh(Kind::Any, span)).collect();

        if self.enum_with_variant(name, t).is_some() || self.could_be(&value, &Ty::Con(of.into(), open)) {
            return false;
        }

        let help = match (&value, of) {
            (Ty::Con(n, _), _) if n == "Option" => "an Option is `Some` or `None`",
            (Ty::Con(n, _), _) if n == "Result" => "a Result is `Ok` or `Err`",
            (_, "Option") => "it always has a value: use it as it is, without `Some` and `None`",
            _ => "it can't be an `Err`: use it as it is, without `Ok` and `Err`",
        };
        let article = if of == "Option" { "an" } else { "a" };
        let message = format!("`{name}` is for {article} {of}, but this value is a `{}`", self.show(&value));
        self.error("type-mismatch", span, message).help = Some(help.into());
        true
    }

    /// Was that the error of this pattern? Then the other patterns of the `match` have the same one.
    pub(super) fn was_for_another(&self, p: &Pat) -> bool {
        let is_it = |e: &CheckError| {
            e.span == p.span && ["is for an Option, but", "is for a Result, but"].iter().any(|m| e.message.contains(m))
        };
        matches!(&p.kind, PatKind::Variant { .. }) && self.errors.last().is_some_and(is_it)
    }

    /// `9..=0` and `5..5` match nothing.
    fn not_empty(&mut self, start: &Expr, end: &Expr, inclusive: bool, span: &Span) {
        let (Some(from), Some(to)) = (written_number(start), written_number(end)) else { return };

        if from < to || from == to && inclusive {
            return;
        }

        let [start, end] = [start, end].map(crate::print::expr);
        let help = match from == to {
            true => format!("`..` leaves out the end: write `{start}`"),
            false => format!("the smaller one comes first: `{end}..={start}`"),
        };
        self.error("unreachable-arm", span, "this range is empty, so nothing matches it").help = Some(help);
    }

    /// Patterns for values that aren't there: their names are still bound, so
    /// that using them isn't a second error.
    /// `Err .BadLine line` for `Err (.BadLine line)`: the variant inside, and the types of its parts.
    fn variant_apart(&mut self, args: &[Pat], payload: &[Ty]) -> Option<(String, Vec<Ty>)> {
        let ([first, behind @ ..], [of]) = (args, payload) else { return None };
        let PatKind::Variant { path, name, args: inside, record: None } = &first.kind else { return None };

        if !path.is_empty() || !inside.is_empty() || behind.is_empty() {
            return None;
        }

        self.enum_with_variant(name, of)?;
        let (parts, _) = self.variant_payload(name, of, &first.span)?;
        (parts.len() == behind.len()).then(|| (name.clone(), parts))
    }

    fn broken_pats(&mut self, pats: &'a [Pat], binds: &mut Vec<(String, Ty)>) {
        pats.iter().for_each(|p| self.pat(p, &Ty::Error, binds));
    }

    /// Has an error been found in `p`? Then what it matches isn't known.
    pub(super) fn is_broken(&self, p: &Pat) -> bool {
        self.errors.iter().any(|e| p.span.contains(&e.span.start))
    }

    /// The names of one pattern, or of the parameters of one closure.
    pub(super) fn bind_all(&mut self, binds: Vec<(String, Ty)>, span: &Span) {
        for (i, (name, _)) in binds.iter().enumerate() {
            if binds[..i].iter().any(|b| b.0 == *name) {
                self.error("duplicate-name", span, format!("`{name}` is bound twice here"));
            }
        }

        for (name, ty) in binds {
            self.bind(&name, ty);
        }
    }

    fn fields_of_struct(
        &mut self,
        fields: &'a [(String, Pat)],
        rest: bool,
        st: &Ty,
        span: &Span,
        binds: &mut Vec<(String, Ty)>,
    ) {
        self.given_once(fields, |p| &p.span);

        for (f, fp) in fields {
            let ft = self.field_type(st, f, &fp.span);
            self.pat(fp, &ft, binds);
        }

        let Ty::Con(n, _) = self.resolve(st) else { return };
        let Some(info) = self.structs.get(&n).filter(|_| !rest) else { return };
        let declared: Vec<String> = info.fields.iter().map(|f| f.0.clone()).collect();

        if self.interface(&n, span).is_none_or(|(_, listed)| listed.fields) {
            self.leaves_out(&n, &declared, fields, span);
        } else if fields.is_empty() && !declared.is_empty() {
            self.error_of_rest(span, format!("this leaves out the private fields of `{n}`"));
        }
    }

    /// `{ name }` where `of` has more fields.
    fn leaves_out(&mut self, of: &str, declared: &[String], fields: &[(String, Pat)], span: &Span) {
        let missing: Vec<&String> = declared.iter().filter(|d| !fields.iter().any(|(f, _)| f == *d)).collect();

        // What isn't a field has been told already.
        if missing.is_empty() || fields.iter().any(|(f, _)| !declared.contains(f)) {
            return;
        }

        let missing: Vec<String> = missing.iter().map(|d| format!("`{d}`")).collect();
        let word = if missing.len() == 1 { "field" } else { "fields" };
        self.error_of_rest(span, format!("this leaves out the {word} {} of `{of}`", few(&missing)));
    }

    fn error_of_rest(&mut self, span: &Span, message: String) {
        let e = self.error("type-mismatch", span, message);
        e.help = Some("if you don't need the rest, write `..` at the end".into());
        e.fix = crate::fix::add_rest(span);
    }

    /// Does `Reverse x` mean the struct of a crate, and not a variant with that name?
    fn is_that_struct(&self, of: &str, name: &str, t: &Ty) -> bool {
        match self.resolve(t) {
            _ if !self.structs.contains_key(of) => false,
            Ty::Con(n, _) if n == of => true,
            Ty::Var(_) => self.enums_named_with(name).is_empty(),
            _ => self.enum_with_variant(name, t).is_none(),
        }
    }

    /// `Reverse x`, where a crate has a `struct Reverse<T>(pub T)`.
    fn tuple_struct(&mut self, of: &str, args: &'a [Pat], t: &Ty, span: &Span, binds: &mut Vec<(String, Ty)>) {
        let st = self.struct_type(of, span);
        self.expect(t, &st, span);
        self.tuple_structs.insert(span.clone());

        let short = crate::link::short_name(of);
        let fields: Vec<&str> = self.structs[of].fields.iter().map(|f| f.0.as_str()).collect();
        let parts = fields.iter().filter(|f| f.parse::<usize>().is_ok()).count();

        if parts == args.len() {
            for (i, a) in args.iter().enumerate() {
                let part = self.field_type(&st, &i.to_string(), &a.span);
                self.pat(a, &part, binds);
            }

            return;
        }

        let (message, help) = match (parts, &fields[..]) {
            (0, []) => (format!("a `{short}` shows nothing that a pattern can name"), "use its methods".to_string()),
            (0, all) => (format!("`{short}` has fields with names"), format!("write `{short} {{ {}, .. }}`", all[0])),
            _ => {
                let message = format!("`{short}` holds {}, but the pattern names {}", values(parts), args.len());
                (message, "write `_` for a value that you don't need".to_string())
            }
        };

        self.error("type-mismatch", span, message).help = Some(help);
        self.broken_pats(args, binds);
    }

    pub(super) fn enum_with_variant(&self, name: &str, t: &Ty) -> Option<String> {
        if let Ty::Con(n, _) = self.resolve(t) {
            if self.enums.get(&n).is_some_and(|e| e.variants.iter().any(|v| v.name == name)) {
                return Some(n);
            }
        }

        None
    }

    /// The enums with a variant `name` that the program can mean without a type
    /// that says so. Those that it only gets from a Rust crate aren't.
    pub(super) fn enums_named_with(&self, name: &str) -> Vec<String> {
        let all = self.enums_with.get(name).into_iter().flatten();
        all.filter(|n| !self.unnamed.is_some_and(|u| u.contains(*n))).cloned().collect()
    }

    /// Does only the type of the place say which enum `.Ready` is from? Several have one, or only an
    /// enum of a crate that the program never names.
    pub(super) fn needs_its_type(&self, name: &str) -> bool {
        self.enums_with.get(name).is_some_and(|all| all.len() > 1 || self.enums_named_with(name).is_empty())
    }

    /// The name of an enum that isn't the library's, and its variants.
    pub(super) fn variants_of(&self, t: &Ty, span: &Span) -> Option<(String, String)> {
        let Ty::Con(n, _) = self.resolve(t) else { return None };
        let info = self.enums.get(&n).filter(|_| !n.starts_with("Rust."))?;
        let is_library = self.library.iter().any(|part| part.contains(&info.at));

        if is_library || info.variants.is_empty() || self.interface(&n, span).is_some_and(|(_, l)| !l.fields) {
            return None;
        }

        let all: Vec<String> = info.variants.iter().map(|v| format!("`{}`", v.name)).collect();
        let all = if all.len() <= 8 { list(&all) } else { few(&all) };
        Some((crate::link::short_name(&n).to_string(), all))
    }

    /// `A.Up` is a variant of `A`, so the value is an `A`. Does it hold?
    fn enum_of_path(&mut self, path: &[String], variant: &str, t: &Ty, span: &Span) -> bool {
        let full = path.join(".");
        let written = crate::link::short_name(&full);
        let own = match self.self_ty.last() {
            Some(Ty::Con(n, _)) if written == "Self" => n.clone(),
            _ => full.clone(),
        };

        let Some(of) = self.enums.get(&own).filter(|e| e.variants.iter().any(|v| v.name == variant)) else {
            let near = self.near_variant(variant, &Ty::Con(own.clone(), vec![]));
            let near = near.filter(|_| self.enums.contains_key(&own));
            let outside = self.near_names.and_then(|names| names.get(written));
            let known = self.variants_of(&Ty::Con(own.clone(), vec![]), span);
            let e = self.error("unknown-name", span, format!("`{written}` has no variant `{variant}`"));

            if let Some(near) = near {
                e.fix = Fix::rename_first(span, variant, &near);
                e.help = Some(format!("did you mean `{written}.{near}`?"));
            } else if let Some(near) = outside {
                e.fix = Fix::rename_first(span, written, near);
                e.help = Some(format!("did you mean `{near}.{variant}`?"));
            } else if let Some((_, all)) = known {
                e.help = Some(format!("it has {all}"));
            }

            return false;
        };

        let count = of.params.len();

        match self.resolve(t) {
            Ty::Con(n, _) if n == own => {}
            Ty::Var(_) => {
                let args = (0..count).map(|_| self.fresh(Kind::Any, span)).collect();
                self.expect(t, &Ty::Con(own, args), span);
            }
            Ty::Error => {}
            other => {
                let has_too = matches!(&other, Ty::Con(n, _) if self.enum_with_variant(variant, t).as_ref() == Some(n));
                let value = self.show(&other);
                let message =
                    format!("`{written}.{variant}` is a variant of `{written}`, but this value has the type `{value}`");
                let e = self.error("type-mismatch", span, message);

                if has_too {
                    e.help = Some(format!("write `.{variant}` for the variant of `{value}`"));
                }

                return false;
            }
        }

        true
    }

    /// The payload types of variant `name` of the enum `t` is (or, if `t`
    /// is unknown, the one enum that has such a variant).
    pub(super) fn variant_payload(
        &mut self,
        name: &str,
        t: &Ty,
        span: &Span,
    ) -> Option<(Vec<Ty>, Option<Vec<String>>)> {
        let enum_name = match self.enum_with_variant(name, t) {
            Some(n) => n,
            None => {
                let mut cands = self.enums_named_with(name);
                // `None` is that of `Option`, whatever else has one.
                if let ("Some" | "None" | "Ok" | "Err", true) = (name, cands.len() > 1) {
                    cands.retain(|n| matches!(n.as_str(), "Option" | "Result"));
                }

                match cands.len() {
                    0 if self.enums_with.get(name).is_some_and(|all| all.len() == 1) => {
                        let of = self.enums_with[name][0].clone();
                        let short = crate::link::short_name(&of).to_string();
                        let message = format!("nothing says here that `.{name}` is one of `{of}`");
                        let e = self.error("annotation-needed", span, message);
                        e.help = Some(format!("write `use {of}` above, and `{short}.{name}` here"));
                        return None;
                    }
                    0 => {
                        let wanted = self.wanted_enums.get(span).filter(|_| matches!(self.resolve(t), Ty::Var(_)));
                        let t = &wanted.unwrap_or(t).clone();
                        let near = self.near_variant(name, t);
                        let known = self.variants_of(t, span);
                        let message = match &known {
                            Some((of, _)) => format!("`{of}` has no variant `{name}`"),
                            None => format!("no enum in scope has a variant `{name}`"),
                        };
                        let e = self.error("unknown-name", span, message);
                        e.fix = near.as_ref().and_then(|near| Fix::rename_first(span, name, near));
                        e.help = match near {
                            Some(near) => Some(format!("did you mean `.{near}`?")),
                            None => known.map(|(_, all)| format!("it has {all}")),
                        };
                        return None;
                    }
                    1 => cands[0].clone(),
                    _ => {
                        // The nearest first: those of this file are, and the library's aren't.
                        let far = |n: &String| {
                            let at = self.enums[n].at;
                            (self.library.iter().any(|part| part.contains(&at)), at.abs_diff(span.start))
                        };
                        cands.sort_by_cached_key(|n| (far(n), n.clone()));
                        let e = self.error(
                            "annotation-needed",
                            span,
                            format!("more than one enum has a variant `{name}`: {}", few(&cands)),
                        );
                        e.help = Some(format!("write the path, as in `{}.{name}`", cands[0]));
                        return None;
                    }
                }
            }
        };

        self.variant_enums.insert(span.clone(), enum_name.clone());
        let info = &self.enums[&enum_name];
        let params = info.params.clone();
        let v = info.variants.iter().find(|v| v.name == name).unwrap();
        let (payload_ast, names) = (v.payload.clone(), v.record.clone());
        let args: Vec<Ty> = params.iter().map(|_| self.fresh(Kind::Any, span)).collect();
        let et = Ty::Con(enum_name, args.clone());
        self.expect(t, &et, span);
        let map: HashMap<String, Ty> = params.into_iter().zip(args).collect();
        let payload = payload_ast.iter().map(|p| self.conv_type(p, &map, span)).collect();
        Some((payload, names))
    }

    /// The interface that hides something of the type `tn` from the code at
    /// `span`.
    pub(super) fn interface(&self, tn: &str, span: &Span) -> Option<(&'a Interface, &'a Listed)> {
        let i = self.interfaces.iter().find(|i| i.types.contains_key(tn))?;

        if i.inside.iter().any(|r| r.contains(&span.start)) {
            return None;
        }

        Some((i, &i.types[tn]))
    }

    /// Only its own module sees inside an abstract struct.
    pub(super) fn private_field(&mut self, tn: &str, field: &str, span: &Span) -> bool {
        let Some((i, listed)) = self.interface(tn, span) else { return false };

        if listed.fields || !self.structs.contains_key(tn) {
            return false;
        }

        if i.file.is_empty() {
            self.private_to_package(&format!("the field `{field}`"), tn, span);
            return true;
        }

        let e = self.error(
            "private",
            span,
            format!("the field `{field}` of `{tn}` is private: `{}` lists the type without its fields", i.file),
        );
        e.help = Some("use one of its methods, or list the fields there".into());
        true
    }

    fn private_to_package(&mut self, what: &str, of: &str, span: &Span) {
        let e = self.error("private", span, format!("{what} of `{of}` is private to its package"));
        e.help = Some("other packages see what a module's `.nzi` lists, and this one has none".into());
    }

    pub(super) fn need_unsafe(&mut self, span: &Span, what: &str) {
        if !self.trusted {
            let e = self.error("needs-unsafe", span, format!("{what} needs `unsafe`"));
            e.help = Some("write `unsafe` before it, with a `// SAFETY:` comment that says why it is sound".into());
        }
    }

    pub(super) fn private_method(&mut self, tn: &str, id: NodeId, name: &str, span: &Span) {
        if self.node_def(id).is_unsafe {
            self.need_unsafe(span, &format!("calling `{name}`"));
        }

        let NodeId::Method(n) = id else { return };

        if self.method_defs[n].2.is_some() {
            return; // a trait's method
        }

        let Some((i, listed)) = self.interface(tn, span) else { return };

        if listed.has_rust_derive && crate::rust_crates::is_foreign(self.node_def(id)) {
            return; // `parse` of a `deriving Rust.clap.Parser`
        }

        if i.file.is_empty() {
            return self.private_to_package(&format!("the method `{name}`"), tn, span);
        }

        let is_near = i.package.iter().any(|part| part.contains(&span.start));

        if listed.in_package.contains(name) && !is_near {
            let e = self.error("private", span, format!("the method `{name}` of `{tn}` is private to its package"));
            e.help = Some(format!("`{}` lists it with `package val`", i.file));
        } else if !listed.methods.contains(name) {
            let e = self.error(
                "private",
                span,
                format!("the method `{name}` of `{tn}` is private: `{}` doesn't list it", i.file),
            );
            e.help = Some(format!("add a `val {name} : …` line there to make it public"));
        }
    }

    pub(super) fn struct_type(&mut self, name: &str, span: &Span) -> Ty {
        let n = self.structs[name].params.len();
        let args = (0..n).map(|_| self.fresh(Kind::Any, span)).collect();
        Ty::Con(name.to_string(), args)
    }

    pub(super) fn field_type(&mut self, st: &Ty, field: &str, span: &Span) -> Ty {
        let Ty::Con(n, args) = self.resolve(st) else { return Ty::Error };
        self.private_field(&n, field, span);
        let Some(info) = self.structs.get(&n) else { return Ty::Error };
        let params = info.params.clone();
        let Some((_, ft)) = info.fields.iter().find(|(f, _)| f == field) else {
            let fields: Vec<String> = info.fields.iter().map(|f| f.0.clone()).collect();
            self.no_field(&n, field, &fields, span);
            return Ty::Error;
        };
        let ft: &Type = ft;
        let map: HashMap<String, Ty> = params.into_iter().zip(args).collect();
        self.conv_type(ft, &map, span)
    }
}
