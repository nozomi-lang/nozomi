//! Small changes to a right program that often leave it right: a name for a value, a `&` more or
//! less, a part in a function of its own. `changed_programs.rs` tries them.

use nozomi_compiler::ast::*;
use nozomi_syntax::parser::parse_file;
use std::collections::HashMap;
use std::ops::Range;

/// One change: what to write in place of some parts of the text, and at its end.
#[derive(Debug, Clone)]
pub struct Change {
    pub kind: &'static str,
    pub edits: Vec<(Range<usize>, String)>,
    pub tail: String,
}

impl Change {
    /// Can both be made in the same program?
    pub fn is_apart(&self, other: &Change) -> bool {
        let touch = |a: &Range<usize>, b: &Range<usize>| match (a.is_empty(), b.is_empty()) {
            (true, true) => false,
            (true, false) => b.start < a.start && a.start < b.end,
            (false, true) => a.start < b.start && b.start < a.end,
            _ => a.start < b.end && b.start < a.end,
        };
        self.edits.iter().all(|a| other.edits.iter().all(|b| !touch(&a.0, &b.0)))
    }
}

pub fn changed<'a>(source: &str, changes: impl IntoIterator<Item = &'a Change>) -> String {
    let (mut edits, mut tails) = (Vec::new(), Vec::new());

    for change in changes {
        edits.extend(change.edits.iter());

        if !change.tail.is_empty() && !tails.contains(&&change.tail) {
            tails.push(&change.tail);
        }
    }

    edits.sort_by_key(|(at, _)| (at.start, at.end));
    let (mut text, mut done) = (String::new(), 0);

    for (at, new) in edits {
        text += &source[done..at.start];
        text += new;
        done = at.end;
    }

    text += &source[done..];

    for tail in tails {
        text += "\n";
        text += tail;
    }

    text
}

/// All changes that `source` has a place for.
pub fn changes(source: &str) -> Vec<Change> {
    let items = parse_file(source).0.items;
    let mut walk =
        Walk { source, found: Vec::new(), line: None, names: Vec::new(), methods: HashMap::new(), is_async: false };
    walk.methods = walk.as_methods(&items);
    walk.items(&items);
    // One part of a change can be inside another one.
    walk.found.retain(|c| {
        let mut places: Vec<&Range<usize>> = c.edits.iter().map(|e| &e.0).collect();
        places.sort_by_key(|at| (at.start, at.end));
        places.windows(2).all(|two| two[0].end <= two[1].start)
    });
    walk.found
}

/// The program in two files: `main` with what it uses from the other, and all the rest.
pub fn in_two_files(source: &str, rest: &str) -> Option<(String, String)> {
    let items = parse_file(source).0.items;
    let starts: Vec<usize> = items.iter().map(|item| start_of(source, span_of(item).start)).collect();
    let (mut main, mut other) = (String::new(), String::new());

    for (i, item) in items.iter().enumerate() {
        let text = &source[starts[i]..starts.get(i + 1).copied().unwrap_or(source.len())];

        match item {
            Stmt::Fns { fns, .. } if fns.iter().any(|f| f.name == "main") => main += text,
            Stmt::Use { .. } => {
                main.insert_str(0, text);
                other.insert_str(0, text);
            }
            Stmt::Mod { .. } => return None,
            _ => other += text,
        }
    }

    let has_main = parse_file(&main).0.items.len() > parse_file(&other).0.items.iter().filter(is_use).count();
    let is_whole = !source.contains("Crate.") && !other.trim().is_empty();
    (has_main && is_whole).then(|| (format!("mod {rest}\nuse Crate.{rest}.*\n{main}"), other))
}

fn is_use(item: &&Stmt) -> bool {
    matches!(item, Stmt::Use { .. })
}

/// Where the comments and attributes above an item begin.
fn start_of(source: &str, item: usize) -> usize {
    let mut start = source[..item].rfind('\n').map_or(0, |n| n + 1);

    while let Some(end) = start.checked_sub(1) {
        let line = source[..end].rfind('\n').map_or(0, |n| n + 1);

        if !source[line..end].starts_with(['/', '#']) {
            break;
        }

        start = line;
    }

    start
}

/// A statement that starts its line.
#[derive(Clone)]
struct Line {
    start: usize,
    indent: usize,
}

/// What an expression is for.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    Value,
    /// It is changed or lent: another value in its place is something else.
    Place,
    /// `f` in `f x`
    Called,
}

struct Walk<'s> {
    source: &'s str,
    found: Vec<Change>,
    line: Option<Line>,
    /// All names of values in the function around this.
    names: Vec<String>,
    /// The functions that could be a method of a trait.
    methods: HashMap<String, AsMethod>,
    is_async: bool,
}

/// How a function is called as a method of a trait.
struct AsMethod {
    count: usize,
    tail: String,
}

