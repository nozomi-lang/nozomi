//! `nozomi interface`: a draft of the `.nzi` file for a module.

use crate::ast::{FnDef, ImplDef, ListedSelf, Receiver, Span, Stmt, TraitDef, Type, ValDef};
use crate::core::MethodFields;
use crate::eval::type_last_name;
use nozomi_syntax::lexer::{lex, Punct, TokenKind};
use nozomi_syntax::parser::parse_file;
use nozomi_syntax::table::{HashMap, New};

/// The functions and constants that have one of these places in them.
pub(crate) fn around(items: &[Stmt], places: &[usize]) -> Vec<Span> {
    let mut found = Vec::new();
    let mut add = |span: Span| {
        if places.iter().any(|at| span.contains(at)) {
            found.push(span);
        }
    };
    each(items, &mut |item| add(item));
    found
}

/// Leaves out what `around` found.
pub(crate) fn without(items: &mut Vec<Stmt>, holes: &[Span]) {
    let is_kept = |start: usize| !holes.iter().any(|hole| hole.contains(&start));
    items.retain_mut(|item| match item {
        Stmt::Fns { fns, .. } => {
            fns.retain(|f| is_kept(f.span.start));
            !fns.is_empty()
        }
        Stmt::Impl(ImplDef { items, .. }) | Stmt::Trait(TraitDef { items, .. }) => {
            without(items, holes);
            true
        }
        Stmt::Const { span, .. } => is_kept(span.start),
        _ => true,
    });
}

fn each(items: &[Stmt], add: &mut impl FnMut(Span)) {
    for item in items {
        match item {
            Stmt::Fns { fns, .. } => fns.iter().for_each(|f| add(f.span.start..f.body.span.end)),
            Stmt::Impl(ImplDef { items, .. }) | Stmt::Trait(TraitDef { items, .. }) => each(items, add),
            Stmt::Const { value, span, .. } => add(span.start..value.span.end),
            _ => {}
        }
    }
}

/// The draft for a file that has all its types written out. `listed` is the
/// text of the `.nzi` it has: some types and defaults are only there. `fields`
/// are the ones that a method has to list, so that the module can call it.
pub fn draft(source: &str, listed: &str, mut fields: MethodFields) -> String {
    let (file, _) = parse_file(source);
    fields.extend(listed_fields(listed));
    let d = Draft { source, defaults: defaults(listed), fields };
    let (mut uses, mut out) = (Vec::new(), types_of(listed));
    let mut last_was_const = false;
    let is_listed = |name: &str| {
        let has_it = |item: &Stmt| matches!(item, Stmt::Trait(t) if t.name == name);
        parse_file(listed).0.items.iter().any(has_it)
    };

    for item in &file.items {
        let is_const = matches!(item, Stmt::Const { .. });

        let text = match item {
            Stmt::Use { names, .. } => {
                uses.extend(names.iter().map(|n| &n.path));
                continue;
            }
            Stmt::Trait(t) if is_listed(&t.name) => continue,
            _ => d.item(item),
        };

        if text.is_empty() {
            continue;
        }

        if !(out.is_empty() || is_const && last_was_const) {
            out.push('\n');
        }

        out.push_str(&text);
        last_was_const = is_const;
    }

    let words: Vec<&str> = out.split(|c: char| !c.is_alphanumeric() && c != '_').collect();
    uses.retain(|path| path.last().is_some_and(|name| words.contains(&name.as_str())));
    let mut uses: String = uses.iter().map(|path| format!("use {}\n", path.join("."))).collect();

    if !uses.is_empty() {
        uses.push('\n');
    }

    nozomi_syntax::format::format(&(uses + &out))
}

/// The types that an interface shows, which its source doesn't have.
fn types_of(listed: &str) -> String {
    let d = Draft { source: listed, defaults: HashMap::new(), fields: HashMap::new() };
    let items = parse_file(listed).0.items;
    let is_here = |item: &&Stmt| match item {
        Stmt::Struct(s) => !s.fields.is_empty(),
        Stmt::Enum(_) | Stmt::Type(_) | Stmt::Trait(_) => true,
        _ => false,
    };
    let shown = items.iter().filter(is_here).map(|item| match item {
        Stmt::Struct(s) => d.whole_type(&s.span),
        item => d.item(item),
    });
    shown.collect::<Vec<_>>().join("\n")
}

