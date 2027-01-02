//! What someone most likely meant by a method or function that isn't there.

use super::expressions::is_int;
use super::members::{builtin_key, builtin_members, builtin_method};
use super::module::few;
use super::{always_fits, con, unit, Checker, Kind, Ty, INTS, STD_TRAITS};
use crate::arguments::distance;
use crate::ast::{Arg, Expr, ExprKind, File, Span, Stmt, Type};
use crate::fix::{Applies, Fix, BEFORE_NAME};
use crate::link::{built_in_methods, is_method_of_numbers, STOPPED};

/// The line that `docs/rust-crates.md` shows.
const BOTH_RESULTS: &str =
    "one Result says whether there was an answer in time, and the one in it what came. Take both \
                            apart: `let answer = try try await within (secs 5) (client.get url).send`";

const AS_TEXT: &str = "write `\"#{x}\"`";

/// Names from other languages. Several can be right: the type decides.
fn known_as(name: &str) -> &'static [&'static str] {
    match name {
        "length" | "size" | "count" | "num_items" => &["len"],
        "empty" => &["is_empty"],
        "to_upper" | "to_uppercase" | "upcase" | "to_ascii_uppercase" | "uppercase" => &["upper"],
        "to_lower" | "to_lowercase" | "downcase" | "to_ascii_lowercase" | "lowercase" => &["lower"],
        "strip" | "trim_space" => &["trim"],
        "lstrip" => &["trim_start"],
        "rstrip" => &["trim_end"],
        "split_whitespace" | "fields" => &["words"],
        "splitlines" | "split_lines" => &["lines"],
        "has_prefix" => &["starts_with"],
        "has_suffix" => &["ends_with"],
        "removeprefix" | "trim_start_matches" => &["strip_prefix"],
        "to_upper_case" => &["upper"],
        "to_lower_case" => &["lower"],
        "is_alnum" | "isalnum" | "is_ascii_alphanumeric" => &["is_alphanumeric"],
        "append" | "add" | "push_back" => &["push", "push_str", "insert"],
        "concat" => &["push_str", "chain"],
        "has" | "has_key" | "include" | "includes" | "contains" | "mem" => &["contains", "contains_key"],
        "fold_left" | "foldl" | "inject" => &["fold"],
        "fold1" | "foldl1" => &["reduce"],
        "scan_left" | "scanl" | "accumulate" => &["scan"],
        "flat" => &["flatten"],
        "tap" => &["inspect"],
        "some" => &["any"],
        "every" => &["all"],
        "drop" => &["skip"],
        "head" => &["first"],
        "index" | "find_index" => &["position"],
        "key_set" => &["keys"],
        "put" | "set" => &["insert"],
        "select" => &["filter"],
        "index_of" => &["position", "find"],
        "is_numeric" | "is_ascii_digit" => &["is_digit"],
        "is_alpha" | "isalpha" | "is_letter" | "is_ascii_alphabetic" => &["is_alphabetic"],
        "is_space" | "isspace" | "is_ascii_whitespace" => &["is_whitespace"],
        "is_upper" | "is_upper_case" | "is_ascii_uppercase" => &["is_uppercase"],
        "is_lower" | "is_lower_case" | "is_ascii_lowercase" => &["is_lowercase"],
        "is_punct" | "ispunct" | "is_ascii_punctuation" => &["is_punctuation"],
        "is_nil" => &["is_none"],
        "is_present" => &["is_some"],
        "delete" | "erase" => &["remove"],
        "entries" | "items" | "to_list" | "to_array" | "to_vec" | "to_a" => &["to_vector"],
        "dequeue" => &["pop_front"],
        "enqueue" => &["push_back"],
        "peek" => &["first", "last"],
        "sort_unstable" => &["sort"],
        "sort_by_key" => &["sort_by"],
        "par_sort_unstable" => &["par_sort"],
        "par_sort_by_key" => &["par_sort_by"],
        "powf" | "powi" => &["pow"],
        "popcount" | "bit_count" => &["count_ones"],
        _ => &[],
    }
}

/// `toUpperCase` as `to_upper_case`.
fn snake(name: &str) -> String {
    let mut out = String::new();

    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }

        out.extend(c.to_lowercase());
    }

    out
}