impl Walk<'_> {
    fn text(&self, at: &Span) -> &str {
        self.source.get(at.clone()).unwrap_or_default()
    }

    fn add(&mut self, kind: &'static str, edits: Vec<(Range<usize>, String)>) {
        self.add_with(kind, edits, String::new());
    }

    fn add_with(&mut self, kind: &'static str, edits: Vec<(Range<usize>, String)>, tail: String) {
        self.found.push(Change { kind, edits, tail });
    }

    /// Another number for each new name.
    fn number(&self) -> usize {
        self.found.len()
    }

    fn items(&mut self, items: &[Stmt]) {
        for item in items {
            match item {
                Stmt::Fns { fns, .. } => fns.iter().for_each(|f| self.item(f)),
                Stmt::Impl(d) => self.items(&d.items),
                Stmt::Struct(d) => self.derives(&d.span, &d.name, &d.deriving),
                Stmt::Enum(d) => self.derives(&d.span, &d.name, &d.deriving),
                _ => {}
            }
        }
    }

    /// Each function whose first parameter is of an own type, with a trait that has it.
    fn as_methods(&self, items: &[Stmt]) -> HashMap<String, AsMethod> {
        let is_plain = |name: &str| {
            items.iter().any(|item| match item {
                Stmt::Struct(d) => d.name == name && d.generics.is_empty(),
                Stmt::Enum(d) => d.name == name && d.generics.is_empty(),
                _ => false,
            })
        };
        let fns = items.iter().filter_map(|item| if let Stmt::Fns { fns, .. } = item { Some(fns) } else { None });
        let one = |f: &FnDef| {
            let is_simple = f.generics.is_empty() && !f.is_async && f.receiver.is_none() && !f.params.is_empty();
            let has_labels = f.params.iter().any(|p| p.label.is_some());
            (is_simple && !has_labels).then_some(())?;
            let head = f.span.start..f.body.span.start;
            let equals = self.text(&head).trim_end().len() + head.start;
            let result = self.text(&self.result_type(head.start..equals.checked_sub(1)?)?).trim().to_string();
            let types = f.params.iter().map(|p| {
                let start = p.pat.span.end;
                let text = self.source[start..self.end_of_type(start)?].trim_start_matches([':', ' ']);
                Some(text.trim().to_string())
            });
            let types: Vec<String> = types.collect::<Option<_>>()?;
            let of = types[0].trim_start_matches("&mut ").trim_start_matches('&').to_string();
            let sign = types[0].strip_suffix(of.as_str())?;
            is_plain(&of).then_some(())?;

            let (name, more) = (&f.name, &types[1..]);
            let given: String = (1..=more.len()).map(|i| format!(" a{i}")).collect();
            let typed: String = more.iter().enumerate().map(|(i, t)| format!(" (a{}: {t})", i + 1)).collect();
            let listed: String = more.iter().map(|t| format!(" -> {}", inside(t))).collect();
            let borrow = if sign.is_empty() { "&" } else { sign };
            let result = result.trim_start_matches([':', ' ']);
            let mut tail = format!(
                "trait Has_{name}\n  val has_{name} : {sign}self{listed} -> {result}\n\n\
                 impl Has_{name} for {of}\n  let has_{name} {sign}self{given} = {name} self{given}\n\n\
                 let by_{name}<T: Has_{name}> (it: {sign}T){typed} : {result} = it.has_{name}{given}\n"
            );

            if !sign.is_empty() {
                tail += &format!(
                    "\nlet dyn_{name} (it: {borrow}dyn Has_{name}){typed} : {result} = it.has_{name}{given}\n"
                );
            }

            Some((name.clone(), AsMethod { count: types.len(), tail }))
        };
        fns.flatten().filter_map(one).collect()
    }

    /// `size order 2` through a trait.
    fn through_a_trait(&mut self, e: &Expr) {
        let ExprKind::Call(f, args) = &e.kind else { return };
        let ExprKind::Name(name) = &f.kind else { return };
        let Some(method) = self.methods.get(name).filter(|m| m.count == args.len()) else { return };
        let (tail, has_dyn) = (method.tail.clone(), method.tail.contains("let dyn_"));
        let texts: Vec<String> = args.iter().map(|a| self.text(&a.value.span).to_string()).collect();

        if texts.iter().any(|t| t.is_empty() || t.contains('\n')) {
            return;
        }

        let more: String = texts[1..].iter().map(|t| format!(" ({t})")).collect();
        let first = &texts[0];
        let place = first.trim_start_matches("&mut ").trim_start_matches('&');
        let lent = if first.starts_with('&') { first.clone() } else { format!("&({first})") };
        let mut put = |kind, new: String| self.add_with(kind, vec![(e.span.clone(), new)], tail.clone());
        put("a method of an own trait", format!("(({place}).has_{name}{more})"));
        put("a function for all types with an own trait", format!("(by_{name} ({first}){more})"));

        if has_dyn {
            put("a method behind a `dyn`", format!("(dyn_{name} (dyn {lent}){more})"));
        }
    }

    /// The type in one more derive.
    fn derives(&mut self, at: &Span, name: &str, deriving: &[String]) {
        let line = self.source[at.start..].find('\n').map_or(self.source.len(), |n| at.start + n);
        let head = &self.source[at.start..line];

        if !head.contains(name) || head.contains(['<', '/']) {
            return;
        }

        for (kind, more) in [
            ("one more `Clone`", "Clone"),
            ("one more `Eq`", "Eq"),
            ("one more `Ord`", "Eq, Ord"),
            ("one more `Hash`", "Eq, Hash"),
            ("one more `Default`", "Default"),
        ] {
            let new: Vec<&str> = more.split(", ").filter(|t| !deriving.iter().any(|d| d == t)).collect();
            let word = if deriving.is_empty() { " deriving " } else { ", " };

            if !new.is_empty() {
                self.add(kind, vec![(line..line, format!("{word}{}", new.join(", ")))]);
            }
        }
    }

    fn item(&mut self, f: &FnDef) {
        self.names = f.params.iter().flat_map(|p| names_in(&p.pat)).collect();
        self.names.extend(bound_in(&f.body));
        self.line = None;
        self.is_async = f.is_async;
        self.function(f, false);
    }

    fn function(&mut self, f: &FnDef, is_local: bool) {
        for p in f.params.iter().filter(|p| p.ty.is_some()) {
            let start = p.pat.span.end;
            let Some(end) = self.end_of_type(start) else { continue };
            self.add("no type of a parameter", vec![(start..end, String::new())]);
            let ty =
                start + (self.source[start..end].len() - self.source[start..end].trim_start_matches([':', ' ']).len());

            match self.source[ty..].starts_with('&') {
                true if self.source[ty..].starts_with("&mut") => {}
                true => self.add("a parameter by value", vec![(ty..ty + 1, String::new())]),
                false => self.add("a parameter by `&`", vec![(ty..ty, "&".into())]),
            }
        }

        let head = f.span.start..f.body.span.start;
        let equals = self.source[head.clone()].trim_end().len() + head.start;

        if self.source[head.start..equals].ends_with('=') {
            let result = self.result_type(head.start..equals - 1);

            if let Some(at) = &result {
                self.add("no type of a result", vec![(at.clone(), " ".into())]);
            }

            let is_plain = f.generics.is_empty() && !f.is_async && !f.unit_param && f.receiver.is_none();

            if is_local && is_plain && f.params.iter().all(|p| p.label.is_none()) {
                let name = format!("let {}", f.name);

                if self.source[head.start..].starts_with(&name) {
                    let after = head.start + name.len();
                    let arrow = (result.map_or(equals - 1, |r| r.start)..equals, " ->".to_string());
                    self.add("a function as a `fun`", vec![(after..after, " = fun".into()), arrow]);
                }
            }
        }

        self.expr(&f.body, Role::Value);
    }

    /// Where the type after a pattern ends: at the `)` around both.
    fn end_of_type(&self, start: usize) -> Option<usize> {
        let mut depth = 0;
        self.source[start..].trim_start().starts_with(':').then_some(())?;

        for (i, c) in self.source[start..].char_indices() {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' if depth == 0 => return Some(start + i),
                ')' | ']' => depth -= 1,
                '=' if depth == 0 => return Some(start + self.source[start..start + i].trim_end().len()),
                '\n' => return None,
                _ => {}
            }
        }

        None
    }

    /// ` : u32 ` before the `=` of a function.
    fn result_type(&self, head: Range<usize>) -> Option<Range<usize>> {
        let (mut depth, mut found) = (0, None);
        let text = self.text(&head);

        for (i, c) in text.char_indices() {
            match c {
                '(' | '[' | '<' => depth += 1,
                ')' | ']' => depth -= 1,
                '>' if !text[..i].ends_with('-') => depth -= 1,
                ':' if depth == 0 => found = Some(i),
                _ => {}
            }
        }

        let start = head.start + self.source[head.start..head.start + found?].trim_end().len();
        Some(start..head.end)
    }

    fn stmts(&mut self, stmts: &[Stmt]) {
        let outer = self.line.clone();
        let places: Vec<Option<(Line, Span)>> = stmts.iter().map(|s| self.place(s)).collect();

        for (i, s) in stmts.iter().enumerate() {
            self.line = places[i].as_ref().map(|p| p.0.clone());

            if let Some((line, span)) = &places[i] {
                if let Some(Some((_, next))) = places.get(i + 1) {
                    let swapped =
                        vec![(span.clone(), self.text(next).to_string()), (next.clone(), self.text(span).to_string())];
                    self.add("two statements swapped", swapped);
                }

                self.whole(s, line, span, i + 1 == stmts.len());
            }

            if let Stmt::Let { pat, value, else_: None, .. } = s {
                self.inlined(pat, value, s, &stmts[i + 1..]);
            }

            self.stmt(s);
        }

        self.line = outer;
    }

    fn place(&self, s: &Stmt) -> Option<(Line, Span)> {
        let span = span_of(s);
        let start = self.source[..span.start].rfind('\n').map_or(0, |n| n + 1);
        let before = &self.source[start..span.start];
        (before.trim().is_empty() && !before.is_empty()).then(|| (Line { start, indent: before.len() }, span))
    }

    /// Changes of a statement as a whole.
    fn whole(&mut self, s: &Stmt, line: &Line, span: &Span, is_last: bool) {
        if matches!(s, Stmt::Let { .. } | Stmt::Fns { .. } | Stmt::Const { .. }) {
            return;
        }

        let text = self.text(span).to_string();
        let (pad, deeper) = (" ".repeat(line.indent), text.replace('\n', "\n  "));
        let within = |head: &str| vec![(span.clone(), format!("{head}\n{pad}  {deeper}"))];

        if !is_last {
            self.add("a statement twice", vec![(span.end..span.end, format!("\n{pad}{text}"))]);
            self.add("a statement in an `if`", within("if true then"));
            self.add("a statement in a loop", within("for _ in 0..2"));
        }

        self.add(
            "a statement in a `match`",
            within(&format!("match Some 1u8 with\n{pad}  | None -> ()\n{pad}  | _ ->")),
        );

        if let Some((call, body)) = self.part(&[], std::slice::from_ref(s)) {
            let body = body.replace(&format!("\n{pad}"), "\n  ");
            let tail = format!("let {call} =\n  {body}\n", call = call.0);
            self.add_with("statements in a function", vec![(span.clone(), call.1)], tail);
        }
    }

    /// The name with the parameters of a new function for this, a call of it, and its body.
    fn part(&self, exprs: &[&Expr], stmts: &[Stmt]) -> Option<((String, String), String)> {
        let span = match (exprs, stmts) {
            ([e], _) => e.span.clone(),
            (_, [s]) => span_of(s),
            _ => return None,
        };
        let text = self.text(&span);

        if ["return", "break", "continue", "fail", "await", "try "].iter().any(|word| text.contains(word)) {
            return None;
        }

        let (mut own, mut used, mut changed) = (Vec::new(), Vec::new(), Vec::new());
        let mut see = |e: &Expr| match &e.kind {
            ExprKind::Name(name) => used.push((name.clone(), e.span.clone())),
            ExprKind::Ref { mutable: true, expr } => changed.extend(root(expr)),
            _ => {}
        };
        exprs.iter().for_each(|e| each(e, &mut see));
        stmts.iter().for_each(|s| each_in(s, &mut see));
        exprs.iter().for_each(|e| own.extend(bound_in(e)));
        stmts.iter().for_each(|s| own.extend(bound_by(s)));
        stmts.iter().for_each(|s| assigned(s, &mut changed));

        let (mut names, mut body) = (Vec::new(), text.to_string());

        for (name, _) in &used {
            let is_there = name == "self" || self.names.contains(name);

            if is_there && !own.contains(name) && !names.contains(name) {
                names.push(name.clone());
            }
        }

        // From the end, so that the places before stay right.
        for (name, at) in used.iter().rev().filter(|(name, _)| name == "self") {
            let at = at.start - span.start..at.end - span.start;
            (body.get(at.clone()) == Some(name)).then(|| body.replace_range(at, "me"));
        }

        let part = format!("part_{}", self.number());
        let params: String = names.iter().map(|n| if n == "self" { " me".into() } else { format!(" {n}") }).collect();
        let params = if names.is_empty() { " ()".into() } else { params };
        let given = |n: &String| if changed.contains(n) { format!(" &mut {n}") } else { format!(" {n}") };
        let args: String = names.iter().map(given).collect();
        Some(((format!("{part}{params}"), format!("{part}{args}")), body))
    }

    /// The value of a `let` where its name is used, and its name with or without `mut`.
    fn inlined(&mut self, pat: &Pat, value: &Expr, s: &Stmt, rest: &[Stmt]) {
        let PatKind::Bind { name, mutable } = &pat.kind else { return };
        let Some((line, span)) = self.place(s) else { return };
        let between = self.text(&(pat.span.end..value.span.start)).to_string();

        if between.trim_start().starts_with(':') && between.trim_end().ends_with('=') {
            let gap = if between.contains('\n') { return } else { " = " };
            self.add("no type of a name", vec![(pat.span.end..value.span.start, gap.into())]);
        }

        if *mutable {
            let at = self.text(&span).find("mut ").map(|n| span.start + n);
            at.into_iter().for_each(|at| self.add("no `mut`", vec![(at..at + 4, String::new())]));
            return;
        }

        self.add("a `mut` more", vec![(pat.span.start..pat.span.start, "mut ".into())]);
        let text = self.text(&value.span).to_string();
        let end = self.source[span.end..].find('\n').map_or(self.source.len(), |n| span.end + n + 1);

        if text.contains('\n') || !self.source[span.end..end].trim().is_empty() {
            return;
        }

        let mut edits = vec![(line.start..end, String::new())];
        let mut see = |e: &Expr| {
            if matches!(&e.kind, ExprKind::Name(n) if n == name) {
                edits.push((e.span.clone(), format!("({text})")));
            }
        };
        rest.iter().for_each(|s| each_in(s, &mut see));

        if (2..=4).contains(&edits.len()) {
            self.add("a value in place of its name", edits);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { value, else_, .. } => {
                self.expr(value, Role::Value);
                else_.iter().for_each(|e| self.expr(e, Role::Value));
            }
            Stmt::Fns { fns, .. } => fns.iter().for_each(|f| self.function(f, true)),
            Stmt::Const { value, .. } => self.expr(value, Role::Value),
            Stmt::Assign { target, value, .. } => {
                self.expr(target, Role::Place);
                self.expr(value, Role::Value);
            }
            Stmt::For { iter, body, mutable, .. } => {
                if !mutable {
                    self.items_of_loop(iter);
                }

                self.expr(iter, if *mutable { Role::Place } else { Role::Value });
                self.expr(body, Role::Value);
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond, Role::Value);
                self.expr(body, Role::Value);
            }
            Stmt::Return { value, guard, .. } => {
                value.iter().chain(guard).for_each(|e| self.expr(e, Role::Value));
            }
            Stmt::Fail { value, guard, .. } => {
                self.expr(value, Role::Value);
                guard.iter().for_each(|e| self.expr(e, Role::Value));
            }
            Stmt::Break { guard, .. } | Stmt::Continue { guard, .. } => {
                guard.iter().for_each(|e| self.expr(e, Role::Value));
            }
            Stmt::Expr(e) => self.expr(e, Role::Value),
            _ => {}
        }
    }

    fn items_of_loop(&mut self, iter: &Expr) {
        let text = self.text(&iter.span).to_string();

        if !text.contains('\n') {
            let mut put = |kind, new: String| self.add(kind, vec![(iter.span.clone(), new)]);
            put("a loop over a chain", format!("({text}).map fun it -> it"));
            put("a loop over a lazy chain", format!("({text}).lazy"));
            put("a loop over a list", format!("({text}).collect"));
            put("a loop over a `filter`", format!("({text}).filter fun _ -> true"));
            put("a loop with `move`", format!("move ({text})"));
        }
    }

    fn expr(&mut self, e: &Expr, role: Role) {
        if let ExprKind::Block(stmts) = &e.kind {
            return self.stmts(stmts);
        }

        let text = self.text(&e.span).to_string();
        let is_fun = text.starts_with("fun");
        // `.name` and `_ + 1` are written in another way than the tree says.
        let is_short = matches!(e.kind, ExprKind::Closure { .. }) && !is_fun;

        if !text.is_empty() && !text.contains('\n') && role == Role::Value && e.kind_is_a_value() {
            self.value(e, &text);
        }

        self.through_a_trait(e);

        match &e.kind {
            ExprKind::Closure { .. } if is_fun => match self.source[..e.span.start].ends_with("move ") {
                true => self.add("no `move` of a `fun`", vec![(e.span.start - 5..e.span.start, String::new())]),
                false => self.add("a `move fun`", vec![(e.span.start..e.span.start, "move ".into())]),
            },
            ExprKind::Closure { .. } if text.starts_with('.') && !text.contains(' ') => {
                self.add("a `fun` for `.name`", vec![(e.span.clone(), format!("(fun it -> it{text})"))]);
            }
            ExprKind::Ref { mutable: false, .. } if text.starts_with('&') => {
                self.add("no `&`", vec![(e.span.start..e.span.start + 1, String::new())]);
            }
            ExprKind::Move(_) if text.starts_with("move ") => {
                self.add("no `move`", vec![(e.span.start..e.span.start + 5, String::new())]);
            }
            ExprKind::Field(of, name) if name == "clone" => {
                let end = &self.source[of.span.end..e.span.end];

                if end == ".clone" {
                    self.add("no `.clone`", vec![(of.span.end..e.span.end, String::new())]);
                }
            }
            _ => {}
        }

        if !is_short {
            parts(e, &mut |x, role| self.expr(x, role), &mut |_| {}, &mut |_| {});
        }
    }

    fn value(&mut self, e: &Expr, text: &str) {
        let at = e.span.clone();
        let is_name = matches!(e.kind, ExprKind::Name(_) | ExprKind::Field(..) | ExprKind::Index(..));
        let mut put = |kind, new: String| self.add(kind, vec![(at.clone(), new)]);
        put("a `.clone` more", format!("({text}).clone"));
        put("a `&` more", format!("(&{})", if is_name { text.to_string() } else { format!("({text})") }));
        put("a value from an Option", format!("(Some ({text})).unwrap"));
        put("a value from an Option with a pattern", format!("(if let Some it = Some ({text}) then it else ({text}))"));
        put("a value from an `if`", format!("(if true then {text} else {text})"));
        put("a value from a `fun`", format!("((fun () -> {text}) ())"));
        put("a value from a `move fun`", format!("((move fun () -> {text}) ())"));
        put("a value from a list", format!("[{text}].pop.unwrap"));

        if matches!(e.kind, ExprKind::Name(_)) {
            put("a `move` more", format!("(move {text})"));
            put("a `fun` for a function", format!("(fun it -> {text} it)"));
        } else {
            put("a list from a chain", format!("({text}).collect"));
            put("a lazy chain", format!("({text}).lazy"));
        }

        if matches!(e.kind, ExprKind::Name(_) | ExprKind::Field(..)) {
            self.shown(text);
        }

        let struct_ = "struct Kept<T>\n  it: T\n";
        self.add_with(
            "a value from a field",
            vec![(at.clone(), format!("(Kept {{ it: {text} }}).it"))],
            struct_.into(),
        );
        let same = "let same_as x = x\n";
        self.add_with("a value from a function", vec![(at.clone(), format!("(same_as ({text}))"))], same.into());

        self.add_with(
            "a value through a `try`",
            vec![(at.clone(), format!("(tried_as ({text})).unwrap"))],
            TRIED.into(),
        );

        if self.is_async {
            let mut put = |kind, new: String| self.add_with(kind, vec![(at.clone(), new)], LATER.into());
            put("a value from an `async` function", format!("(await (later_same ({text})))"));
            put("a value from the scope of tasks", format!("(await (in_task ({text})))"));
            put("a value from an `async` fun", format!("(await ((fun () -> later_same ({text})) ()))"));
            put("a value from a kept future", format!("(await [later_same ({text})].pop.unwrap)"));

            if let Some(Line { start, indent }) = self.line.clone() {
                let (n, pad) = (self.number(), " ".repeat(indent));
                let named = format!("{pad}let kept_{n} = later_same ({text})\n");
                let edits = vec![(start..start, named), (at.clone(), format!("(await kept_{n})"))];
                self.add_with("a future with a name", edits, LATER.into());
            }
        }

        if let Some(((head, call), body)) = self.part(&[e], &[]) {
            let tail = format!("let {head} = {body}\n");
            self.add_with("a value in a function", vec![(at.clone(), format!("({call})"))], tail);
        }

        if let Some(Line { start, indent }) = self.line.clone() {
            let (n, pad) = (self.number(), " ".repeat(indent));
            let mut named = |kind, before: String, new: String| {
                self.add(kind, vec![(start..start, format!("{pad}{before}\n")), (at.clone(), new)]);
            };
            named("a name for a value", format!("let kept_{n} = {text}"), format!("kept_{n}"));
            named("a `mut` name for a value", format!("let mut kept_{n} = {text}"), format!("kept_{n}"));
            named("a name for a borrow", format!("let kept_{n} = &({text})"), format!("kept_{n}"));
            named("a value in a tuple", format!("let kept_{n} = ({text}, 1u8)"), format!("kept_{n}.0"));
            named("a value from a tuple", format!("let (kept_{n}, _) = ({text}, 1u8)"), format!("kept_{n}"));
            named("a `fun` with a name", format!("let kept_{n} = fun () -> {text}"), format!("(kept_{n} ())"));
        }
    }
}

