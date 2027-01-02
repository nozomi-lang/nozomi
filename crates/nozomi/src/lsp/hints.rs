//! `textDocument/inlayHint`: the types that the code leaves out, in the places where
//! `nozomi types` writes them.
//!
//! They come from the check that also made the errors, so a request checks nothing.

use crate::lsp::nav::{
    borrows_of, expr_type, find_source_file, is_main, resolve_at, Resolved, SymbolIndex, TypeFormatter,
};
use crate::lsp::position::{LineIndex, LspRange, PositionEncoding};
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::annotate::{self, Edit};
use nozomi_compiler::ast::*;
use nozomi_compiler::build::Analysis;
use nozomi_compiler::check::open_types::borrows_of_closure;
use nozomi_compiler::check::{CheckError, Ty};
use nozomi_compiler::json::Json;
use nozomi_syntax::parser::is_made_up;
use std::path::Path;

/// The hints in `range` of a file, of which the editor has the text `open`.
pub fn hints(
    analysis: &Analysis,
    doc_path: &Path,
    open: Option<&str>,
    range: LspRange,
    std_cache: &StdCache,
    encoding: PositionEncoding,
) -> Option<Json> {
    let (file, text) = find_source_file(analysis, doc_path, std_cache)?;

    if range.end < range.start {
        return Some(Json::Array(Vec::new()));
    }

    // After a newer edit, the places would be wrong. The editor asks again.
    if open.is_some_and(|open| open != text) {
        return None;
    }

    let lines = LineIndex::new(text);
    let mut hints = Hints {
        analysis,
        symbols: SymbolIndex::build(&analysis.file),
        doc_path,
        std_cache,
        asked: lines.range_to_span(&range, encoding),
        text,
        file,
        has_borrows: analysis.errors.is_empty()
            || analysis.are_types_right && !analysis.borrows.is_empty() && !analysis.has_old_borrows,
        found: Vec::new(),
    };
    hints.items(&analysis.file.items, None);

    let Hints { mut found, asked, .. } = hints;
    found.retain(|(at, _)| asked.start <= *at && *at <= asked.end);
    found.sort_by_key(|(at, _)| *at);
    found.dedup();
    // `x` in `let same x =` ends the parameter and the header. Editors don't agree on the order
    // of two hints in one place.
    found.dedup_by(|next, hint| {
        let is_same_place = next.0 == hint.0;

        if is_same_place {
            hint.1.push_str(&next.1);
        }

        is_same_place
    });

    let as_json = |(at, label): (usize, String)| {
        let trimmed = label.trim_start();
        let mut fields = vec![
            ("position".into(), lines.offset_to_position(at, encoding).to_json()),
            ("label".into(), Json::Str(trimmed.into())),
            ("kind".into(), Json::Int(1)), // a type
        ];

        if trimmed.len() < label.len() {
            fields.push(("paddingLeft".into(), Json::Bool(true)));
        }

        Json::Object(fields)
    };
    Some(Json::Array(found.into_iter().map(as_json).collect()))
}

struct Hints<'a> {
    analysis: &'a Analysis,
    symbols: SymbolIndex<'a>,
    doc_path: &'a Path,
    std_cache: &'a StdCache,
    /// The part of `text` that the editor shows.
    asked: Span,
    text: &'a str,
    /// Where `text` is in the program.
    file: Span,
    /// In a program with an error in its syntax or types, nothing says what it borrows, or
    /// which types can be any type.
    has_borrows: bool,
    /// Offsets in `text`.
    found: Vec<(usize, String)>,
}