/// What to write for a method of another language that a built-in type has no
/// method for under any name.
pub(super) fn instead(kind: &str, name: &str) -> Option<String> {
    let text = match (kind, name) {
        ("String", "all" | "any" | "map" | "filter" | "enumerate" | "zip" | "position" | "first" | "last") => {
            return Some(format!("`.chars` gives its characters, as in `.chars.{name}`"));
        }
        ("String", "each" | "for_each") => "write `for c in x.chars`",
        ("String", "iter" | "into_iter" | "reverse" | "reversed" | "rev" | "sort" | "sorted" | "char_indices") => {
            "`.chars` gives its characters, as a Vector"
        }
        ("String", "char_at" | "at") => "`.chars.get i` gives the character at `i`, as an Option",
        ("String", "substring" | "substr" | "slice") => {
            "`.get (a..b)` gives a part of it as an Option, counted in bytes"
        }
        ("String", "display" | "to_string_lossy") => {
            return Some(format!("a path from Rust is a `String` too: leave out `.{name}`"));
        }
        ("String", "join") => "the list joins the text: `parts.join \", \"`",
        (
            "String",
            "to_i" | "to_int" | "to_f" | "to_float" | "int" | "float" | "parse_int" | "parse_float" | "atoi",
        ) => "`.parse` reads a number from text, and gives a Result",
        ("String", "is_ascii") => "write `.bytes.all (fun b -> b < 128)`",
        ("char", "is_ascii") => "write `u32.from c < 128`",
        ("char", "to_string" | "to_s" | "to_str" | "str") => "write `\"#{x}\"` or `String.from x`",
        ("char", "to_i" | "to_int") => {
            "`.to_digit` gives the value of a digit, and `u32.from x` the number of a `char`"
        }
        ("char", "to_u32" | "as_u32" | "ord" | "code" | "code_point") => "`u32.from x` gives its number",
        ("Vector", "index_of") => "`.position (_ == x)` says where `x` is",
        ("Vector", "rev") => "`.reversed` gives the items from the last one to the first",
        ("Vector", "shift" | "pop_front") => "`.remove 0` takes the first one out, and a `Deque` has `pop_front`",
        ("Vector", "unshift" | "push_front") => "`.insert 0 x` puts it first, and a `Deque` has `push_front`",
        ("Vector", "set") => "write `xs[i] = x`",
        ("Vector", "starts_with") => "write `xs.len >= ys.len && xs[..ys.len] == ys`",
        ("Vector", "ends_with") => "write `xs.len >= ys.len && xs[xs.len - ys.len..] == ys`",
        ("Vector", "next" | "next_back" | "peekable") => {
            "with a name, a chain and the iterator of a crate are a Vector of their items: loop over it, or take \
             the last one out with `.pop`. Only `.lazy`, as in `xs.lazy.map f`, keeps the iterator, for one loop"
        }
        ("Vector", "get_mut" | "first_mut") => "change an item in its place: `xs[i] += 1`, or `let x = &mut xs[i]`",
        ("Vector", "tail" | "rest") => "`.skip 1` gives all but the first",
        ("Vector", "count_if") => "write `.filter f |> .len`",
        ("Vector", "product") => "write `.fold 1 (*)`",
        ("Vector", "sorted_by" | "sorted_by_key" | "order_by" | "sort_on") => {
            "sort a copy: `let mut sorted = xs.clone`, and then `sorted.sort_by f`"
        }
        ("Vector", "sorted_with") => "sort a copy: `let mut sorted = xs.clone`, and then `sorted.sort_with f`",
        ("Map", "sort" | "sort_by" | "sort_by_key" | "sort_with" | "sorted" | "sorted_by" | "sorted_by_key") => {
            "sort its pairs: `let mut pairs = map.to_vector`, and then `pairs.sort_by (fun pair -> pair.1)`"
        }
        ("Map", "map" | "filter" | "filter_map" | "flat_map" | "fold" | "any" | "all" | "find" | "sum") => {
            return Some(format!("`.to_vector` gives its pairs: `map.to_vector.{name} (fun (key, value) -> …)`"));
        }
        ("Map", "get_or" | "get_or_default" | "get_or_else") => "write `.get key |> .unwrap_or other`",
        ("Map", "entry" | "setdefault" | "set_default" | "get_or_insert" | "or_insert") => {
            "`map[key] += 1` starts at 0, and `map[key].push x` at an empty Vector"
        }
        ("Map", "has_value") => "write `.values.contains x`",
        ("Option", "unwrap_or_default" | "get_or" | "get_or_else" | "or_default" | "value_or") => {
            "write `.unwrap_or other`"
        }
        ("Option", "get" | "value") => "`.unwrap` takes it out, and stops if there is none",
        ("Option", "is_some_and") => "write `x.map f |> .unwrap_or false`",
        ("Option" | "Result", "map_or") => "write `x.map f |> .unwrap_or other`",
        ("Option" | "Result", "map_or_else") => "write `x.map f |> .unwrap_or_else other`",
        ("Option", "replace" | "insert" | "get_or_insert") => {
            "`replace &mut x (Some value)` puts a value there, and gives the old one"
        }
        ("Option", "iter" | "into_iter" | "to_vector" | "to_vec" | "to_list" | "collect") => {
            "`if let Some v = x then …` uses what is in it, and `match x with` can make a Vector of it: \
             `| Some v -> [v]` and `| None -> []`"
        }
        ("Option", "if_present") => "write `if let Some v = x then …`",
        ("int" | "uint", "overflowing_add" | "overflowing_sub" | "overflowing_mul") => {
            "`checked_add`, `checked_sub` and `checked_mul` give an Option, which is `None` if the number doesn't fit"
        }
        ("int" | "uint", "sqrt") => "write `f64.from x |> .sqrt`, or `x.isqrt`, which is rounded down",
        ("int" | "uint", "is_even" | "even") => "write `x % 2 == 0`",
        ("int" | "uint", "is_odd" | "odd") => "write `x % 2 != 0`",
        ("int" | "uint", "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "exp" | "ln" | "log2" | "log10") => {
            return Some(format!("write `f64.from x |> .{name}`"));
        }
        ("float", "to_bits" | "to_le_bytes" | "to_be_bytes" | "to_ne_bytes") => {
            "`\"#{x}\"` has all of its digits, and `text.parse` reads the same number again"
        }
        ("float", "log") => "`.ln` is the natural logarithm, and there are `.log2` and `.log10`",
        ("int" | "uint", "times") => "write `for _ in 0..x`",
        ("int" | "uint", "to_f" | "to_float") => "write `f64.from x`",
        ("float", "to_i" | "to_int" | "trunc") => "`i64.truncate_from x` drops what is after the point",
        ("int" | "uint" | "float", _) => {
            let to = name.strip_prefix("to_").or_else(|| name.strip_prefix("as_")).filter(|t| INTS.contains(t))?;
            return Some(match kind {
                "int" | "uint" => format!("write `{to}.from x`"),
                _ => format!("`{to}.truncate_from x` drops what is after the point"),
            });
        }
        ("Vector", _) => return number_of_bytes(name),
        _ => return None,
    };

    Some(text.into())
}

/// `get_u32` and `read_u16_le` of Rust crates. They are for a `&[u8]` that gets shorter by it.
fn number_of_bytes(name: &str) -> Option<String> {
    let number = name.strip_prefix("get_").or_else(|| name.strip_prefix("read_"))?;
    let (number, order) = match number.strip_suffix("_le") {
        Some(number) => (number, "le"),
        None => (number.strip_suffix("_be").unwrap_or(number), "be"),
    };
    let bits: usize = number.trim_start_matches(['i', 'u']).parse().ok().filter(|_| INTS.contains(&number))?;
    let size = bits / 8;
    Some(format!("`{number}.from_{order}_bytes bytes[0..{size}]` makes one of the first {size} bytes"))
}