impl Walk<'_> {
    /// One more statement, which prints, copies or compares a value in one of the many ways.
    fn shown(&mut self, x: &str) {
        let Some(Line { start, indent }) = self.line.clone() else { return };
        let pad = " ".repeat(indent);
        let mut say = |kind, said: &str, tail: &str| {
            let said = said.replace('$', x);
            self.add_with(kind, vec![(start..start, format!("{pad}{said}\n"))], tail.into());
        };
        say("a value shown in a list", "print \"#{[&$]:?}\"", "");
        say("a value shown in a tuple", "print \"#{(1u8, &$):?}\"", "");
        say("a value shown in an Option", "print \"#{Some &$:?}\"", "");
        say("a value shown in a Map", "print \"#{map_of $.clone:?}\"", MAP_OF);
        say("a value shown in a `fun`", "(fun () -> print \"#{$:?}\") ()", "");
        say("a value shown by a function", "print (shown_as &$)", "let shown_as x = \"#{x:?}\"\n");
        say("a value shown as text by a function", "print (text_as &$)", "let text_as x = \"#{x}\"\n");
        say("a value shown by `print`", "print $", "");
        say("a value shown as an error", "print (good_or $.clone).unwrap", GOOD_OR);
        say("a value shown as an expected error", "print ((good_or $.clone).expect \"good\")", GOOD_OR);
        say("a value shown in a Result", "print \"#{good_or $.clone:?}\"", GOOD_OR);
        say("a value copied in a list", "_ = [$].clone", "");
        say("a value copied in a tuple", "_ = ($.clone, 1u8).clone", "");
        say("a value copied by a function", "_ = copy_of &$", "let copy_of<T> (x: &T) : T = x.clone\n");
        say("a value copied in a `fun`", "_ = (fun () -> $.clone) ()", "");
        say("a value copied by a step", "_ = [&$].map .clone |> .collect", "");
        say("a value compared by `assert`", "assert ($.clone == $)", "");
        say("a value compared in a list", "assert ([$.clone] == [$.clone])", "");
        say("a value compared by a function", "assert (is_same &$ &$)", "let is_same x y = x == y\n");
    }
}