/// The defaults of labels in `val` lines, by the type, function and label.
fn defaults(listed: &str) -> HashMap<[String; 3], &str> {
    let mut found = HashMap::new();
    let mut add = |of: String, item: &Stmt| {
        let Stmt::Val(v) = item else { return };

        for p in &v.params {
            if let (Some(label), Some(default)) = (&p.label, &p.default) {
                found.insert([of.clone(), v.name.clone(), label.clone()], &listed[default.span.clone()]);
            }
        }
    };

    for item in &parse_file(listed).0.items {
        match item {
            Stmt::Impl(i) => {
                let of = type_last_name(&i.ty).unwrap_or_default();
                i.items.iter().for_each(|item| add(of.clone(), item));
            }
            item => add(String::new(), item),
        }
    }

    found
}

/// The `{ log }` of `&mut self { log }` in the `val` lines.
fn listed_fields(listed: &str) -> MethodFields {
    let mut found = HashMap::new();

    for item in parse_file(listed).0.items {
        let Stmt::Impl(i) = item else { continue };

        for item in i.items {
            if let Stmt::Val(ValDef { name, listed_self: Some(ListedSelf { fields: Some(fields), .. }), .. }) = item {
                found.insert([type_last_name(&i.ty).unwrap_or_default(), name], fields);
            }
        }
    }

    found
}

struct Draft<'a> {
    source: &'a str,
    defaults: HashMap<[String; 3], &'a str>,
    fields: MethodFields,
}

