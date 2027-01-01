//! `x.m(a, b)` is `x.m a b`, and `x.len()` is `x.len`. An empty `()` goes only where it is known that
//! the name takes no argument. Else the program could mean something else without it: `text.split()`
//! is an error, and `text.split` is a function that waits for its argument. What is an extra `()`
//! elsewhere is said by `nozomi check`, which knows the types, and `nozomi fix` takes it away.

use super::view::View;
use super::*;

/// What the library has with an argument, at least for some types.
pub const WITH_ARGUMENT: &str =
    "add after all and_then any append atan2 before below between binary_search chain checked_add \
    checked_mul checked_sub choose chunk_by chunks clamp cmp connect contains contains_key copy_from \
    difference div_ceil ends_with eq eq_ignore_case equal expect extend fetch_add fetch_sub fill \
    filter filter_map find find_from flat_map fold get get_mut greater group_by ieee_eq insert \
    inserted inspect intersection is_subset join less load map map_err max max_by max_with min min_by \
    min_with mul_add ok_or or par_sort_by par_sort_with parse_base partition pick position pow push \
    push_back push_front push_str pushed read read_byte_lines read_bytes recv recv_from reduce remove \
    removed repeat replace replaced resize retain rfind rotate_left rotate_right rsplit_once \
    saturating_add saturating_mul saturating_sub scan send send_to shuffle skip skip_while sort_by \
    sort_with spawn spawn_isolated split split_off split_once split_where starting starts_with step_by \
    store strip_prefix strip_suffix swap swap_remove take take_while top top_by total_cmp trim_where \
    truncate try_send union unwrap_or unwrap_or_else updated vector windows write write_bytes \
    write_text zip";

/// What the library has without an argument, for each type that has it. `sort` isn't here: it
/// is also a function that takes its Vector, as `Vector.sort`.
pub const WITHOUT_ARGUMENT: &str =
    "Default.default Deque.new Env.args Env.current_dir Env.vars Float.default Heap.new Integer.default \
    Io.read_all Io.read_line List.new Map.default Map.new Option.default Pool.new \
    Process.asked_to_stop Ptr.null Ptr.null_mut Random.float Random.rng Set.new SortedMap.new \
    String.default String.new Task.cores Texts.new Time.now Time.unix_millis Time.unix_secs \
    Vector.default Vector.new abs accept acos address advance all_ok all_some as_const as_micros \
    as_millis as_nanos as_secs asin atan bool bytes ceil char chars clear clone close collect cos \
    count count_ones cursor dedup drop drop_in_place elapsed enumerate exp f64 finish first flatten \
    float floor flush fmt fract i32 i64 ids into is_alphabetic is_alphanumeric is_closed is_digit \
    is_empty is_err is_finite is_infinite is_lowercase is_nan is_none is_null is_ok is_power_of_two \
    is_punctuation is_some is_sorted is_uppercase is_whitespace isqrt iter keys kill largest last \
    last_mut lazy leading_zeros len lines ln lock log10 log2 lower next next_power_of_two ok par_sort \
    parse peer places pop pop_back pop_first pop_front pop_last product read_all read_line reverse \
    reversed round share sin smallest sorted sqrt start string sum tan to_be_bytes to_digit \
    to_le_bytes to_set to_text to_vector trailing_zeros transpose trim trim_end trim_start trunc \
    try_recv u32 u64 unwrap unzip upper value values wait words";

/// The ones of them whose result can be a function, which takes the `()`.
pub const GIVES_ANY: &str = "clone into largest share smallest unwrap value";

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
    declared: Vec<Own>,
    nullary: Vec<String>,
    types: Vec<String>,
    /// Is a function a value somewhere?
    has_functions: bool,
}

impl Known {
    pub(super) fn of(source: &str) -> Known {
        let view = View::new(source);
        let values = named(&view, &[NodeKind::StructItem, NodeKind::EnumItem]);
        let has_functions = has_functions(source, &view);
        let declared = declared(&view, &values, has_functions);
        let mut nullary = nullary(&view);
        nullary.retain(|name| declared.iter().any(|own| own.name == *name && !own.can_take));
        let types = [values, named(&view, &[NodeKind::TypeAlias])].concat();

        Known { with_one: with_one_parameter(source, &view), declared, nullary, types, has_functions }
    }

    /// Is it sure that this takes no argument, and that its result doesn't either? `of` is what
    /// stands before the dot.
    fn takes_nothing(&self, of: Option<&str>, name: &str) -> bool {
        let own = self.declared.iter().find(|own| own.name == name);
        let has = |all: &str, name: &str| all.split_whitespace().any(|known| known == name);

        match of {
            None => self.nullary.iter().any(|known| known == name),
            // `Shape.width` is a function that waits for its Shape.
            Some(of) if of == "Self" || self.types.iter().any(|known| known == of) => {
                own.is_some_and(|own| !own.can_take && !own.has_self)
            }
            // `u32.isqrt` too.
            Some(of) if of.starts_with(char::is_uppercase) || has(PLAIN, of) => {
                has(WITHOUT_ARGUMENT, &format!("{of}.{name}"))
            }
            Some(_) => match own {
                Some(own) => !own.can_take && !has(WITH_ARGUMENT, name),
                None => has(WITHOUT_ARGUMENT, name) && !(self.has_functions && has(GIVES_ANY, name)),
            },
        }
    }
}

/// A field or a function of this file, or all of this name.
struct Own {
    name: String,
    /// Can a `()` after it have a meaning?
    can_take: bool,
    has_self: bool,
}

