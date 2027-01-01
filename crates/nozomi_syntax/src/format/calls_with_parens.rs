//! `x.m(a, b)` is `x.m a b`, and `x.m()` is `x.m`. But `text.split()` is `text.split ()`, which is an
//! error: `text.split` is a function that waits for its argument, so the program could be right.

use super::view::View;
use super::*;

/// What the library has with an argument, at least for some types. Not `max` and `min`, which a
/// Vector has without one.
pub const WITH_ARGUMENT: &str =
    "add after all and_then any append append_bytes atan2 Atomic.new before below between binary_search bind \
    Block.new canonicalize chain check checked_add checked_mul checked_sub choose chunk_by chunks clamp \
    components connect contains contains_key copy create difference div_ceil ends_with eq_ignore_case equal \
    exists exit expect extend extension fetch_add fetch_sub file_name fill filled filter filter_map find \
    find_from flat_map fold from from_be_bytes from_le_bytes from_mut from_ref from_utf8 gcd get get_mut \
    greater group_by ieee_eq insert inserted inspect intersection is_absolute is_dir is_file is_subset join \
    Json.parse lcm lerp less listen load map map_err max_by max_with metadata micros millis min_by min_with \
    mkdir_all mul_add Mutex.new nanos ok_or open open_range or par_sort_by par_sort_with parent parse_base \
    partition pick pointer pointer_to position pow push push_back push_front push_str pushed read \
    read_byte_lines read_bytes read_dir record recv_from reduce remove remove_all removed rename repeat \
    replace replaced resize retain rfind rotate_left rotate_right rsplit_once run run_bytes saturating_add \
    saturating_mul saturating_sub scan scope secs seeded send send_to set_current_dir shuffle skip \
    skip_while sleep sort_by sort_with spawn spawn_isolated split split_off split_once split_where \
    start_mut starting starts_with stem step_by store strip_prefix strip_suffix swap swap_remove take \
    take_while top top_by total_cmp trim_where truncate truncate_from try_from try_send union unwrap_or \
    unwrap_or_else updated vector windows with_capacity write write_bytes write_text zip";

type Edits = Vec<(usize, usize, String)>;

pub(super) fn call_parens(source: &str) -> String {
    call_parens_with(source, &Known::of(source))
}

/// The same for a part of a file, with what is known from all of it.
pub(super) fn call_parens_with(source: &str, known: &Known) -> String {
    let calls = Calls { source, view: View::new(source), known };
    let mut edits = Edits::new();

    for args in calls.view.all(NodeKind::Arg) {
        if calls.is_touching(args) {
            calls.rewrite(args, &mut edits);
        } else {
            calls.remove_unit(args, &mut edits);
        }
    }

    apply_edits(source, edits)
}

/// What a file says about its names.
pub(super) struct Known {
    with_one: Vec<String>,
    /// What it declares, and whether it is called with something somewhere.
    declared: Vec<(String, bool)>,
    nullary: Vec<String>,
}

impl Known {
    pub(super) fn of(source: &str) -> Known {
        let view = View::new(source);
        Known { with_one: with_one_parameter(source, &view), declared: declared(&view), nullary: nullary(&view) }
    }
}

struct Calls<'a> {
    source: &'a str,
    view: View,
    known: &'a Known,
}

fn declared(view: &View) -> Vec<(String, bool)> {
    let mut all: Vec<(String, bool)> = Vec::new();

    // `look.now()` calls the function in the field `now: () -> u32`.
    for field in view.all(NodeKind::Field).map(|f| view.text(f)).filter(|text| text.contains("->")) {
        let name = field.split(':').next().and_then(|before| words(before.trim_end()).last());
        all.extend(name.map(|name| (name.into(), true)));
    }

    for def in view.all(NodeKind::DefName) {
        let Some(name) = words(view.text(def)).next() else { continue };
        let after = view.after(def);
        let mut params = after.iter().filter(|&&c| view.is(c, NodeKind::Params) || view.is(c, NodeKind::Param));
        let has_one = params.any(|&p| view.tokens(&view.kids(p)) != ["(", ")"]);

        match all.iter_mut().find(|known| known.0 == name) {
            Some(known) => known.1 |= has_one,
            None => all.push((name.into(), has_one)),
        }
    }

    all
}