/// Is this a function of other languages, `sqrt` or `powf`, that is a method of numbers here?
pub fn is_written_as_method(name: &str) -> bool {
    is_method_of_numbers(name)
        || known_as(name).iter().any(|own| is_method_of_numbers(own))
        || instead("float", name).is_some()
}

/// What Nozomi calls a word of another language.
pub(super) fn own_word(name: &str) -> Option<&'static str> {
    match name {
        "println" | "puts" => Some("print"),
        "eprintln" => Some("eprint"),
        _ => None,
    }
}

/// What to write for a word that another language has, and the word itself if there is one here.
pub(super) fn word_of_others(name: &str) -> Option<(&'static str, Option<&'static str>)> {
    let said = match name {
        "True" => ("it is called `true`", Some("true")),
        "False" => ("it is called `false`", Some("false")),
        _ if super::null::WORDS.contains(&name) => {
            ("what may be missing is an Option, such as an `i32?`: `None`, or `Some x`", Some("None"))
        }
        "this" => ("it is called `self`", None),
        "dyn" => ("write it in parentheses, and with the `&` after it: `f (dyn &x)`", None),
        "float" | "double" | "float64" => ("write `f64.from x`, which makes one of another number", None),
        "or" => ("write `||`", None),
        "input" | "readline" | "read_line" | "readLine" | "gets" => {
            ("`Io.read_line` reads a line. It gives an Option, which is `None` at the end of the input", None)
        }
        "range" => ("write `0..n`: `for i in 0u32..10` goes from 0 to 9", None),
        "str" => ("write `\"#{x}\"`, which makes text of any value", None),
        "enumerate" => ("it is a method: `for (i, x) in xs.enumerate`", None),
        "throw" | "raise" => ("`fail \"why\"` returns an error, from a function that gives a `Result`", None),
        "pass" => ("`()` does nothing, and `...` stands for code that isn't written yet", Some("()")),
        "not" => ("write `!` before the value, as in `!ready` or `!(a && b)`", None),
        "typeof" | "type" => ("`nozomi types file.nz` shows the type of every name", None),
        "math" => ("numbers have methods for it, such as `2.0.sqrt` and `x.sin`", None),
        "os" | "sys" => ("`Fs` is for files, `Env` for the environment, and `Process` for other programs", None),
        "process" => (
            "`Env.get \"HOME\"` reads the environment, `Env.args` the arguments, and `Process.exit 1` ends the program",
            None,
        ),
        "Box" => {
            ("leave it out: a type can hold itself, as in `next: Node?`, and a new value needs no `Box.new`", None)
        }
        "json" | "JSON" => ("`Json.parse text` reads it", None),
        "random" => ("`Random.below 6u32` gives a number from 0 to 5", None),
        "time" | "datetime" => {
            ("`Time.now` starts a clock, and `Time.unix_secs` is the time in seconds since 1970", None)
        }
        "console" => ("`print x` writes a line", None),
        "strings" => ("texts have methods for it, such as `text.upper` and `text.split \",\"`", None),
        "sort" => ("a list has methods for it: `xs.sort`, and `xs.sorted` for a new list", None),
        "strcmp" => ("write `a == b`", None),
        "malloc" | "calloc" | "free" => {
            ("memory is freed by itself, and `Vector.filled 10 0` makes a list of a length", None)
        }
        "defer" => ("files and locks close by themselves. Write what else comes last on the last line", None),
        _ => return None,
    };
    Some(said)
}

pub(super) fn no_trait(name: &str) -> String {
    format!("no trait named `{name}`")
}

fn is_operator_trait(name: &str) -> bool {
    let of = name.strip_suffix("Assign").unwrap_or(name);
    matches!(of, "Add" | "Sub" | "Mul" | "Div" | "Rem" | "Neg" | "Num")
}

/// The trait that a name of another language stands for, and what it is for.
fn own_trait(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "Show" | "ToString" => Some(("Display", "`#{…}`")),
        "PartialEq" => Some(("Eq", "`==`")),
        "PartialOrd" => Some(("Ord", "`<` and sorting")),
        _ => None,
    }
}

impl super::CheckError {
    /// The help for a `wrong` name after a dot.
    pub(super) fn offer(&mut self, wrong: &str, hint: Option<Hint>) {
        let Some(hint) = hint else { return };
        self.fix = match hint.name {
            Some(right) => Fix::rename_last(&self.span, wrong, &right),
            None if hint.help.starts_with(AS_TEXT) => Fix::text_of(&self.span, wrong),
            None if hint.help.starts_with("write `.value.") => {
                Fix::rename_last(&self.span, wrong, &format!("value.{wrong}"))
            }
            None => None,
        };

        if let Some(fix) = self.fix.as_mut().filter(|_| hint.is_sure) {
            fix.applies = Applies::Machine;
        }

        self.help = Some(hint.help);
    }

    /// The same once the docs of a crate say what is `near`, and which `use` it `needs`. A name that
    /// is nearer stays.
    pub(crate) fn offer_near(&mut self, wrong: &super::Misspelt, near: &str, needs: Option<&str>) {
        let offered = self.fix.as_ref().and_then(|fix| fix.edits.first()?.new.rsplit(' ').next());
        let far = (distance(&wrong.name, near), needs.is_some());

        if offered.is_some_and(|other| (distance(&wrong.name, other), false) < far) {
            return;
        }

        if let Some(needs) = needs.filter(|_| near == wrong.name) {
            let hint = Hint::words(format!("a Rust trait has it: add `use {needs}` to this file"));
            return self.offer(&wrong.name, Some(hint));
        }

        let shown = match &wrong.of[..] {
            [Ty::Con(of, _)] if !wrong.is_on_value => format!("{of}.{near}"),
            _ => near.to_string(),
        };
        let mut hint = Hint { help: format!("did you mean `{shown}`?"), ..Hint::near(near) };

        if let Some(needs) = needs {
            hint.help += &format!(" It needs `use {needs}` in this file");
        }

        self.offer(&wrong.name, Some(hint));
    }
}

