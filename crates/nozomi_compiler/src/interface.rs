//! `nozomi interface`: a draft of the `.nzi` file for a module.

use crate::ast::{
    EnumDef, FnDef, ImplDef, ListedSelf, Receiver, Span, Stmt, StructDef, TraitDef, Type, TypeItem, UsedName, ValDef,
};
use crate::core::MethodFields;
use crate::eval::type_last_name;
use nozomi_syntax::lexer::{lex, Punct, TokenKind};
use nozomi_syntax::parser::parse_file;
use nozomi_syntax::table::{HashMap, HashSet, New};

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

/// The functions and constants in this part of the program.
pub(crate) fn functions_in(items: &[Stmt], part: &Span) -> Vec<Span> {
    let mut found = Vec::new();
    each(items, &mut |item| found.push(item));
    found.retain(|item| part.contains(&item.start));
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
/// are the ones that a method has to list, so that the module can call it. The
/// structs in `open` show their fields.
pub fn draft(source: &str, listed: &str, mut fields: MethodFields, open: &HashSet<String>) -> String {
    let (file, _) = parse_file(source);
    fields.extend(listed_fields(listed));
    let d = Draft { source, defaults: defaults(listed), fields, open };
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
    let open = HashSet::new();
    let d = Draft { source: listed, defaults: HashMap::new(), fields: HashMap::new(), open: &open };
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

/// The structs with fields that only the source shows.
pub fn hidden(source: &str) -> HashSet<String> {
    let of_item = |item| match item {
        Stmt::Struct(s) if !s.is_distinct && !s.fields.is_empty() => Some(s.name),
        _ => None,
    };
    parse_file(source).0.items.into_iter().filter_map(of_item).collect()
}

/// The source without what is only in its interface now: whole types, and the lines of traits.
/// An example is a test, which would run twice, so its comment goes too. Nothing else changes, also
/// not the layout.
pub fn without_listed(source: &str, open: &HashSet<String>) -> String {
    let (file, _) = parse_file(source);
    let lines = Lines { source };
    let mut gone: Vec<Span> = Vec::new();

    for item in &file.items {
        match item {
            Stmt::Struct(StructDef { name, is_distinct, span, .. }) if *is_distinct || open.contains(name) => {
                gone.push(lines.whole(span));
            }
            Stmt::Enum(EnumDef { span, .. }) | Stmt::Type(TypeItem { span, .. }) => gone.push(lines.whole(span)),
            Stmt::Trait(t) if !has_bodies(t) => gone.push(lines.whole(&t.span)),
            Stmt::Trait(t) => {
                gone.extend(lines.examples(t.span.start));

                for item in &t.items {
                    match item {
                        Stmt::Fns { fns, .. } => gone.extend(fns.iter().flat_map(|f| lines.examples(f.span.start))),
                        Stmt::Val(ValDef { span, .. }) | Stmt::Type(TypeItem { span, .. }) => {
                            gone.extend(lines.docs(span.start));
                            gone.push(lines.of(span));
                        }
                        _ => {}
                    }
                }
            }
            Stmt::Impl(i) => {
                gone.extend(lines.examples(i.span.start));
                let fns = i.items.iter().filter_map(|i| if let Stmt::Fns { fns, .. } = i { Some(fns) } else { None });
                let listed = fns.flatten().filter(|_| i.trait_name.is_none());
                gone.extend(listed.flat_map(|f| lines.examples(f.span.start)));
            }
            Stmt::Fns { fns, .. } => {
                let listed = fns.iter().filter(|f| lines.is_listed(f));
                gone.extend(listed.flat_map(|f| lines.examples(f.span.start)));
            }
            Stmt::Struct(StructDef { span, .. }) | Stmt::Const { span, .. } => gone.extend(lines.examples(span.start)),
            _ => {}
        }
    }

    // The interface has the `use` of a name that only these types have.
    let moved: String = gone.iter().map(|span| &source[span.clone()]).collect();
    let rest = cut(source, &gone);
    let times = |text: &str, name: &str| lex(text).tokens.iter().filter(|t| text[t.range.clone()] == *name).count();

    for item in &file.items {
        let Stmt::Use { names, span } = item else { continue };
        let [UsedName { path, .. }] = &names[..] else { continue };

        if path.last().is_some_and(|name| times(&moved, name) > 0 && times(&rest, name) == 1) {
            gone.push(lines.of(span));
        }
    }

    gone.sort_by_key(|span| span.start);
    cut(source, &gone)
}

fn cut(source: &str, gone: &[Span]) -> String {
    let mut out = String::new();
    let mut at = 0;

    for span in gone {
        out.push_str(&source[at..span.start]);
        at = span.end;
        let is_after_gap = out.is_empty() || out.ends_with("\n\n");

        while is_after_gap && source[at..].starts_with('\n') {
            at += 1;
        }
    }

    out.push_str(&source[at..]);
    out
}

fn has_bodies(t: &TraitDef) -> bool {
    t.items.iter().any(|item| matches!(item, Stmt::Fns { .. }))
}

struct Lines<'a> {
    source: &'a str,
}

impl Lines<'_> {
    /// An item with the comments and attributes above it, and the comment behind it.
    fn whole(&self, span: &Span) -> Span {
        let above = self.above(span.start, |line| line.starts_with("//") || line.starts_with("#["));
        above.start..self.of(span).end
    }

    fn of(&self, span: &Span) -> Span {
        let end = span.start + self.source[span.clone()].trim_end().len();
        let end = self.source[end..].find('\n').map_or(self.source.len(), |at| end + at + 1);
        self.above(span.start, |_| false).start..end
    }

    /// The `///` lines above an item.
    fn docs(&self, start: usize) -> Vec<Span> {
        let mut at = self.above(start, |line| line.starts_with("///") || line.starts_with("#["));
        let mut docs = Vec::new();

        for line in self.source[at.clone()].split_inclusive('\n') {
            let end = at.start + line.len();

            if line.trim_start().starts_with("///") {
                docs.push(at.start..end);
            }

            at.start = end;
        }

        docs
    }

    fn examples(&self, start: usize) -> Vec<Span> {
        let docs = self.docs(start);
        let has_one = docs.iter().any(|line| crate::link::has_examples(&self.source[line.clone()]));
        if has_one {
            docs
        } else {
            Vec::new()
        }
    }

    fn above(&self, start: usize, is_part: impl Fn(&str) -> bool) -> Span {
        let end = self.source[..start].rfind('\n').map_or(0, |at| at + 1);
        let lines = self.source[..end].split_inclusive('\n').rev().take_while(|line| is_part(line.trim()));
        end - lines.map(str::len).sum::<usize>()..end
    }

    /// Is this function in the draft?
    fn is_listed(&self, f: &FnDef) -> bool {
        let mut above = self.source[..f.span.start].lines().rev().map(str::trim).skip_while(|l| l.is_empty());
        let is_test =
            above.by_ref().take_while(|l| l.starts_with("///") || l.starts_with("#[")).any(|l| l == "#[test]");
        f.name != "main" && !is_test
    }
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
    /// The structs that show their fields.
    open: &'a HashSet<String>,
}