impl<'a> Hints<'a> {
    fn items(&mut self, items: &'a [Stmt], of: Option<&'a ImplDef>) {
        for item in items {
            match item {
                Stmt::Fns { fns, .. } => fns.iter().for_each(|f| self.item(f, |s, names| s.function(f, of, names))),
                Stmt::Impl(imp) => self.items(&imp.items, Some(imp)),
                Stmt::Trait(def) => {
                    for f in functions(&def.items) {
                        // Its `val` line has the types.
                        self.item(f, |s, names| {
                            s.name_signature(f, names);
                            s.expr(&f.body, names);
                        });
                    }
                }
                Stmt::Const { span, .. } if self.is_asked(span) => {
                    self.stmt(item, &mut TypeFormatter::new(self.analysis, span.clone(), &[]));
                }
                _ => {}
            }
        }
    }

    /// A function that isn't in another one: the letters for its types start again.
    fn item(&mut self, f: &'a FnDef, show: impl FnOnce(&mut Self, &mut TypeFormatter)) {
        if self.is_asked(&f.span) {
            show(self, &mut TypeFormatter::new(self.analysis, f.span.clone(), &f.generics));
        }
    }

    fn is_asked(&self, span: &Span) -> bool {
        let Some(at) = self.here(span) else { return false };
        at.start <= self.asked.end && self.asked.start <= at.end
    }

    /// A place of the program as one in `text`.
    fn here(&self, span: &Span) -> Option<Span> {
        let is_here = self.file.start <= span.start && span.end <= self.file.end;
        is_here.then(|| span.start - self.file.start..span.end - self.file.start)
    }

    /// Shows what an edit would write around the text that is there.
    fn show(&mut self, (at, new): Edit) {
        let Some((before, after)) = new.split_once(&self.text[at.clone()]) else { return };
        let parts = [(at.start, before), (at.end, after)];
        self.found.extend(parts.into_iter().filter(|p| !p.1.is_empty()).map(|(at, part)| (at, part.to_string())));
    }

    /// Gives the types that can be any type a letter, and returns the new ones.
    fn name_signature(&self, f: &FnDef, names: &mut TypeFormatter) -> Vec<String> {
        let Some(ty) = self.analysis.fn_types.get(&f.span).filter(|_| self.has_borrows) else { return Vec::new() };

        // The arguments of a program are text if nothing else says what they are.
        if is_main(self.analysis, f) {
            names.name_all(ty, "String");
        }

        let known = names.letters().len();
        names.give_letters(ty);
        names.letters()[known..].to_vec()
    }

    fn function(&mut self, f: &'a FnDef, of: Option<&'a ImplDef>, names: &mut TypeFormatter) {
        let letters = self.name_signature(f, names);

        if let Some(at) = self.here(&f.span) {
            let edit = annotate::generics(self.text, at.clone(), &letters.join(", "), "");
            edit.into_iter().for_each(|edit| self.show(edit));

            if let Some(Ty::Fn(params, result)) = self.analysis.fn_types.get(&f.span) {
                let params = &params[usize::from(f.receiver.is_some()).min(params.len())..];

                for (p, given) in f.params.iter().zip(params) {
                    self.param(p, &given.ty, names);
                }

                self.result(f, at, result, of, names);
            }
        }

        f.params.iter().filter_map(|p| p.default.as_ref()).for_each(|d| self.expr(d, names));
        self.expr(&f.body, names);
    }

    fn param(&mut self, p: &Param, ty: &Ty, names: &mut TypeFormatter) {
        if p.ty.is_some() || !self.has_borrows || !takes_values(ty) || !names.is_known(ty) {
            return;
        }

        let Some(at) = self.here(&p.pat.span) else { return };
        let ty = names.format_ty_with_borrow(ty, self.analysis.borrows.get(&p.pat.span.start));

        let edit = match p.label {
            Some(_) => annotate::label(self.text, at, &ty),
            // `&x` becomes `(&x: &T)`: a hint can't take the `&` away.
            None => annotate::parameter(self.text, at, &ty).map(|(at, new)| match at.is_empty() {
                true => (at, new),
                false => (at.clone(), format!("({}: {ty})", &self.text[at])),
            }),
        };
        edit.into_iter().for_each(|edit| self.show(edit));
    }