const MAP_OF: &str = "\
let map_of x =
  let mut all = Map.new
  _ = all.insert 1u8 x
  all
";
/// An error that becomes another one.
const TRIED: &str = "\
struct Not_good
  why: String

enum Too_bad
  | Bad Not_good from
  | Other

let good_as<T> (x: T) : Result<T, Not_good> = Ok x

let tried_as<T> (x: T) : Result<T, Too_bad> =
  let y = try good_as x
  Ok y
";
const LATER: &str = "\
let async later_same<T> (x: T) : T = x

let async in_task<T> (x: T) : T =
  await Task.scope fun _ -> x
";
const GOOD_OR: &str = "let good_or<E> (_: E) : Result<u8, E> = Ok 1u8\n";

/// A type as one parameter of a longer type.
fn inside(t: &str) -> String {
    if t.contains("->") {
        format!("({t})")
    } else {
        t.into()
    }
}

trait IsValue {
    fn kind_is_a_value(&self) -> bool;
}

impl IsValue for Expr {
    fn kind_is_a_value(&self) -> bool {
        !matches!(self.kind, ExprKind::Unit | ExprKind::Variant(_) | ExprKind::End | ExprKind::Todo | ExprKind::Exit(_))
    }
}

/// The variable that a place is in.
fn root(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(name) => Some(name.clone()),
        ExprKind::Field(of, _) | ExprKind::Index(of, _) => root(of),
        _ => None,
    }
}