/// The `x` of "did you mean `x`?".
fn nearest_in_help(e: &super::CheckError) -> Option<String> {
    Some(e.help.as_ref()?.strip_prefix("did you mean `")?.strip_suffix("`?")?.to_string())
}

/// Where the code of each function and method is.
fn functions(items: &[Stmt]) -> Vec<Span> {
    items
        .iter()
        .flat_map(|item| match item {
            Stmt::Fns { fns, .. } => fns.iter().map(|f| f.body.span.clone()).collect(),
            Stmt::Impl(i) => functions(&i.items),
            _ => vec![],
        })
        .collect()
}

/// What to write instead, in words. If it is only another name, that too.
pub(super) struct Hint {
    pub help: String,
    pub name: Option<String>,
    /// Does the other name mean exactly the same?
    pub is_sure: bool,
}

impl Hint {
    pub(super) fn near(name: &str) -> Hint {
        Hint { help: format!("did you mean `{name}`?"), name: Some(name.into()), is_sure: false }
    }

    pub(super) fn words(help: String) -> Hint {
        Hint { help, name: None, is_sure: false }
    }
}

/// What to write in place of an `.into`.
pub(super) const INTO: &str = "`T.from x` makes a `T` of `x`";

impl<'a> Checker<'a> {
    /// Is there a trait with this name? If not, it has told so. The name alone is at `span`
    /// if `is_name`.
    pub(super) fn is_known_trait(&mut self, name: &str, span: &Span, is_name: bool) -> bool {
        if STD_TRAITS.contains(&name) || self.traits.contains_key(name) {
            return true;
        }

        let message = no_trait(name);

        if self.errors.iter().any(|e| e.span == *span && e.message == message) {
            return false;
        }

        let near = nearest(name, STD_TRAITS.iter().copied().chain(self.traits.keys().map(String::as_str)));
        let near = near.map(String::from);
        let own = own_trait(name);
        let makes_one = matches!(name, "From" | "Into" | "TryFrom" | "TryInto");
        let e = self.error("unknown-name", span, message);

        match own {
            Some((own, of)) => {
                e.help = Some(format!("the trait for {of} is `{own}`"));

                if is_name && own == "Display" {
                    e.fix = Fix::replace(Applies::Machine, span.clone(), own);
                }
            }
            None if !is_name && is_operator_trait(name) => {
                e.help = Some(
                    "only numbers have operators: write a method, such as `add`, and call it with `a.add b`".into(),
                );
            }
            None if makes_one => {
                let help = "a function makes one of another type. For an error, a variant such as \
                            `| File Io.Error from` lets `try` do it";
                e.help = Some(help.into());
            }
            None => {
                // One of another module may need its path.
                let is_here = |near: &&String| !near.contains('.');
                e.fix = near.as_ref().filter(is_here).and_then(|near| Fix::rename_first(span, name, near));
                e.help = near.map(|near| format!("did you mean `{near}`?"));
            }
        }

        false
    }

    /// `sqrt x` is `x.sqrt`. `first` is the value that the method is of, and `is_step` says that
    /// it stands before a `|>`.
    pub(super) fn offer_method(&mut self, f: &Expr, args: &[Arg], first: &Ty, is_step: bool) {
        let ExprKind::Name(name) = &f.kind else { return };
        let is_unknown = |e: &&mut super::CheckError| e.code == "unknown-name" && e.span == f.span;

        if args.iter().any(|a| a.label.is_some()) || !self.errors.iter_mut().rev().any(|e| is_unknown(&e)) {
            return;
        }

        let of_math = name.strip_prefix("Math.");
        let name = of_math.unwrap_or(name);
        let mut of = self.resolve(first);
        let mut given = args.len() + is_step as usize - 1;

        // `pow(x, 2.0)`
        let tuple = match (args, &of) {
            ([Arg { value: Expr { kind: ExprKind::Tuple(_), .. }, .. }], Ty::Tuple(all)) if !is_step => all.clone(),
            _ => vec![],
        };

        if let [one, rest @ ..] = &tuple[..] {
            (of, given) = (self.resolve(one), rest.len());
        }

        let keys: &[&str] = match &of {
            Ty::Con(tn, _) => &[builtin_key(tn)],
            Ty::Var(v) if self.vars[*v as usize].kind == Kind::Float => &["float"],
            Ty::Var(v) if self.vars[*v as usize].kind != Kind::Any => &["int"],
            Ty::Var(_) | Ty::Error => &["float", "int", "Vector"],
            _ => return,
        };

        let own = [name].into_iter().chain(known_as(name).iter().copied());
        let found = own.flat_map(|own| keys.iter().map(move |key| (own, *key)));
        let mut found = found.filter_map(|(own, key)| {
            let of_core = (key, own) == ("Vector", "sorted");
            Some((own, builtin_method(key, own).or(of_core.then_some("Vector<T> -> Vector<T>"))?))
        });
        let found = found.next();
        // `log x` of an unknown `x` may write a line.
        let is_number = of_math.is_some() || keys.len() == 1;
        let hint = (found.is_none() && is_number).then(|| instead(keys[0], name)).flatten();
        let Some(e) = self.errors.iter_mut().rev().find(is_unknown) else { return };

        let Some((own, signature)) = found else {
            if hint.is_some() {
                (e.help, e.fix) = (hint, None);
            }

            return;
        };

        let takes = signature.split(" -> ").count() - 2;
        let others = &["", " a", " a b"][takes.min(2)];
        let before = if is_step { "x |> " } else { "x" };
        e.help = Some(format!("it is a method: write `{before}.{own}{others}`"));
        e.fix = None;

        if given != takes {
            return;
        }

        e.fix = match args {
            // `16.sqrt` says no type.
            [Arg { value: Expr { kind: ExprKind::Int(_, None), .. }, .. }, ..] if !is_step => None,
            _ if is_step => Fix::replace(Applies::Machine, f.span.clone(), format!(".{own}")),
            [first, ..] => {
                let call = f.span.start..args[args.len() - 1].value.span.end;
                // `max xs` has to have a value there too.
                let value = if keys == ["Vector"] && matches!(own, "max" | "min") { ".unwrap" } else { "" };
                let mut fix = Fix::replace(Applies::Machine, call, format!("{BEFORE_NAME}{own}{value}"));
                fix.iter_mut().flat_map(|f| &mut f.edits).for_each(|e| e.from = Some(first.value.span.clone()));
                fix
            }
            [] => None,
        };
    }