/// What surely takes one value, which can be a tuple or a `()`: `Some`, `push`, `from`, and what this file
/// declares with one parameter. `insert` belongs to a `Set` too.
fn with_one_parameter(source: &str, view: &View) -> Vec<String> {
    const ONE: [&str; 12] = [
        "Some",
        "Ok",
        "Err",
        "push",
        "push_back",
        "push_front",
        "insert",
        "contains",
        "send",
        "cmp",
        "from",
        "try_from",
    ];

    let mut names = ONE.map(String::from).to_vec();

    for name in view.all(NodeKind::DefName) {
        let after = view.after(name);
        let mut params = after.iter().filter(|&&c| view.is(c, NodeKind::Params) || view.is(c, NodeKind::Param));

        if params.next().is_some_and(|&p| view.tokens(&view.kids(p)) != ["(", ")"]) && params.next().is_none() {
            names.extend(words(view.text(name)).next().map(String::from));
        }
    }

    let lexed = lex(source);
    let texts: Vec<&str> = lexed.tokens.iter().map(|t| t.text(source)).collect();

    for (i, &text) in texts.iter().enumerate() {
        // `let f = fun (a, b) -> a`, `f: (u32, u32) -> u32`, and the variant `| Pair (u32, u32)`.
        let (name, from) = match text {
            "=" if texts.get(i + 1) == Some(&"fun") => (last_name(&texts[..i]), i + 2),
            ":" => (last_name(&texts[..i]), i + 1),
            "|" => (texts.get(i + 1).copied(), i + 2),
            _ => continue,
        };
        let mut depth = 0;
        let mut has_comma = false;
        let last = texts[from.min(texts.len())..].iter().position(|&t| {
            depth += (t == "(") as i32 - (t == ")") as i32;
            has_comma |= depth == 1 && t == ",";
            depth == 0
        });
        let Some(last) = last.filter(|_| has_comma || text == "=").map(|last| from + last) else { continue };
        let is_one = match text {
            "|" => lexed.tokens.get(last + 1).is_none_or(|next| next.line > lexed.tokens[last].line),
            _ => texts.get(last + 1) == Some(&"->"),
        };

        names.extend(name.filter(|_| is_one).map(String::from));
    }

    names
}

/// The `f` of `f`, `(f)` and `x.f`.
fn last_name<'a>(texts: &[&'a str]) -> Option<&'a str> {
    texts.iter().rev().find(|&&t| t != ")").copied()
}

/// Names with a `let name () = …` in this file: naming one calls it. Not
/// if the file has something else of that name, which could be a closure.
fn nullary(view: &View) -> Vec<String> {
    let mut names = Vec::new();

    for params in view.all(NodeKind::Params) {
        let kids = view.kids(params);
        let Some(parent) = view.parent(params) else { continue };
        let around = view.kids(parent);
        let at = around.iter().position(|&c| c == params).unwrap_or(0);
        let is_only = around.iter().filter(|&&c| view.is(c, NodeKind::Params)).count() == 1;

        if at > 0 && is_only && view.tokens(&kids) == ["(", ")"] && view.is(around[at - 1], NodeKind::DefName) {
            names.push(view.text(around[at - 1]).to_string());
        }
    }

    names.retain(|name| !names_a_value(view, name));
    names
}

/// Is this a parameter, a variable or another function too?
fn names_a_value(view: &View, name: &str) -> bool {
    let count = |kind| view.all(kind).filter(|&c| words(view.text(c)).any(|n| n == name)).count();
    count(NodeKind::Params) + count(NodeKind::Param) + count(NodeKind::Pattern) > 0 || count(NodeKind::DefName) > 1
}