impl Draft<'_> {
    fn text(&self, span: &Span) -> &str {
        self.source[span.clone()].trim_end()
    }

    /// The `///` lines above an item, and the item.
    fn documented(&self, start: usize, indent: &str, item: &str) -> String {
        self.with_above(start, indent, item, |line| line.starts_with('/'))
    }

    /// A type with all of its fields has the attributes for its Rust derives too.
    fn whole_type(&self, span: &Span) -> String {
        self.with_above(span.start, "", self.text(span), |line| !line.starts_with("#[expect"))
    }

    fn with_above(&self, start: usize, indent: &str, item: &str, is_shown: impl Fn(&str) -> bool) -> String {
        let line_start = self.source[..start].rfind('\n').map_or(0, |at| at + 1);
        let above = self.source[..line_start].lines().rev().map(str::trim);
        let above = above.take_while(|l| l.starts_with("///") || l.starts_with("#["));
        let mut lines: Vec<&str> = above.filter(|l| is_shown(l)).collect();
        lines.reverse();
        lines.push(item);
        lines.iter().map(|line| format!("{indent}{line}\n")).collect()
    }

    fn is_test(&self, start: usize) -> bool {
        let mut above = self.source[..start].lines().rev().map(str::trim).skip_while(|l| l.is_empty());
        above.by_ref().take_while(|l| l.starts_with("///") || l.starts_with("#[")).any(|l| l == "#[test]")
    }

    fn item(&self, item: &Stmt) -> String {
        match item {
            // Its fields stay private: they are only in the source.
            Stmt::Struct(s) if !s.is_distinct => {
                self.documented(s.span.start, "", self.text(&s.span).lines().next().unwrap_or_default())
            }
            Stmt::Struct(s) => self.documented(s.span.start, "", self.text(&s.span)),
            Stmt::Enum(e) => self.whole_type(&e.span),
            Stmt::Type(t) => self.documented(t.span.start, "", self.text(&t.span)),
            Stmt::Mod { span, .. } => self.documented(span.start, "", self.text(span)),
            Stmt::Trait(t) => {
                let head = self.documented(t.span.start, "", self.text(&t.span).lines().next().unwrap_or_default());
                head + &t.items.iter().map(|i| self.member(i, "default ", None)).collect::<String>()
            }
            Stmt::Impl(i) => {
                let lines = i.items.iter().filter(|m| i.trait_name.is_none() || matches!(m, Stmt::Type(_)));
                let head = self.documented(i.span.start, "", self.text(&i.span).lines().next().unwrap_or_default());
                head + &lines.map(|m| self.member(m, "", Some(&i.ty))).collect::<String>()
            }
            Stmt::Fns { fns, .. } => {
                let shown = fns.iter().filter(|f| f.name != "main" && !self.is_test(f.span.start));
                shown.map(|f| self.documented(f.span.start, "", &self.val(f, None))).collect::<Vec<_>>().join("\n")
            }
            Stmt::Const { name, ty, span, .. } => {
                self.documented(span.start, "", &format!("val {name} : {}", self.ty(ty.as_ref(), None)))
            }
            _ => String::new(),
        }
    }

    /// A line of a trait or an `impl` for the type `of`.
    fn member(&self, item: &Stmt, before: &str, of: Option<&Type>) -> String {
        match item {
            Stmt::Fns { fns, .. } => fns
                .iter()
                .map(|f| self.documented(f.span.start, "  ", &format!("{before}{}", self.val(f, of))))
                .collect(),
            Stmt::Val(v) => self.documented(v.span.start, "  ", self.text(&v.span)),
            Stmt::Type(t) => self.documented(t.span.start, "  ", self.text(&t.span)),
            _ => String::new(),
        }
    }

    fn val(&self, f: &FnDef, of: Option<&Type>) -> String {
        let mut parts: Vec<String> = Vec::new();
        parts.extend(f.receiver.as_ref().map(|r| {
            let written = match r {
                Receiver::Ref => "&self",
                Receiver::RefMut => "&mut self",
                Receiver::Value => "self",
            };

            match self.fields.get(&[of.and_then(type_last_name).unwrap_or_default(), f.name.clone()]) {
                Some(fields) if !fields.is_empty() => format!("{written} {{ {} }}", fields.join(", ")),
                _ => written.to_string(),
            }
        }));

        for p in &f.params {
            let ty = self.ty(p.ty.as_ref(), of);
            parts.push(match &p.label {
                Some(label) => {
                    let place = [of.and_then(type_last_name).unwrap_or_default(), f.name.clone(), label.clone()];
                    let own = p.default.as_ref().map(|e| self.text(&e.span));
                    let default = own.or(self.defaults.get(&place).copied());
                    format!("~{label}:{ty}{}", default.map(|text| format!(" = {text}")).unwrap_or_default())
                }
                None => ty,
            });
        }

        if parts.is_empty() {
            parts.push("()".into());
        }

        let is_async = if f.is_async { "async " } else { "" };
        parts.push(format!("{is_async}{}", self.ty(f.ret.as_ref(), of)));
        let is_unsafe = if f.is_unsafe { "unsafe " } else { "" };
        format!("{is_unsafe}val {}{} : {}", f.name, self.generics(f), parts.join(" -> "))
    }

    /// `<T: Ord>`, as it is written after the function's name.
    fn generics(&self, f: &FnDef) -> &str {
        let rest = &self.source[f.span.start..f.body.span.start];
        let tokens = lex(rest).tokens;
        let Some(name) = tokens.iter().position(|t| rest[t.range.clone()] == f.name) else { return "" };
        let mut depth = 0;

        for t in &tokens[name + 1..] {
            match t.kind {
                TokenKind::Punct(Punct::Lt) => depth += 1,
                TokenKind::Punct(Punct::Gt) => depth -= 1,
                _ => {}
            }

            if depth == 0 {
                let end = if t.kind == TokenKind::Punct(Punct::Gt) { t.range.end } else { tokens[name].range.end };
                return &rest[tokens[name].range.end..end];
            }
        }

        ""
    }

    /// Inside its `impl`, a type without parameters is `Self`.
    fn ty(&self, ty: Option<&Type>, of: Option<&Type>) -> String {
        let text = ty.map_or("_".into(), crate::print::ty);
        let Some(Type::Path { segments, args }) = of else { return text };

        if !args.is_empty() {
            return text;
        }

        let of = segments.join(".");
        let words = text.split_inclusive(|c: char| !c.is_alphanumeric() && c != '_' && c != '.');
        let own = |word: &str| {
            word.strip_prefix(&of)
                .filter(|rest| !rest.starts_with(char::is_alphanumeric) && !rest.starts_with(['_', '.']))
                .map(|rest| format!("Self{rest}"))
        };
        words.map(|word| own(word).unwrap_or(word.into())).collect()
    }
}

#[cfg(test)]
mod tests {
    /// They stay with the fields that they are about.
    #[test]
    fn attributes_go_with_the_fields() {
        let hidden = "#[serde(untagged)]\nstruct Order deriving Rust.serde.Serialize\n  id: u64\n";
        let shown =
            "#[serde(untagged)]\nenum State deriving Rust.serde.Serialize\n  #[serde(rename = \"o\")]\n  | Open\n";
        let draft = super::draft(&format!("{hidden}\n{shown}"), "", Default::default());
        assert_eq!(draft, format!("struct Order deriving Rust.serde.Serialize\n\n{shown}"));
    }
}