    /// The type of the near name that the last error offers, for `errors_that_stay`. Everywhere else
    /// it is only a guess, and a wrong one would bring errors of its own.
    pub(super) fn as_if(&mut self, near: Option<String>, get: impl FnOnce(&mut Self, &str) -> Ty) -> Ty {
        self.has_near_name |= near.is_some();
        let Some(near) = near.filter(|_| self.takes_near_names) else { return Ty::Error };
        self.takes_near_names = false;
        let t = get(self, &near);
        self.takes_near_names = true;
        t
    }

    pub(super) fn member_hint(&self, t: &Ty, name: &str) -> Option<Hint> {
        let words = |help: String| Some(Hint::words(help));
        let Ty::Con(tn, args) = t else { return None };
        let has_in = |tn: &str, m: &str| {
            self.has_method(tn, m)
                || builtin_method(builtin_key(tn), m).is_some()
                || built_in_methods(builtin_key(tn)).any(|b| b == m)
        };
        let has = |m: &str| has_in(tn, m);
        let as_here = snake(name);

        // `value.text` for a `.Text`.
        let variants = self.enums.get(tn).into_iter().flat_map(|e| &e.variants);

        if let Some(v) = variants.filter(|v| !v.payload.is_empty()).find(|v| v.name.eq_ignore_ascii_case(name)) {
            return words(format!("it can be a `.{}`: take out what is in it with a `match`", v.name));
        }

        // Like a Mutex.Guard.
        if has("value") && args.iter().any(|a| matches!(self.resolve(a), Ty::Con(of, _) if has_in(&of, name))) {
            let help = format!("write `.value.{name}`: `value` is what it holds");
            return Some(Hint { help, name: None, is_sure: true });
        }

        // How many times each item is there.
        if let ("Vector", "tally" | "counter" | "frequencies" | "value_counts", [item]) =
            (builtin_key(tn), as_here.as_str(), &args[..])
        {
            let item = self.show(item);
            let item = item.strip_prefix('&').unwrap_or(&item);
            return words(format!(
                "count in a loop: `counts[item] += 1`, after `let mut counts: Map<{item}, usize> = Map.new`"
            ));
        }

        if let Some((m, is_sure)) = self.renamed(t, name).filter(|(m, _)| has(m)) {
            return Some(Hint { help: format!("it is called `{m}`"), name: Some(m.into()), is_sure });
        }

        if let Some(hint) = self.differs(t, name).or_else(|| instead(builtin_key(tn), &as_here)) {
            return words(hint);
        }

        let held = args.first().filter(|_| tn == "Option" || tn == "Result").map(|a| self.resolve(a));

        if let Some(Ty::Con(of, _)) = held {
            if has_in(&of, &as_here) || self.structs.get(&of).is_some_and(|s| s.fields.iter().any(|f| f.0 == name)) {
                if tn == "Result" {
                    return self.taken_out(t).map(|(help, _)| Hint::words(help));
                }

                return words(format!(
                    "it may be `None`: `x.map .{as_here}`, or take the value out with `if let Some v = x then …`"
                ));
            }
        }

        if as_here != name && has(&as_here) {
            return Some(Hint { help: format!("it is called `{as_here}`"), name: Some(as_here), is_sure: false });
        }

        if let Some(m) = known_as(&as_here).iter().find(|m| has(m)) {
            return Some(Hint { help: format!("it is called `{m}`"), name: Some(m.to_string()), is_sure: false });
        }

        match as_here.as_str() {
            "to_string" | "to_s" | "to_str" | "to_owned" if tn == "String" => {
                return words(format!("{AS_TEXT}. A text in quotes is a `String` already"));
            }
            "to_string" | "to_s" | "to_str" => return words(format!("{AS_TEXT}, which makes text of any value")),
            "iter" | "into_iter" | "iter_mut" | "collect" | "copied" | "cloned" | "as_str" | "to_owned" | "to_vec"
            | "to_vector" => {
                return words(format!("leave out `.{name}`"));
            }
            "each" | "for_each" => return words("write a `for` loop".into()),
            "into" => return words(INTO.into()),
            _ => {}
        }

        let fields = self.structs.get(tn).into_iter().flat_map(|s| s.fields.iter().map(|f| f.0.as_str()));
        let methods = self.methods.get(tn).into_iter().flatten().map(|m| m.0.as_str()).filter(|m| !m.contains('#'));
        let known = builtin_members(tn, false).map(|m| m.0);
        let listed: Vec<&str> = built_in_methods(builtin_key(tn)).collect();
        let copies = (self.implements(t, "Clone") != Some(false)).then_some("clone");
        let near = nearest(name, fields.chain(methods).chain(known).chain(listed).chain(copies));

        let item = args.first().filter(|_| tn == "Vector").map(|item| self.resolve(item));

        if item.is_some_and(|item| self.has_member(&item, name)) {
            return words(format!("its items have `{name}`, and not the list"));
        }

        if let Some(near) = near {
            return Some(Hint::near(near));
        }

        if tn == "Result" {
            return self.taken_out(t).map(|(help, _)| Hint::words(help));
        }

        let shown = self.show(t);
        let module = shown.split('<').next()?;
        crate::link::library_modules()
            .any(|m| m == module)
            .then(|| format!("`nozomi guide {module}` shows what it has"))
            .and_then(words)
    }