impl Calls<'_> {
    /// The `(a, b)` of `f(a, b)`.
    fn is_touching(&self, args: u32) -> bool {
        let first = self.view.kids(args).first().copied();
        first.is_some_and(|c| self.view.token(c) == "(")
            && self.view.node(first.unwrap()).range.start > 0
            && !self.source[..self.view.node(first.unwrap()).range.start].ends_with([' ', '\t', '\n'])
    }

    fn is_empty(&self, args: u32) -> bool {
        self.view.kids(args).len() == 2
    }

    /// `f ()` where naming `f` calls it already.
    fn remove_unit(&self, arg: u32, edits: &mut Edits) {
        let Some((start, end)) = self.view.span(arg) else { return };
        let Some(parent) = self.view.parent(arg) else { return };
        let around = self.view.kids(parent);
        let at = around.iter().position(|&c| c == arg).unwrap_or(0);
        let is_only = around.iter().filter(|&&c| self.view.is(c, NodeKind::Arg)).count() == 1;

        if at == 0 || !is_only || &self.source[start..end] != "()" || !self.view.is(around[at - 1], NodeKind::Path) {
            return;
        }

        let callee = around[at - 1];
        let gap = self.view.node(callee).range.end;

        if self.is_function(&self.view.kids(callee)) && self.is_blank(gap, start) {
            edits.push((gap, end, String::new()));
        }
    }

    /// Is this surely a function, and not a closure in a variable?
    fn is_function(&self, callee: &[u32]) -> bool {
        let tokens = self.view.tokens(callee);
        tokens.contains(&"::")
            || callee.iter().any(|&c| self.view.is(c, NodeKind::Generics))
            || (tokens.len() == 1 && self.known.nullary.iter().any(|name| name == tokens[0]))
    }

    /// Can what ends here need an argument? A variant can too.
    fn needs_argument(&self, end: usize) -> bool {
        let is_part = |c: char| c.is_alphanumeric() || c == '_';
        let before = self.source[..end].trim_end_matches(is_part);
        let name = &self.source[before.len()..end];
        let of = &before[before.trim_end_matches(|c| is_part(c) || c == '.').len()..];

        match self.known.declared.iter().find(|known| known.0 == name) {
            Some(known) => known.1,
            None if name.starts_with(char::is_uppercase) => true,
            None => WITH_ARGUMENT.split_whitespace().any(|known| match known.strip_suffix(name) {
                Some(rest) => rest.is_empty() || rest.ends_with('.') && of == rest,
                None => false,
            }),
        }
    }

    /// Does the name that ends here belong to something with one parameter?
    fn takes_one(&self, end: usize) -> bool {
        let line = self.source[..end].rfind('\n').map_or(0, |n| n + 1);
        let lexed = lex(&self.source[line..end]);
        let texts: Vec<&str> = lexed.tokens.iter().map(|t| t.text(&self.source[line..end])).collect();
        let holds_one = |of: &str| matches!(of, "Arc" | "Rc" | "Box" | "Mutex" | "RwLock" | "Cell" | "RefCell");

        match texts[..] {
            [.., of, ".", "new"] if holds_one(of) => true,
            _ => last_name(&texts).is_some_and(|name| self.known.with_one.iter().any(|with_one| with_one == name)),
        }
    }

    /// Is every line after the first one further to the right than the line that it starts in?
    fn is_indented(&self, start: usize, end: usize) -> bool {
        let width = |line: &str| line.len() - line.trim_start().len();
        let line = self.source[..start].rfind('\n').map_or(0, |n| n + 1);
        let indent = width(&self.source[line..end]);
        self.source[start..end].lines().skip(1).all(|l| l.trim().is_empty() || width(l) > indent)
    }

    fn is_blank(&self, start: usize, end: usize) -> bool {
        self.source[start..end].chars().all(|c| c == ' ' || c == '\t')
    }

    /// The whole chain a call is part of: the `Path` of `xs.map(f).sum()`.
    fn chain(&self, args: u32) -> Option<u32> {
        let parent = self.view.parent(args)?;

        if self.view.is(parent, NodeKind::Member) {
            self.view.parent(parent).filter(|&p| self.view.is(p, NodeKind::Path))
        } else {
            Some(parent).filter(|&p| self.view.is(p, NodeKind::Path))
        }
    }

    /// What follows the call in its chain.
    fn next_in_chain(&self, args: u32) -> Option<u32> {
        let parent = self.view.parent(args)?;
        let link = if self.view.is(parent, NodeKind::Member) { parent } else { args };
        self.view.after(link).first().copied()
    }

    fn rewrite(&self, args: u32, edits: &mut Edits) {
        let (Some(chain), Some((start, end))) = (self.chain(args), self.view.span(args)) else { return };
        let Some((chain_start, _)) = self.view.span(chain) else { return };
        let kids = self.view.kids(args);
        let Some(items) = self.items(args) else { return };

        if self.view.token(kids[kids.len() - 1]) != ")" {
            return;
        }

        let next = self.next_in_chain(args);

        // `pair(1, 2)` gives one tuple if `pair` has one parameter.
        if items.len() != 1 && self.takes_one(start) || self.is_empty(args) && self.needs_argument(start) {
            self.wrap_call(chain, chain_start, end, next, edits);
            edits.push((start, start, " ".into()));
            return;
        }

        let is_method = self.view.parent(args) != Some(chain);

        if self.is_empty(args) {
            let head: Vec<u32> = self.view.kids(chain).into_iter().take_while(|&c| c != args).collect();

            if !is_method && !self.is_function(&head) {
                self.wrap_call(chain, chain_start, end, next, edits);
                edits.push((start, start, " ".into()));
                return;
            }

            edits.push((start, end, String::new()));

            if next.is_some_and(|n| self.view.is(n, NodeKind::Arg)) {
                self.wrap(chain_start, end, edits);
            }

            return;
        }

        self.wrap_call(chain, chain_start, end, next, edits);
        let ends_line = self.source[end..].trim_start_matches([' ', '\t']).chars().next().is_none_or(|c| c == '\n');
        let can_stay_open = ends_line && next.is_none() && !self.is_before_block(args);
        let mut from = start;

        for &(item, item_start, item_end) in &items {
            edits.push((from, item_start, " ".into()));
            let is_last = item_end == items[items.len() - 1].2;
            let is_block = self.is_closure(item)
                && self.source[item_start..item_end].contains('\n')
                && self.is_indented(item_start, item_end);

            if !(self.is_atom(item) || (is_last && is_block && can_stay_open)) {
                self.wrap(self.value_start(item).unwrap_or(item_start), item_end, edits);
            }

            from = item_end;
        }

        edits.push((from, end, String::new()));
    }

    /// Is this the end of what a `for` or a `while` has before its block?
    fn is_before_block(&self, mut id: u32) -> bool {
        while self.view.after(id).is_empty() {
            let Some(parent) = self.view.parent(id) else { return false };
            id = parent;
        }

        self.view.is(self.view.after(id)[0], NodeKind::Block)
    }

    /// The arguments, each with where it starts and ends; nothing if there is
    /// a comment between two of them, which would have no place to go.
    fn items(&self, args: u32) -> Option<Vec<(u32, usize, usize)>> {
        let (mut from, end) = self.view.span(args)?;
        let mut items = Vec::new();

        for item in self.view.kids(args) {
            if self.view.is(item, NodeKind::Arg) {
                let (start, end) = self.view.span(item)?;
                items.push((item, start, end));
            }
        }

        for &(_, start, item_end) in &items {
            self.is_gap(from, start).then_some(())?;
            from = item_end;
        }

        self.is_gap(from, end).then_some(items)
    }

    fn is_gap(&self, start: usize, end: usize) -> bool {
        self.source[start..end].chars().all(|c| " \t\n(),".contains(c))
    }

    fn wrap(&self, start: usize, end: usize, edits: &mut Edits) {
        edits.push((start, start, "(".into()));
        edits.push((end, end, ")".into()));
    }

    /// A call that takes arguments needs its own brackets inside a chain or
    /// an argument. On its own line of a chain it doesn't.
    fn wrap_call(&self, chain: u32, chain_start: usize, end: usize, next: Option<u32>, edits: &mut Edits) {
        let Some(next) = next else {
            if self.is_argument(chain) {
                self.wrap(chain_start, end, edits);
            }

            return;
        };
        let next_start = self.view.span(next).map_or(end, |s| s.0);

        if self.source[end..next_start].contains('\n') {
            return;
        }

        match self.line_of_chain(chain, end) {
            Some(indent) if self.view.is(next, NodeKind::Member) => edits.push((end, end, format!("\n{indent}"))),
            _ => self.wrap(chain_start, end, edits),
        }
    }

    /// The indentation of the last `.method` before `end` that starts a line.
    fn line_of_chain(&self, chain: u32, end: usize) -> Option<&str> {
        let links = self.view.kids(chain);
        links.into_iter().filter(|&c| self.view.is(c, NodeKind::Member)).rev().find_map(|link| {
            let (start, _) = self.view.span(link)?;
            let line = self.source[..start].rfind('\n')? + 1;
            (start < end && self.is_blank(line, start)).then(|| &self.source[line..start])
        })
    }

    /// Is this chain an argument of a call without brackets, or borrowed?
    fn is_argument(&self, chain: u32) -> bool {
        let mut id = chain;

        while let Some(parent) = self.view.parent(id) {
            match self.view.node(parent).kind {
                NodeKind::Arg if self.view.is_asserted(parent) || self.is_next_link(parent) => return false,
                NodeKind::Arg => {
                    let around = self.view.parent(parent).map(|p| self.view.kids(p)).unwrap_or_default();
                    let before = around.into_iter().take_while(|&c| c != parent).last();
                    return before.is_none_or(|before| !matches!(self.view.token(before), "(" | ","));
                }
                NodeKind::Prefix if self.view.token(self.view.kids(parent)[0]) == "&" => return true,
                NodeKind::Prefix | NodeKind::Unsafe => id = parent,
                NodeKind::Path if self.view.kids(parent).len() == 1 => id = parent,
                _ => return false,
            }
        }

        false
    }

    /// After an argument, a `.style …` on the next line stands in the tree as one too.
    fn is_next_link(&self, arg: u32) -> bool {
        let Some((start, _)) = self.view.span(arg) else { return false };
        let line = self.source[..start].rfind('\n').map_or(0, |n| n + 1);
        self.source[start..].starts_with('.') && self.is_blank(line, start)
    }

    fn is_closure(&self, item: u32) -> bool {
        let value = self.view.kids(item);
        value
            .first()
            .and_then(|&c| self.view.kids(c).first().copied())
            .is_some_and(|c| self.view.is(c, NodeKind::Closure))
    }

    /// Where the value of `~name: value` starts.
    fn value_start(&self, item: u32) -> Option<usize> {
        let kids = self.view.kids(item);
        let value = kids.iter().position(|&c| self.view.token(c) == ":")? + 1;
        (self.view.token(kids[0]) == "~").then_some(())?;
        self.view.span(*kids.get(value)?).map(|s| s.0)
    }

    /// Can this stand after a space, without brackets?
    fn is_atom(&self, item: u32) -> bool {
        let mut kids = self.view.kids(item);

        if kids.first().is_some_and(|&c| self.view.token(c) == "~") {
            kids.drain(..kids.len().min(3));

            if kids.is_empty() {
                return true;
            }
        }

        let [value] = kids[..] else { return false };

        if self.view.is(value, NodeKind::Prefix) {
            return self.view.token(self.view.kids(value)[0]) == "&" && !self.view.text(value).contains('\n');
        }

        if !self.view.is(value, NodeKind::Path) || self.view.text(value).contains("\n") && !self.is_bracketed(value) {
            return false;
        }

        let links = self.view.kids(value);
        let Some(&head) = links.first() else { return false };

        // `(_.len)` is a closure, and `_.len` alone is not.
        if words(self.view.text(value)).any(|w| w == "_") {
            return false;
        }

        let is_simple = matches!(
            self.view.node(head).kind,
            NodeKind::Token
                | NodeKind::Parens
                | NodeKind::Tuple
                | NodeKind::Array
                | NodeKind::OperatorRef
                | NodeKind::Variant
        );
        is_simple && !self.ends_in_call(&links)
    }

    fn is_bracketed(&self, value: u32) -> bool {
        let links = self.view.kids(value);
        links.len() == 1
            && matches!(self.view.node(links[0]).kind, NodeKind::Parens | NodeKind::Tuple | NodeKind::Array)
            || links.last().is_some_and(|&c| self.view.is(c, NodeKind::StructLit))
    }

    fn ends_in_call(&self, links: &[u32]) -> bool {
        let last = links[links.len() - 1];

        if self.view.is(last, NodeKind::Arg) {
            return true;
        }

        let keeps = |args: u32| {
            !self.is_empty(args) || self.view.span(args).is_some_and(|(start, _)| self.needs_argument(start))
        };
        self.view.is(last, NodeKind::Member)
            && self.view.kids(last).iter().any(|&c| self.view.is(c, NodeKind::Arg) && keeps(c))
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
}