/// Has it a `fun`, a type of functions or `f >> g`?
fn has_functions(source: &str, view: &View) -> bool {
    let kinds = [NodeKind::Field, NodeKind::TypeAnnot, NodeKind::Params, NodeKind::TypeAlias];
    let is_type = |id: u32| kinds.contains(&view.node(id).kind) && view.text(id).contains("->");
    let lexed = lex(source);
    let mut texts = lexed.tokens.iter().map(|t| t.text(source));
    texts.any(|text| text == "fun") || source.contains(">>") || kinds.iter().any(|&k| view.all(k).any(is_type))
}

/// The names of the items of these kinds.
fn named(view: &View, kinds: &[NodeKind]) -> Vec<String> {
    let items = kinds.iter().flat_map(|&kind| view.all(kind));
    items.filter_map(|item| view.tokens(&view.kids(item)).get(1).map(|name| name.to_string())).collect()
}

/// `b` and `f` of `a.b.f<u32>`, and only `f` of `f`.
fn callee(text: &str) -> (Option<&str>, &str) {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let text = without_generics(text).trim_end_matches("::");
    let before = text.trim_end_matches(is_part);
    let name = &text[before.len()..];
    let before = before.trim_end();
    let of = before.strip_suffix('.').or_else(|| before.strip_suffix("::"));
    (of.map(|of| without_generics(of.trim_end())).map(|of| &of[of.trim_end_matches(is_part).len()..]), name)
}

fn without_generics(text: &str) -> &str {
    let mut depth = 0;

    for (at, c) in text.char_indices().rev() {
        depth += (c == '>') as i32 - (c == '<') as i32;

        if depth == 0 {
            return if c == '<' { &text[..at] } else { text };
        }
    }

    text
}

struct Calls<'a> {
    source: &'a str,
    view: View,
    known: &'a Known,
}

fn declared(view: &View, values: &[String], has_functions: bool) -> Vec<Own> {
    let mut all: Vec<Own> = Vec::new();
    // Is a value of this type surely no function?
    let is_plain = |ty: &str| {
        let is_known = |word: &str| values.iter().any(|own| own == word) || PLAIN.split(' ').any(|plain| plain == word);
        !ty.contains("->") && words(ty).filter(|word| !word.is_empty()).all(is_known)
    };
    let mut add = |name: Option<&str>, can_take: bool, has_self: bool| {
        let Some(name) = name else { return };

        match all.iter_mut().find(|own| own.name == name) {
            Some(own) => {
                own.can_take |= can_take;
                own.has_self |= has_self;
            }
            None => all.push(Own { name: name.into(), can_take, has_self }),
        }
    };

    // `look.now()` calls the function in the field `now: () -> u32`.
    // `Look { now: 1 }` has such nodes too.
    for field in view.all(NodeKind::Field).filter(|&f| !view.parent(f).is_some_and(|p| view.is(p, NodeKind::StructLit)))
    {
        let Some((before, ty)) = view.text(field).split_once(':') else { continue };
        add(words(before.trim_end()).last(), !is_plain(ty), true);
    }

    for def in view.all(NodeKind::DefName) {
        let after = view.after(def);
        let has_one = params(view, def).into_iter().any(|p| view.text(p) != "()");
        let has_self = after.iter().any(|&c| is_self(view, c));
        let result = after.iter().find(|&&c| view.is(c, NodeKind::TypeAnnot));
        let can_give_function = has_functions && !result.is_some_and(|&ty| is_plain(view.text(ty)));
        add(words(view.text(def)).next(), has_one || can_give_function, has_self);
    }

    all
}

const PARAMS: [NodeKind; 4] = [NodeKind::Params, NodeKind::Param, NodeKind::LabeledParam, NodeKind::Receiver];

fn is_self(view: &View, id: u32) -> bool {
    PARAMS.contains(&view.node(id).kind) && words(view.text(id)).last() == Some("self")
}

/// The parameters of a function, without its `self`.
fn params(view: &View, name: u32) -> Vec<u32> {
    let is_param = |&c: &u32| PARAMS.contains(&view.node(c).kind) && !is_self(view, c);
    view.after(name).into_iter().filter(is_param).collect()
}

const PLAIN: &str = "u8 u16 u32 u64 usize i8 i16 i32 i64 isize f32 f64 bool char String Vector Map Set";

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
        if matches!(params(view, name)[..], [p] if view.text(p) != "()") {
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
        // `x.len ()` stays, for `nozomi check` to tell.
        let has_dot = self.view.kids(callee).iter().any(|&c| self.view.is(c, NodeKind::Member));

        if !has_dot && self.takes_nothing(gap) && self.is_blank(gap, start) {
            edits.push((gap, end, String::new()));
        }
    }

    /// Is a `()` after the name that ends here surely too much?
    fn takes_nothing(&self, end: usize) -> bool {
        let (of, name) = callee(&self.source[..end]);
        self.known.takes_nothing(of, name)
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
        if items.len() != 1 && self.takes_one(start) || self.is_empty(args) && !self.takes_nothing(start) {
            self.wrap_call(chain, chain_start, end, next, edits);
            edits.push((start, start, " ".into()));
            return;
        }

        if self.is_empty(args) {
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
            // `f(x) y` calls what `f x` gives.
            let is_called = self.view.after(chain).first().is_some_and(|&c| self.view.is(c, NodeKind::Arg));

            if is_called || self.is_argument(chain) {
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
            !self.is_empty(args) || self.view.span(args).is_some_and(|(start, _)| !self.takes_nothing(start))
        };
        self.view.is(last, NodeKind::Member)
            && self.view.kids(last).iter().any(|&c| self.view.is(c, NodeKind::Arg) && keeps(c))
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
}