    /// How to get what an Option or a Result holds, and whether `try` does it here.
    pub(super) fn taken_out(&self, t: &Ty) -> Option<(String, bool)> {
        let Ty::Con(of, _) = self.resolve(t) else { return None };
        let (may_be, back, other) = match of.as_str() {
            "Option" => ("`None`", "`None`", "`if let Some v = x then …`"),
            "Result" => ("an `Err`", "the `Err`", "`match x with …`"),
            _ => return None,
        };
        let is_closure = self.ret.last().is_some_and(|r| matches!(r.awaits, super::Awaits::Closure));
        let can_try = self.ret.last().is_some_and(|r| match self.resolve(&r.ret) {
            Ty::Con(ret, _) => ret == of,
            Ty::Var(_) => of == "Result" && !is_closure,
            t => of == "Result" && r.is_open_main && t == unit(),
        });
        let help = match can_try {
            true => format!("it may be {may_be}: `try` takes the value out, or returns {back}"),
            false => format!("it may be {may_be}: take the value out with {other} or `x.unwrap_or other`"),
        };
        Some((help, can_try))
    }

    /// Where a crate's value only leads to `target`, its copy is one step further away.
    pub(super) fn copy_hint(&self, target: &Ty, name: &str) -> Option<String> {
        let Ty::Con(tn, _) = target else { return None };
        let is_copy = matches!(name, "to_vec" | "to_vector" | "to_owned" | "into_owned");
        let has_own = builtin_method(builtin_key(tn), name).is_some() || self.has_method(tn, name);
        let shown = self.show(target);
        (is_copy && !has_own && !tn.starts_with("Rust.")).then(|| format!("`(*x).clone` makes a `{shown}` of it"))
    }

    /// A type of a crate that has a `from` for what was found.
    pub(super) fn from_hint(&mut self, expected: &Ty, found: &Ty, span: &Span) -> Option<String> {
        let (expected, found) = match (self.resolve(expected), self.resolve(found)) {
            // `names.sort_by fun a b -> a.cmp b`
            (Ty::Fn(_, e), Ty::Fn(_, f)) if is_order(&self.resolve(&e)) => (self.resolve(&e), self.resolve(&f)),
            // `Err "odd"` and `fail "odd"`
            (Ty::Con(n, e), Ty::Con(m, f)) if n == "Result" && n == m && self.show(&f[1]) == "String" => {
                (self.resolve(&e[1]), self.resolve(&f[1]))
            }
            types => types,
        };
        let Ty::Con(tn, _) = &expected else { return None };

        if is_order(&expected) && is_int(&found) {
            let help = "Nozomi's `cmp` gives a number. With `use Rust.std.cmp.Ord`, `Ord.cmp a b` gives an `Ordering`";
            return Some(help.into());
        }

        let short = tn.rsplit('.').next()?;

        // A `from` can want a list with a length that is known.
        if matches!(&found, Ty::Con(n, _) if n == "Vector") && !self.versions_here(tn, "from_iter", span).is_empty() {
            return Some(format!("make one with `{short}.from_iter`"));
        }

        // The errors of `anyhow` and `eyre` take a text only there.
        if self.show(&found) == "String" && !self.versions_here(tn, "msg", span).is_empty() {
            return Some(format!("make one with `{short}.msg`"));
        }

        if matches!(found, Ty::Var(_) | Ty::Error) || !self.is_made_from(tn, &expected, &found, span) {
            return None;
        }

        Some(format!("make one with `{short}.from`"))
    }

    /// The only variant of an enum that has nothing but a `wanted` in it, such as the `.Text` of a
    /// `Json.Value`.
    pub(super) fn variant_that_holds(&self, of: &Ty, wanted: &Ty) -> Option<String> {
        let (Ty::Con(of, _), Ty::Con(wanted, args)) = (self.resolve(of), self.resolve(wanted)) else { return None };
        let of = self.enums.get(&of).filter(|e| e.params.is_empty() && args.is_empty())?;
        let is_it = |v: &&super::VariantSig| matches!(&v.payload[..], [Type::Path { segments, args }] if args.is_empty() && segments.join(".") == wanted);
        let mut found = of.variants.iter().filter(is_it);
        found.next().filter(|_| found.next().is_none()).map(|v| v.name.clone())
    }

    /// What to write instead of an `.into` where this type is expected.
    pub(super) fn say_into(&mut self, expected: &Ty, span: &Span) {
        let Some(of) = self.intos.get(span).cloned() else { return };
        let (expected, of) = (self.resolve(expected), self.resolve(&of));

        if matches!(expected, Ty::Var(_) | Ty::Error) {
            return;
        }

        let help = match self.could_be(&expected, &of) {
            true => Some("leave out `.into`".into()),
            false if is_int(&expected) && is_int(&of) => {
                let (from, to) = (self.show(&of), self.show(&expected));
                Some(match always_fits(&from, &to) {
                    true => format!("write `{to}.from x`"),
                    false => format!("`{to}.try_from x` gives a Result, as not every `{from}` fits"),
                })
            }
            false => self.from_hint(&expected, &of, span),
        };
        let its_error = self.errors.iter_mut().find(|e| e.span == *span);

        if let (Some(help), Some(e)) = (help, its_error) {
            e.help = Some(help);
        }
    }

    /// Where only one of the two Results of a `within` is taken apart, or none, says how to do it.
    pub(super) fn say_both_results(&mut self, file: &File) {
        for (at, one) in std::mem::take(&mut self.twice) {
            let Some(around) = functions(&file.items).into_iter().find(|f| f.contains(&at.start)) else { continue };
            let two = Ty::Con("Result".into(), vec![one.clone(), con(STOPPED)]);
            let left = [&one, &two].map(|t| self.show(t));
            let is_left = |message: &str| {
                left.iter().any(|t| {
                    message.starts_with(&format!("a `{t}` has no")) || message.ends_with(&format!("found `{t}`"))
                })
            };

            for e in self.errors.iter_mut().filter(|e| around.contains(&e.span.start) && is_left(&e.message)) {
                if e.span != at {
                    e.notes.push((at.clone(), format!("this gives a `{}`", left[1])));
                }

                e.help = Some(BOTH_RESULTS.into());
            }
        }
    }