/// From its first word to the end of its body.
fn span_of(s: &Stmt) -> Span {
    match s {
        Stmt::Let { value, else_, span, .. } => {
            span.start..else_.as_ref().map_or(value.span.end, |e| e.span.end).max(span.end)
        }
        Stmt::Fns { fns, .. } => fns[0].span.start..fns.iter().map(|f| f.body.span.end.max(f.span.end)).max().unwrap(),
        Stmt::Const { span, .. }
        | Stmt::Assign { span, .. }
        | Stmt::For { span, .. }
        | Stmt::While { span, .. }
        | Stmt::Return { span, .. }
        | Stmt::Continue { span, .. }
        | Stmt::Break { span, .. }
        | Stmt::Fail { span, .. }
        | Stmt::Mod { span, .. }
        | Stmt::Use { span, .. }
        | Stmt::Decl { span, .. } => span.clone(),
        Stmt::Expr(e) => e.span.clone(),
        Stmt::Struct(d) => d.span.clone(),
        Stmt::Enum(d) => d.span.clone(),
        Stmt::Impl(d) => d.span.clone(),
        Stmt::Trait(d) => d.span.clone(),
        Stmt::Type(d) => d.span.clone(),
        Stmt::Val(d) => d.span.clone(),
        Stmt::Extern(d) => d.span.clone(),
    }
}