impl Draft<'_> {
    fn text(&self, span: &Span) -> &str {
        self.source[span.clone()].trim_end()
    }

    /// The `///` lines above an item, and the item.
    fn documented(&self, start: usize, indent: &str, item: &str) -> String {
        self.with_above(start, indent, item, |line| line.starts_with('/'))
    }

    /// A type with all of its fields has the attributes for its Rust derives too. It goes from
    /// the source, so all comments go along.
    fn whole_type(&self, span: &Span) -> String {
        let whole = self.source[Lines { source: self.source }.whole(span)].lines();
        whole.filter(|line| !line.starts_with("#[expect")).map(|line| format!("{line}\n")).collect()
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

    fn item(&self, item: &Stmt) -> String {
        match item {
            // Its fields stay private: they are only in the source.
            Stmt::Struct(s) if !s.is_distinct && !self.open.contains(&s.name) => {
                self.documented(s.span.start, "", self.text(&s.span).lines().next().unwrap_or_default())
            }
            Stmt::Struct(s) => self.whole_type(&s.span),
            Stmt::Enum(e) => self.whole_type(&e.span),
            Stmt::Type(t) => self.whole_type(&t.span),
            Stmt::Trait(t) if !has_bodies(t) => self.whole_type(&t.span),
            Stmt::Mod { span, .. } => self.documented(span.start, "", self.text(span)),
            Stmt::Trait(t) => {
                let head = self.documented(t.span.start, "", self.text(&t.span).lines().next().unwrap_or_default());
                // With a line of its own, the body of a default method says nothing new.
                let lines = |f: &FnDef| t.items.iter().any(|i| matches!(i, Stmt::Val(v) if v.name == f.name));
                let is_told = |i: &&Stmt| matches!(i, Stmt::Fns { fns, .. } if fns.iter().all(lines));
                let items = t.items.iter().filter(|i| !is_told(i));
                head + &items.map(|i| self.member(i, "default ", None)).collect::<String>()
            }
            Stmt::Impl(i) => {
                let lines = i.items.iter().filter(|m| i.trait_name.is_none() || matches!(m, Stmt::Type(_)));
                let head = self.documented(i.span.start, "", self.text(&i.span).lines().next().unwrap_or_default());
                head + &lines.map(|m| self.member(m, "", Some(&i.ty))).collect::<String>()
            }
            Stmt::Fns { fns, .. } => {
                let lines = Lines { source: self.source };
                let shown = fns.iter().filter(|f| lines.is_listed(f));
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
        let draft = super::draft(&format!("{hidden}\n{shown}"), "", Default::default(), &Default::default());
        assert_eq!(draft, format!("struct Order deriving Rust.serde.Serialize\n\n{shown}"));
    }
}