    pub(super) fn function_hint(&self, of: &str, name: &str) -> Option<Hint> {
        let words = |help: &str| Some(Hint::words(help.into()));

        match (of, name) {
            ("Io", "write" | "write_all" | "write_str" | "print") => {
                words("`print text` writes a line, and `Io.write_bytes text.bytes` writes text without a line break")
            }
            ("String", "from_utf8_lossy" | "from_utf8_unchecked") => {
                words("`String.from_utf8 bytes` gives an Option, which is `None` if the bytes aren't text")
            }
            ("Time.Duration", "from_secs" | "from_millis" | "from_micros" | "from_nanos") => {
                let unit = name.trim_start_matches("from_");
                Some(Hint::words(format!("`Time.{unit} 5` makes one, after `use Nozomi.Time`")))
            }
            (_, "parse" | "from_str") if matches!(builtin_key(of), "int" | "uint" | "float") => {
                Some(Hint::words(format!(
                    "`text.parse` reads a number, and the type goes where the value does: `let n: Result<{of}, _> = text.parse`"
                )))
            }
            ("Map" | "SortedMap", "from" | "from_iter" | "of" | "from_entries") => {
                words("start with `.new`, and write `for (k, v) in pairs`, and in it `m[k] = v`")
            }
            _ => {
                let functions = self.methods.get(of).into_iter().flatten().map(|m| m.0.as_str());
                let functions = functions.filter(|m| !m.contains('#'));
                let variants = self.enums.get(of).into_iter().flat_map(|e| e.variants.iter().map(|v| v.name.as_str()));
                let known = builtin_members(of, true).map(|m| m.0).filter(|_| of != "Intrinsics");
                let of_lanes = ["all", "load", "from"].into_iter().filter(|m| crate::lanes::function(of, m).is_some());
                // `texts.map String.trim`
                let listed: Vec<&str> = built_in_methods(builtin_key(of)).collect();
                let methods = builtin_members(of, false).map(|m| m.0).chain(listed);

                match nearest(name, functions.chain(variants).chain(known).chain(of_lanes).chain(methods)) {
                    Some(near) => Some(Hint { help: format!("did you mean `{of}.{near}`?"), ..Hint::near(near) }),
                    None if of == "Io" => {
                        words("`Io.read_all.lines` has every line, and `Io.read_line` reads the next one")
                    }
                    None => self.in_module_of(of, name),
                }
            }
        }
    }

    /// `Money.sum` means the type `Money`, but its module of the same name has a `sum`.
    fn in_module_of(&self, of: &str, name: &str) -> Option<Hint> {
        let (module, _) = of.rsplit_once('.').filter(|(module, of)| module == of)?;
        let function = format!("{module}.{name}");
        let function = self.free_fns.iter().find(|f| f.name == function)?;
        let is_own = !self.library.iter().chain(self.other_packages).any(|part| part.contains(&function.span.start));
        is_own.then(|| {
            Hint::words(format!(
            "the type `{module}` has none, but its module has: add `use Crate.{module}.{name}`, and write `{name}` here"
        ))
        })
    }

    /// `of` has none of the name that the `value` was given for, but these.
    pub(super) fn no_field(&mut self, of: &str, field: &str, fields: &[String], value: &Span) {
        let near = nearest(field, fields.iter().map(String::as_str));
        let quoted: Vec<String> = fields.iter().map(|f| format!("`{f}`")).collect();
        let e = self.error("type-mismatch", value, format!("`{of}` has no field `{field}`"));
        e.fix = near.and_then(|near| Fix::rename_field(value, field, near));
        e.help = match (near, fields) {
            (Some(near), _) => Some(format!("did you mean `{near}`?")),
            (None, []) => None,
            (None, [only]) => Some(format!("its field is `{only}`")),
            (None, _) => Some(format!("its fields are {}", few(&quoted))),
        };
    }

    /// The value in `Order { name }`: if no variable has this name, the edit keeps that of the
    /// field.
    pub(super) fn field_value(&mut self, field: &str, value: &'a Expr) -> Ty {
        let before = self.errors.len();
        let ty = self.infer(value);

        if matches!(&value.kind, ExprKind::Name(name) if name == field) {
            for e in self.errors[before..].iter_mut().filter(|e| e.code == "unknown-name" && e.span == value.span) {
                let right = e.fix.as_ref().and_then(|fix| fix.edits.first()).map(|edit| edit.new.clone());
                e.fix = right.and_then(|right| Fix::rename_value(&value.span, field, &right));
            }
        }

        ty
    }

    /// `Order { nmae }` is one mistake, if the field and the variable are both called `name`.
    pub(super) fn misspelt_both(&mut self, field: &str, value: &Expr) {
        let is_here = |e: &super::CheckError| e.span == value.span && e.help.is_some();
        let of_value = self.errors.iter().position(|e| is_here(e) && e.message == format!("`{field}` is not defined"));
        let no_field = format!("has no field `{field}`");
        let of_field = self.errors.iter().position(|e| is_here(e) && e.message.ends_with(&no_field));
        let (Some(of_value), Some(of_field)) = (of_value, of_field) else { return };

        if self.errors[of_value].help == self.errors[of_field].help {
            let right = nearest_in_help(&self.errors[of_field]);
            self.errors[of_field].fix = right.and_then(|right| Fix::replace(Applies::Maybe, value.span.clone(), right));
            self.errors.remove(of_value);
        }
    }