fn names_in(pat: &Pat) -> Vec<String> {
    let mut names = Vec::new();
    in_pattern(pat, &mut names);
    names
}

fn in_pattern(pat: &Pat, names: &mut Vec<String>) {
    match &pat.kind {
        PatKind::Bind { name, .. } => names.push(name.clone()),
        PatKind::Tuple(all) | PatKind::Or(all) => all.iter().for_each(|p| in_pattern(p, names)),
        PatKind::Variant { args, record, .. } => {
            args.iter().for_each(|p| in_pattern(p, names));
            record.iter().flat_map(|r| &r.0).for_each(|(_, p)| in_pattern(p, names));
        }
        PatKind::Struct { fields, .. } => fields.iter().for_each(|(_, p)| in_pattern(p, names)),
        PatKind::Slice { before, rest, after } => {
            before.iter().chain(after).for_each(|p| in_pattern(p, names));
            names.extend(rest.iter().filter_map(|r| r.name.clone()));
        }
        PatKind::As(p, name) => {
            in_pattern(p, names);
            names.push(name.clone());
        }
        _ => {}
    }
}

/// Goes through what is right inside an expression: other expressions, patterns and statements.
fn parts(e: &Expr, f: &mut dyn FnMut(&Expr, Role), pattern: &mut dyn FnMut(&Pat), block: &mut dyn FnMut(&[Stmt])) {
    use Role::*;

    match &e.kind {
        ExprKind::Str(parts) | ExprKind::Tagged { parts, .. } => {
            for part in parts {
                if let StrPart::Hole { expr, .. } = part {
                    f(expr, Value);
                }
            }
        }
        ExprKind::Field(of, _) => f(of, Value),
        ExprKind::Call(of, args) => {
            f(of, Called);
            args.iter().for_each(|a| f(&a.value, Value));
        }
        ExprKind::Binary(_, a, b) => {
            f(a, Value);
            f(b, Value);
        }
        ExprKind::Range { start, end, .. } => {
            f(start, Value);
            f(end, Value);
        }
        ExprKind::Index(of, i) => {
            f(of, Place);
            f(i, Value);
        }
        ExprKind::Unary(_, x) | ExprKind::Unsafe(x) | ExprKind::Await(x) | ExprKind::Exit(x) => f(x, Value),
        ExprKind::Ref { expr, .. } => f(expr, Place),
        ExprKind::Dyn(x) | ExprKind::Move(x) => f(x, Place),
        ExprKind::Tuple(xs) | ExprKind::Array(xs) => xs.iter().for_each(|x| f(x, Value)),
        ExprKind::Struct { fields, .. } => fields.iter().for_each(|(_, x)| f(x, Value)),
        ExprKind::RecordUpdate { base, fields } => {
            f(base, Value);
            fields.iter().for_each(|(_, x)| f(x, Value));
        }
        ExprKind::Closure { params, body, .. } => {
            params.iter().for_each(&mut *pattern);
            f(body, Value);
        }
        ExprKind::Function(arms) => in_arms(arms, f, pattern),
        ExprKind::Match { scrutinee, arms } => {
            f(scrutinee, Value);
            in_arms(arms, f, pattern);
        }
        ExprKind::If { cond, then, else_ } => {
            f(cond, Value);
            f(then, Value);
            else_.iter().for_each(|e| f(e, Value));
        }
        ExprKind::IfLet { pat, value, then, else_ } => {
            pattern(pat);
            f(value, Value);
            f(then, Value);
            else_.iter().for_each(|e| f(e, Value));
        }
        ExprKind::Block(stmts) => block(stmts),
        ExprKind::Try { expr, label } => {
            f(expr, Value);

            match label {
                Some(TryLabel::Context(x) | TryLabel::Error(x)) => f(x, Value),
                Some(TryLabel::Variant { payload: Some(x), .. }) => f(x, Value),
                _ => {}
            }
        }
        _ => {}
    }
}