    fn result(&mut self, f: &'a FnDef, at: Span, ty: &Ty, of: Option<&ImplDef>, names: &mut TypeFormatter) {
        let ty = match ty {
            Ty::Con(n, awaited) if f.is_async && n == ASYNC => &awaited[0],
            ty => ty,
        };
        // `let main () : () =` says nothing.
        let is_plain_main = is_main(self.analysis, f) && matches!(ty, Ty::Tuple(items) if items.is_empty());

        if f.ret.is_some() || is_plain_main || !names.is_known(ty) || self.is_cut_off(&f.body.span) {
            return;
        }

        let promised = of.and_then(|of| self.promised(f, of));

        if promised.is_none() && !self.says_borrows(ty, &f.body, false) {
            return;
        }

        let ty = names.format_ty_with_borrow(ty, promised.or_else(|| borrows_of_closure(&f.body)).as_ref());
        let end = self.here(&f.body.span).and_then(|body| annotate::header_end(self.text, at.start, body.start));
        end.into_iter().for_each(|end| self.show((end..end, format!(" : {ty}"))));
    }

    /// What this `try` makes of an error with the `impl From` of a crate, right after the word.
    /// The step `|> try f` has the span of the whole pipe.
    fn made_error(&mut self, e: &Expr, span: &Span, names: &mut TypeFormatter) {
        let Some(ty) = self.analysis.made_errors.get(span) else { return };
        let Some(at) = self.here(&e.span).filter(|at| self.text[at.clone()].starts_with("try")) else { return };
        self.found.push((at.start + "try".len(), format!(" into {}", names.format_ty(ty))));
    }

    /// What the trait says that this method returns. The type that was found has no borrows.
    fn promised(&self, f: &FnDef, of: &ImplDef) -> Option<Type> {
        let name = nozomi_compiler::eval::type_last_name(of.trait_name.as_ref()?)?;
        let item = of.items.iter().find_map(|i| match i {
            Stmt::Type(t) if f.name == "next" && t.name == "Item" => t.ty.clone(),
            _ => None,
        });
        let val = || {
            self.symbols.traits.get(name.as_str())?.items.iter().find_map(|i| match i {
                Stmt::Val(v) if v.name == f.name => Some(v.ret.clone()),
                _ => None,
            })
        };
        item.map(|item| Type::Option(Box::new(item))).or_else(val)
    }

    /// Does the text stop being Nozomi in this code, or right after it? Then its type may be
    /// that of a part.
    fn is_cut_off(&self, span: &Span) -> bool {
        let is_in = |at: usize| {
            span.start <= at && (at <= span.end || self.analysis.sources.whole()[span.end..at].trim().is_empty())
        };
        self.analysis.errors.iter().any(|e| e.code == "syntax" && is_in(e.span.start))
    }

    /// The type of a name for `value`, if that is known and the value doesn't say it.
    fn type_of(&self, value: &'a Expr, at: &Span, names: &mut TypeFormatter) -> Option<String> {
        let ty = expr_type(self.analysis, value).filter(|ty| names.is_known(ty))?;

        if self.is_cut_off(&value.span) || !self.says_borrows(ty, value, false) {
            return None;
        }

        // The error says it: `1 + "x"` is no number.
        let is_wrong = |e: &CheckError| value.span.start <= e.span.start && e.span.end <= value.span.end;

        if names.is_open_number(ty) && self.analysis.errors.iter().any(is_wrong) {
            return None;
        }

        // `let r = &n` is a `&u32`, which only a program without errors knows.
        if !self.has_borrows && !has_function(ty) && !(self.is_copied(ty) && self.is_new(value)) {
            return None;
        }

        let borrows = borrows_of(self.analysis, value, at.start);
        let shown = names.format_ty_with_borrow(ty, borrows.as_deref());
        (!self.says_type(value, &shown)).then_some(shown)
    }