    /// Why a `T: Rust.rand.Rng` can't have this method.
    pub(super) fn refused_of_bound(&self, tr: &str, name: &str) -> Option<String> {
        let refused = self.refused?;
        let of_method = refused.get(&format!("{tr}.{name}"));
        let of_method = of_method.map(|why| format!("`{tr}.{name}` can't be used yet: {why}"));
        of_method.or_else(|| Some(format!("the methods of `{tr}` can't be used yet: {}", refused.get(tr)?)))
    }

    /// Why the associated type with this name that a type of a crate has can't be used.
    pub(super) fn refused_part(&self, of: &Ty, name: &str) -> Option<&'a String> {
        let Ty::Con(of, _) = self.resolve(of) else { return None };
        self.refused?.get(&format!("{of}.{name}"))
    }

    /// What a type parameter with these bounds doesn't have.
    pub(super) fn bounds_hint(&self, bounds: &[String], name: &str) -> Hint {
        let vals = bounds.iter().filter_map(|b| self.traits.get(b)).flat_map(|t| &t.vals);
        let near = nearest(name, vals.map(|v| v.name.as_str())).map(Hint::near);
        near.unwrap_or_else(|| Hint::words(format!("its bounds ({}) don't have `{name}`", bounds.join(", "))))
    }

    /// The variant that a misspelt one can be: one of `t`, if that is known to be an enum.
    pub(super) fn near_variant(&self, name: &str, t: &Ty) -> Option<String> {
        let own = match self.resolve(t) {
            Ty::Con(of, _) => self.enums.get(&of),
            _ => None,
        };
        let is_seen = |of: &str, at: usize| {
            matches!(of, "Option" | "Result") || !self.library.iter().any(|part| part.contains(&at))
        };
        let all =
            self.enums.iter().filter(|(of, e)| is_seen(of, e.at) && !self.unnamed.is_some_and(|u| u.contains(*of)));
        let all = all.map(|(_, e)| e).filter(|_| own.is_none());
        let variants = own.into_iter().chain(all).flat_map(|e| e.variants.iter().map(|v| v.name.as_str()));
        // That of an atomic: `count.load .Relaxed`.
        let is_order = matches!(self.resolve(t), Ty::Con(of, _) if of == "Ordering") || own.is_none();
        let near = nearest(name, variants).or_else(|| nearest(name, super::ORDERINGS.into_iter().filter(|_| is_order)));
        near.map(String::from)
    }
}

/// The letters of a name, in the order of the alphabet.
fn sorted(text: &str) -> Vec<char> {
    let mut letters: Vec<char> = text.chars().collect();
    letters.sort();
    letters
}

/// Can a name with this many mistakes be meant? With 2 in 4 letters, `note` would be a `date`.
fn is_typo(name: &str, mistakes: usize) -> bool {
    match name.chars().count() {
        0 | 1 => mistakes == 0,
        2..=4 => mistakes <= 1,
        _ => mistakes <= 2,
    }
}

/// The name closest to `name`, if one is a typo away.
pub fn nearest<'n>(name: &str, names: impl Iterator<Item = &'n str>) -> Option<&'n str> {
    // Most names have too many letters that the other one doesn't have. This sees it at once, and
    // a big program has many names.
    let letters = |text: &str| text.chars().fold(0u64, |all, c| all | 1 << (c as u32 % 64));
    let own = letters(name);
    let is_far = |other: &str| {
        let other = letters(other);
        (own & !other).count_ones().max((other & !own).count_ones()) > 2
    };

    let own = sorted(name);

    names
        .filter(|other| !is_far(other))
        // `i46` is `i64` with two letters swapped, before it is an `i16`.
        .map(|other| (distance(name, other), sorted(other) != own, other))
        .filter(|(distance, ..)| is_typo(name, *distance))
        .min()
        .map(|(.., other)| other)
}

fn is_order(t: &Ty) -> bool {
    matches!(t, Ty::Con(n, _) if n == "Rust.std.cmp.Ordering")
}

#[cfg(test)]
mod tests {
    use super::{distance, is_typo, nearest, sorted};

    /// Someone who types fast swaps letters: that is one mistake, and not two.
    #[test]
    fn swapped_letters_are_one_mistake() {
        assert_eq!(distance("fodl", "fold"), 1);
        assert_eq!(distance("pirnt", "pritn"), 2);
        assert_eq!(nearest("fodl", ["fill", "fold"].into_iter()), Some("fold"));
        assert_eq!(nearest("u23", ["u8", "u32"].into_iter()), Some("u32"));
        assert_eq!(nearest("i46", ["i16", "i64"].into_iter()), Some("i64"));
    }

    /// Half of a short name is another name.
    #[test]
    fn a_short_name_has_one_mistake() {
        assert_eq!(nearest("note", ["date", "None", "mode"].into_iter()), None);
        assert_eq!(nearest("nmae", ["name"].into_iter()), Some("name"));
        assert_eq!(nearest("lenn", ["len"].into_iter()), Some("len"));
        assert_eq!(nearest("totel", ["title", "total"].into_iter()), Some("total"));
        assert_eq!(nearest("pirnt", ["print"].into_iter()), Some("print"));
    }

    /// The names that are left out before their distance is known are far away.
    #[test]
    fn the_nearest_name_is_the_nearest_of_all() {
        let words = ["len", "lne", "length", "count", "cuont", "cound", "größe", "grösse", "größer", "a", "ab", "日本"];
        let parts = words.iter().flat_map(|a| words.iter().map(move |b| format!("{a}{b}")));
        let names: Vec<String> = parts.chain(words.map(String::from)).collect();

        for name in &names {
            let others = || names.iter().filter(|n| *n != name).map(String::as_str);
            let has_others = |n: &str| sorted(n) != sorted(name);
            let near = others().map(|n| (distance(name, n), has_others(n), n));
            let near = near.filter(|(far, ..)| is_typo(name, *far));
            assert_eq!(nearest(name, others()), near.min().map(|(.., n)| n), "{name}");
        }
    }
}