fn in_arms(arms: &[Arm], f: &mut dyn FnMut(&Expr, Role), pattern: &mut dyn FnMut(&Pat)) {
    for arm in arms {
        pattern(&arm.pat);
        arm.guard.iter().for_each(|g| f(g, Role::Value));
        f(&arm.body, Role::Value);
    }
}

/// The same for a statement.
fn parts_of(s: &Stmt, f: &mut dyn FnMut(&Expr), pattern: &mut dyn FnMut(&Pat)) {
    match s {
        Stmt::Let { pat, value, else_, .. } => {
            pattern(pat);
            f(value);
            else_.iter().for_each(f);
        }
        Stmt::Fns { fns, .. } => {
            for def in fns {
                def.params.iter().for_each(|p| pattern(&p.pat));
                f(&def.body);
            }
        }
        Stmt::Const { value, .. } => f(value),
        Stmt::Assign { target, value, .. } => {
            f(target);
            f(value);
        }
        Stmt::For { pat, iter, body, .. } => {
            pattern(pat);
            f(iter);
            f(body);
        }
        Stmt::While { cond, body, .. } => {
            f(cond);
            f(body);
        }
        Stmt::Return { value, guard, .. } => value.iter().chain(guard).for_each(f),
        Stmt::Fail { value, guard, .. } => [value].into_iter().chain(guard).for_each(f),
        Stmt::Break { guard, .. } | Stmt::Continue { guard, .. } => guard.iter().for_each(f),
        Stmt::Expr(e) => f(e),
        _ => {}
    }
}