    /// Nothing keeps what a function borrows, so that can only be seen in the code that makes it.
    /// In a list, an Option or a tuple, only functions that borrow nothing are known.
    fn says_borrows(&self, ty: &Ty, value: &'a Expr, is_inside: bool) -> bool {
        if !has_function(ty) {
            return true;
        }

        match (&value.kind, ty) {
            (ExprKind::Move(value), _) => self.says_borrows(ty, value, is_inside),
            (ExprKind::Block(stmts), _) => match stmts.last() {
                Some(Stmt::Expr(value)) => self.says_borrows(ty, value, is_inside),
                _ => false,
            },
            (ExprKind::Closure { types, unit, body, .. }, Ty::Fn(params, result)) => {
                let params = &params[usize::from(*unit).min(params.len())..];
                let is_said = types.iter().zip(params).all(|(written, p)| match written {
                    Some(ty) => !is_inside || !has_borrow(ty),
                    None => takes_values(&p.ty),
                });
                let is_new = self.has_borrows || has_function(result) || self.is_copied(result) && self.is_new(body);
                is_said && is_new && self.says_borrows(result, body, is_inside)
            }
            (ExprKind::Array(items), Ty::Con(_, of)) if of.len() == 1 => {
                items.iter().all(|item| self.says_borrows(&of[0], item, true))
            }
            (ExprKind::Tuple(items), Ty::Tuple(of)) => {
                items.iter().zip(of).all(|(item, ty)| self.says_borrows(ty, item, true))
            }
            (ExprKind::Call(f, args), Ty::Con(name, of)) if name == "Option" && is_name(f, "Some") => {
                args.iter().all(|arg| self.says_borrows(&of[0], &arg.value, true))
            }
            (ExprKind::Name(name), Ty::Fn(..)) => !is_made_up(name) && self.is_function_without_borrows(value),
            _ => is_name(value, "None"),
        }
    }

    fn is_function_without_borrows(&self, name: &Expr) -> bool {
        let at = self.here(&name.span).map(|at| at.end);
        let found = at.and_then(|at| resolve_at(self.analysis, &self.symbols, self.doc_path, at, self.std_cache));
        let Some(Resolved::Fn { def, .. }) = found else { return false };

        let borrows_nothing = |p: &Param| match p.ty.as_ref().or(self.analysis.borrows.get(&p.pat.span.start)) {
            Some(ty) => !has_borrow(ty),
            None => self.has_borrows,
        };
        let gives_function = match self.analysis.fn_types.get(&def.span) {
            Some(Ty::Fn(_, result)) => has_function(result),
            _ => true,
        };
        !gives_function
            && def.receiver.is_none()
            && def.params.iter().all(borrows_nothing)
            && !def.ret.as_ref().is_some_and(has_borrow)
    }