fn each(e: &Expr, see: &mut dyn FnMut(&Expr)) {
    see(e);
    let mut blocks = Vec::new();
    parts(e, &mut |x, _| each(x, see), &mut |_| {}, &mut |stmts| blocks.extend(stmts.iter().cloned()));
    blocks.iter().for_each(|s| each_in(s, see));
}
pub fn each_in(s: &Stmt, see: &mut dyn FnMut(&Expr)) {
    parts_of(s, &mut |e| each(e, see), &mut |_| {});
}

/// The names that something inside gives to values.
fn bound_in(e: &Expr) -> Vec<String> {
    let (mut names, mut inner) = (Vec::new(), Vec::new());
    parts(e, &mut |x, _| inner.extend(bound_in(x)), &mut |p| in_pattern(p, &mut names), &mut |_| {});

    if let ExprKind::Block(stmts) = &e.kind {
        stmts.iter().for_each(|s| names.extend(bound_by(s)));
    }

    names.extend(inner);
    names
}

fn bound_by(s: &Stmt) -> Vec<String> {
    let (mut names, mut inner) = (Vec::new(), Vec::new());
    parts_of(s, &mut |e| inner.extend(bound_in(e)), &mut |p| in_pattern(p, &mut names));

    if let Stmt::Fns { fns, .. } = s {
        names.extend(fns.iter().map(|f| f.name.clone()));
    }

    names.extend(inner);
    names
}

/// The variables that a statement assigns to.
fn assigned(s: &Stmt, found: &mut Vec<String>) {
    if let Stmt::Assign { target, .. } = s {
        found.extend(root(target));
    }

    if let Stmt::For { mutable: true, iter, .. } = s {
        found.extend(root(iter));
    }

    let mut inner = Vec::new();
    each_in(s, &mut |e| {
        if let ExprKind::Block(stmts) = &e.kind {
            stmts.iter().for_each(|s| shallow(s, &mut inner));
        }
    });
    found.extend(inner);
}
fn shallow(s: &Stmt, found: &mut Vec<String>) {
    match s {
        Stmt::Assign { target, .. } => found.extend(root(target)),
        Stmt::For { mutable: true, iter, .. } => found.extend(root(iter)),
        _ => {}
    }
}