    /// Is this a number, `bool`, `char` or `()`?
    fn is_copied(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Con(name, of) => of.is_empty() && name.starts_with(|c: char| c.is_ascii_lowercase()),
            Ty::Tuple(items) => items.is_empty(),
            Ty::Var(v) => self.analysis.numbers.contains_key(v),
            _ => false,
        }
    }

    /// Is this a new number, and surely not the place of one?
    fn is_new(&self, value: &'a Expr) -> bool {
        let is_chosen = matches!(
            value.kind,
            ExprKind::Block(_) | ExprKind::If { .. } | ExprKind::IfLet { .. } | ExprKind::Match { .. }
        );
        let gives_place = |written: &Option<&Type>| matches!(written, Some(Type::Ref { .. }));
        !is_chosen
            && !self.analysis.sources.text(&value.span).contains('&')
            && !self.results_of(value).iter().any(gives_place)
    }

    /// The results, as they are written, of all functions with the name of the one that this calls.
    fn results_of(&self, value: &'a Expr) -> Vec<Option<&'a Type>> {
        let name = match &value.kind {
            ExprKind::Call(f, _) | ExprKind::Binary(BinOp::Pipe, _, f) => return self.results_of(f),
            ExprKind::Name(name) | ExprKind::Field(_, name) => name.as_str(),
            _ => return Vec::new(),
        };
        let free = self.symbols.free_fns.get(name).copied();
        let methods = self.symbols.methods.values().flatten().map(|m| m.0).filter(|f| f.name == name);
        let vals = self.symbols.traits.values().flat_map(|t| &t.items).filter_map(|i| match i {
            Stmt::Val(v) if v.name == name => Some(Some(&v.ret)),
            _ => None,
        });
        free.into_iter().chain(methods).map(|f| f.ret.as_ref()).chain(vals).collect()
    }

    fn says_type(&self, value: &Expr, ty: &str) -> bool {
        match &value.kind {
            ExprKind::Unit | ExprKind::Bool(_) | ExprKind::Char(_) | ExprKind::Str(_) => true,
            ExprKind::Int(_, Some(_)) => true,
            ExprKind::Int(_, None) => ty == "a whole number",
            ExprKind::Float(..) => ty == "f64",
            ExprKind::Unary(UnOp::Neg, value) => self.says_type(value, ty),
            ExprKind::Struct { .. } => self.names_type(&value.span, ty),
            _ => false,
        }
    }

    /// Is this `Point { … }`, where `ty` is `Point`?
    fn names_type(&self, span: &Span, ty: &str) -> bool {
        let Some((name, _)) = self.analysis.sources.text(span).split_once('{') else { return false };
        let name = name.trim();
        name == ty || name == "Self" || name.split('.').any(|part| part == ty)
    }

    fn stmt(&mut self, s: &'a Stmt, names: &mut TypeFormatter) {
        match s {
            Stmt::Let { pat, ty, value, else_, span } => {
                // `_ = f x` has no place for a type.
                if ty.is_none() && span.start < pat.span.start {
                    let shown = self.type_of(value, &pat.span, names).filter(|ty| !self.names_type(&pat.span, ty));
                    let shown = shown.zip(self.here(&pat.span));
                    let edit = shown.and_then(|(ty, at)| annotate::name(self.text, at, &ty));
                    edit.into_iter().for_each(|edit| self.show(edit));
                }

                self.expr(value, names);
                else_.iter().for_each(|e| self.expr(e, names));
            }
            Stmt::Const { ty, value, span, .. } => {
                if let (None, Some(ty)) = (ty, self.type_of(value, span, names)) {
                    let place = self.here(span).zip(self.here(&value.span));
                    let end = place.and_then(|(at, value)| annotate::header_end(self.text, at.start, value.start));
                    end.into_iter().for_each(|end| self.show((end..end, format!(": {ty}"))));
                }

                self.expr(value, names);
            }
            Stmt::Fns { fns, .. } => fns.iter().for_each(|f| self.function(f, None, names)),
            Stmt::Assign { target, value, .. } => self.exprs([target, value], names),
            Stmt::For { iter, body, .. } => self.exprs([iter, body], names),
            Stmt::While { cond, body, .. } => self.exprs([cond, body], names),
            Stmt::Return { value, guard, .. } => self.exprs(value.iter().chain(guard), names),
            Stmt::Fail { value, guard, .. } => self.exprs([value].into_iter().chain(guard), names),
            Stmt::Continue { guard, .. } | Stmt::Break { guard, .. } => self.exprs(guard, names),
            Stmt::Expr(e) => self.expr(e, names),
            _ => {}
        }
    }

    fn exprs(&mut self, all: impl IntoIterator<Item = &'a Expr>, names: &mut TypeFormatter) {
        all.into_iter().for_each(|e| self.expr(e, names));
    }

    fn arms(&mut self, arms: &'a [Arm], names: &mut TypeFormatter) {
        arms.iter().for_each(|arm| self.exprs(arm.guard.iter().chain([&arm.body]), names));
    }

    /// Finds the `let`s inside an expression, and the arguments that a call looks inside of.
    fn expr(&mut self, e: &'a Expr, names: &mut TypeFormatter) {
        if let Some((steps, at)) = self.analysis.led.get(&e.span).zip(self.here(&e.span)) {
            let (at, open, close) = annotate::behind(self.text, at, *steps);
            self.found.push((at.start, open));

            if !close.is_empty() {
                self.found.push((at.end, close));
            }
        }

        match &e.kind {
            ExprKind::Block(stmts) => stmts.iter().for_each(|s| self.stmt(s, names)),
            ExprKind::Str(parts) | ExprKind::Tagged { parts, .. } => {
                let holes = parts.iter().filter_map(|p| match p {
                    StrPart::Hole { expr, .. } => Some(expr),
                    StrPart::Text(_) => None,
                });
                self.exprs(holes, names);
            }
            ExprKind::Field(e, _)
            | ExprKind::Unary(_, e)
            | ExprKind::Ref { expr: e, .. }
            | ExprKind::Dyn(e)
            | ExprKind::Move(e)
            | ExprKind::Unsafe(e)
            | ExprKind::Await(e)
            | ExprKind::Exit(e)
            | ExprKind::Closure { body: e, .. } => self.expr(e, names),
            ExprKind::Call(f, args) => self.exprs([&**f].into_iter().chain(args.iter().map(|a| &a.value)), names),
            ExprKind::Binary(BinOp::Pipe, a, b) if matches!(b.kind, ExprKind::Try { .. }) => {
                self.made_error(b, &e.span, names);
                self.exprs([&**a, &**b], names);
            }
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::Range { start: a, end: b, .. } => {
                self.exprs([&**a, &**b], names)
            }
            ExprKind::Tuple(items) | ExprKind::Array(items) => self.exprs(items, names),
            ExprKind::Struct { fields, .. } => self.exprs(fields.iter().map(|f| &f.1), names),
            ExprKind::RecordUpdate { base, fields } => {
                self.exprs([&**base].into_iter().chain(fields.iter().map(|f| &f.1)), names)
            }
            ExprKind::If { cond: a, then: b, else_ } | ExprKind::IfLet { value: a, then: b, else_, .. } => {
                self.exprs([&**a, &**b].into_iter().chain(else_.as_deref()), names)
            }
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee, names);
                self.arms(arms, names);
            }
            ExprKind::Function(arms) => self.arms(arms, names),
            ExprKind::Try { expr, label } => {
                self.made_error(e, &e.span, names);

                let label = match label {
                    Some(TryLabel::Context(e) | TryLabel::Error(e)) => Some(&**e),
                    Some(TryLabel::Variant { payload, .. }) => payload.as_deref(),
                    None => None,
                };
                self.exprs([&**expr].into_iter().chain(label), names);
            }
            ExprKind::Unit
            | ExprKind::Bool(_)
            | ExprKind::Int(..)
            | ExprKind::Float(..)
            | ExprKind::Char(_)
            | ExprKind::Bytes(_)
            | ExprKind::Name(_)
            | ExprKind::Variant(_)
            | ExprKind::End
            | ExprKind::Todo => {}
        }
    }
}

fn is_name(value: &Expr, name: &str) -> bool {
    matches!(&value.kind, ExprKind::Name(n) if n == name)
}

fn has_borrow(ty: &Type) -> bool {
    nozomi_compiler::print::ty(ty).contains('&')
}

fn has_function(ty: &Ty) -> bool {
    match ty {
        Ty::Fn(..) => true,
        Ty::Con(_, items) | Ty::Tuple(items) => items.iter().any(has_function),
        _ => false,
    }
}

/// A parameter without a type is a value, and if it is a function, it takes values. What a
/// function deeper in it borrows isn't known.
fn takes_values(ty: &Ty) -> bool {
    match ty {
        Ty::Fn(params, result) => !params.iter().any(|p| has_function(&p.ty)) && !has_function(result),
        _ => !has_function(ty),
    }
}

fn functions(items: &[Stmt]) -> impl Iterator<Item = &FnDef> {
    items.iter().flat_map(|i| if let Stmt::Fns { fns, .. } = i { &fns[..] } else { &[] })
}
