//! Functions of other languages, and what they are here.

use super::habits::is_same_place;
use super::members::builtin_key;
use super::{Checker, Kind, Ty, INTS};
use crate::ast::{BinOp, Expr, ExprKind, Span, StrPart};
use crate::fix::{Applies, Fix};

enum Here {
    /// It does the same, whatever it is given. `nozomi fix` writes this.
    Same(&'static str),
    /// It does something else for some input, which this says. Nothing is written.
    Differs(&'static str),
}

use Here::*;

/// A call of theirs is its name and what it is given: `strings.Join list text`. A method has what
/// it is of before the dot: `text.startsWith text`. The names between `|` do the same, and `*` is
/// the one that was written, in small letters. In ours, `a` is the first value, `b` the second one.
///
/// For what can be given, see [`Checker::is_what`].
type Row = (&'static str, Here);

/// Of each language only what people use every day: no more than fits on a screen.
const LANGUAGES: [(&str, &[Row]); 5] =
    [("C and C++", C), ("Go", GO), ("Python", PYTHON), ("TypeScript", TYPESCRIPT), ("Rust", RUST)];

const C: &[Row] = &[
    ("strlen text", Same("a.len")),
    ("text.size", Differs("`a.len` counts bytes, and `a.chars.len` characters")),
    ("list.size|map.size|set.size", Same("a.len")),
    ("list.push_back any", Same("a.push b")),
    ("map.count any", Differs("`a.contains_key b` says whether it is there, as a `bool`")),
    ("std.sort list.begin list.end", Same("a.sort")),
    ("std.sort floats.begin floats.end", Differs(NO_ORDER)),
    ("std.reverse any.begin any.end", Same("a.reverse")),
    ("std.max|std.min int int", Same("a.* b")),
    ("std.max|std.min float float", Differs(NOT_A_NUMBER)),
    ("std.sqrt|std.floor|std.ceil|std.round|std.sin|std.cos|std.tan|std.exp float", Same("a.*")),
    ("std.abs int", Same("a.abs")),
    ("fabs|std.abs|std.fabs float", Same("a.abs")),
    ("std.pow float float", Same("a.pow b")),
    ("std.to_string int", Same("\"#{a}\"")),
    ("std.to_string float", Differs("`\"#{a:.6}\"` has six digits after the point, and `\"#{a}\"` all that it needs")),
    ("atoi|atof text", Differs("`a.parse` gives a Result: it is an `Err` if the text is no number, where C gives 0")),
    ("std.stoi|std.stod text", Differs("`a.parse` gives a Result: it is an `Err` if the text is no number")),
    ("rand", Differs("`Random.below 6u32` gives a number from 0 to 5")),
];

const GO: &[Row] = &[
    ("strings.Contains text text", Same("a.contains b")),
    ("strings.HasPrefix text text", Same("a.starts_with b")),
    ("strings.HasSuffix text text", Same("a.ends_with b")),
    ("strings.TrimSpace text", Same("a.trim")),
    ("strings.Fields text", Same("a.words")),
    ("strings.Split text filled", Same("a.split b")),
    ("strings.Split text text", Differs("`a.split b` is the same, unless `b` is empty: Go takes the text apart then")),
    ("strings.Join list text", Same("a.join b")),
    ("strings.ReplaceAll text text text", Same("a.replace b c")),
    ("strings.Repeat text count", Same("a.repeat b")),
    ("strings.ToUpper text", Differs("`a.upper` makes `SS` of a `ß`, which Go leaves as it is")),
    ("strings.ToLower text", Differs("`a.lower` knows the `ς` at the end of a Greek word, which Go makes a `σ`")),
    ("strings.Index text text", Differs("`a.find b` gives an Option: it is `None`, and not -1, if nothing is found")),
    ("strconv.Itoa int", Same("\"#{a}\"")),
    ("strconv.Atoi text", Differs("`a.parse` gives a Result, which is an `Err` if the text is no number")),
    ("sort.Strings|sort.Ints|slices.Sort list", Same("a.sort")),
    ("sort.Float64s|slices.Sort floats", Differs(NO_ORDER)),
    ("slices.Contains list any", Same("a.contains b")),
    ("slices.Reverse any", Same("a.reverse")),
    ("math.Sqrt|math.Abs|math.Floor|math.Ceil|math.Round|math.Trunc float", Same("a.*")),
    ("math.Sin|math.Cos|math.Tan|math.Exp|math.Log2|math.Log10 float", Same("a.*")),
    ("math.Log float", Same("a.ln")),
    ("math.Pow float float", Same("a.pow b")),
    ("math.Max|math.Min float float", Differs(NOT_A_NUMBER)),
    ("math.Pi", Same("f64.PI")),
    ("float64 int", Same("f64.from a")),
    ("rand.Intn int", Same("Random.below a")),
    ("os.Exit byte", Same("Process.exit a")),
    ("os.ReadFile text", Differs("`Fs.read a` gives the text of a file, in a Result")),
    ("os.Args", Differs("`Env.args` has the arguments, but not the name of the program, which is the first one of Go")),
];

const PYTHON: &[Row] = &[
    ("len text", Differs("`a.len` counts bytes, and `a.chars.len` characters")),
    ("len list", Same("a.len")),
    ("text.startswith text", Same("a.starts_with b")),
    ("text.endswith text", Same("a.ends_with b")),
    ("text.join list", Same("b.join a")),
    ("text.split", Differs("`a.words` splits at spaces. Python also splits at the signs from 0x1c to 0x1f")),
    ("text.isdigit", Differs("`a.chars.all .is_digit` asks for 0 to 9 only, and is `true` for an empty text")),
    ("list.count any", Differs("write `(a.filter (_ == b)).len`")),
    ("map.get any any", Same("a.get b |> .unwrap_or c")),
    ("float int", Same("f64.from a")),
    ("float text", Differs("`a.parse` gives a Result, which is an `Err` if the text is no number")),
    ("round float int", Differs("`\"#{a:.2}\"` shows two digits after the point")),
    ("math.pi", Same("f64.PI")),
    ("math.sqrt float", Differs("`a.sqrt` is NaN for a number below 0, where Python stops")),
    ("math.floor|math.ceil float", Differs("`a.*` gives a float, and `i64.truncate_from a.*` a whole number")),
    ("random.random", Same("Random.float")),
    ("random.randrange int", Same("Random.below a")),
    ("random.randint int int", Differs("`1 + Random.below 6` is a number from 1 to 6: `below` never gives its limit")),
    ("random.choice any", Differs("`Random.rng.pick a` gives an Option, which is `None` if there are no items")),
    ("random.shuffle any", Differs("write `let mut rng = Random.rng`, and `rng.shuffle &mut a`")),
    ("os.path.exists text", Same("Fs.exists a")),
    ("os.path.isfile text", Same("Fs.is_file a")),
    ("os.path.isdir text", Same("Fs.is_dir a")),
    ("os.getenv text", Differs("`Env.get a` gives an Option. It is `None` also for what isn't UTF-8")),
    ("sys.exit byte", Same("Process.exit a")),
    (
        "sys.argv",
        Differs("`Env.args` has the arguments, but not the name of the program, which is the first one of Python"),
    ),
];

const TYPESCRIPT: &[Row] = &[
    ("text.toUpperCase|text.to_uppercase|text.to_upper|text.upcase", Same("a.upper")),
    ("text.toLowerCase|text.to_lowercase|text.to_lower|text.downcase", Same("a.lower")),
    ("text.startsWith|text.has_prefix text", Same("a.starts_with b")),
    ("text.endsWith|text.has_suffix text", Same("a.ends_with b")),
    ("text.includes text", Same("a.contains b")),
    ("text.indexOf text", Differs("`a.find b` gives an Option: it is `None`, and not -1, if nothing is found")),
    (
        "text.replaceAll text text",
        Differs("`a.replace b c` writes a `$` as it is. In JavaScript, `$&` is what was found"),
    ),
    ("text.length", Differs("`a.len` counts bytes, and `a.chars.len` characters")),
    ("list.length|map.length|set.length", Same("a.len")),
    ("list.append any", Same("a.push b")),
    ("plains.includes any", Same("a.contains b")),
    ("list.some any", Same("a.any b")),
    ("list.every any", Same("a.all b")),
    ("ints.sort minus", Same("a.sort")),
    ("map.has any", Same("a.contains_key b")),
    ("map.set any any", Same("a[b] = c")),
    ("set.has any", Same("a.contains b")),
    ("set.add any", Same("a.insert b")),
    ("float.toFixed any", Differs("`\"#{a:.2}\"` has two digits after the point. A half goes to the even digit")),
    ("isNaN|Number.isNaN float", Same("a.is_nan")),
    (
        "parseInt|parseFloat|Number text",
        Differs("`a.parse` gives a Result: it is an `Err`, and not NaN, for what is no number"),
    ),
    ("Math.round float", Differs("`a.round` makes -3 of -2.5, and JavaScript makes it -2")),
    ("Math.random", Same("Random.float")),
    ("Math.PI", Same("f64.PI")),
    ("process.exit byte", Same("Process.exit a")),
];

const RUST: &[Row] = &[
    ("Rc.clone|Arc.clone|Rust.std.rc.Rc.clone|Rust.std.sync.Arc.clone any", Same("a.clone")),
    ("text.split_whitespace", Same("a.words")),
    ("text.as_bytes", Same("a.bytes")),
    ("list.sort_unstable", Same("a.sort")),
    ("float.powf float", Same("a.pow b")),
    ("fs.read_to_string|std.fs.read_to_string|Fs.read_to_string text", Same("Fs.read a")),
    ("fs.write|std.fs.write text any", Same("Fs.write a b")),
    ("std.cmp.max|std.cmp.min|cmp.max|cmp.min int int", Same("a.* b")),
    ("std.process.exit byte", Same("Process.exit a")),
    (
        "env.args|std.env.args",
        Differs("`Env.args` has the arguments, but not the name of the program, which is the first one of Rust"),
    ),
    ("std.f64.consts.PI|f64.consts.PI", Same("f64.PI")),
    ("Instant.now|std.time.Instant.now", Same("Time.now")),
];

const NO_ORDER: &str = "floats have no order, because of NaN: write `a.sort_with f64.total_cmp`";
const NOT_A_NUMBER: &str = "`a.* b` gives the other number if one is NaN, and not NaN";

/// What can stand before the dot of a method.
const RECEIVERS: [&str; 8] = ["text", "list", "ints", "plains", "floats", "map", "set", "float"];

/// A row for the name that was written.
struct Found {
    /// What it is of, if it is a method, and what it is given.
    given: Vec<&'static str>,
    /// With the name in the place of its `*`.
    here: Here,
    name: String,
}

/// The rows for a function, or for a method with this name.
fn rows(name: &str, is_method: bool) -> impl Iterator<Item = Found> + '_ {
    let all = LANGUAGES.iter().flat_map(|(_, rows)| rows.iter());

    all.filter_map(move |(theirs, here)| {
        let mut words = theirs.split(' ');
        let mut names = words.next()?.split('|').map(|one| match one.split_once('.') {
            Some((of, method)) if RECEIVERS.contains(&of) => (Some(of), method),
            _ => (None, one),
        });
        let (of, _) = names.find(|(of, one)| of.is_some() == is_method && *one == name)?;
        let last = name.rsplit('.').next()?.to_lowercase();
        let here = match here {
            Same(ours) => Same(ours),
            Differs(why) => Differs(why),
        };
        Some(Found { given: of.into_iter().chain(words).collect(), here, name: last })
    })
}

/// `strings.ToUpper` of the expression that says it.
pub(super) fn path(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(name) => Some(name.clone()),
        ExprKind::Field(of, name) => Some(format!("{}.{name}", path(of)?)),
        _ => None,
    }
}

fn first_name(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Name(name) => Some(name),
        ExprKind::Field(of, _) => first_name(of),
        _ => None,
    }
}

/// `fun a b -> a - b`
fn is_minus(e: &Expr) -> bool {
    let ExprKind::Closure { params, body, .. } = &e.kind else { return false };
    let ExprKind::Binary(BinOp::Sub, a, b) = &body.kind else { return false };
    let names = params.iter().map(|p| match &p.kind {
        crate::ast::PatKind::Bind { name, .. } => Some(name.as_str()),
        _ => None,
    });
    names.eq([first_name(a), first_name(b)]) && [a, b].iter().all(|e| matches!(e.kind, ExprKind::Name(_)))
}

/// Is `(a, b)` what is given to a function of another language?
fn values(args: &[crate::ast::Arg]) -> Option<Vec<&Expr>> {
    if args.iter().any(|a| a.label.is_some()) {
        return None;
    }

    Some(match args {
        [one] => match &one.value.kind {
            ExprKind::Tuple(items) => items.iter().collect(),
            ExprKind::Unit => vec![],
            _ => vec![&one.value],
        },
        _ => args.iter().map(|a| &a.value).collect(),
    })
}

/// `xs.begin` for `xs.begin()`
fn uncalled(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Call(f, args) if matches!(&args[..], [one] if matches!(one.value.kind, ExprKind::Unit)) => f,
        _ => e,
    }
}

impl Checker<'_> {
    /// What ours is called, if a method of another language is only called something else, and
    /// whether it is given nothing more.
    pub(super) fn renamed(&self, of: &Ty, method: &str) -> Option<(&'static str, bool)> {
        rows(method, true).find_map(|row| {
            let Same(ours) = row.here else { return None };
            let mut words = ours.split(' ');
            let name = words.next()?.strip_prefix("a.")?;
            let is_name = name.chars().all(|c| c.is_alphanumeric() || c == '_');
            let has_same = words.eq(["b", "c"].into_iter().take(row.given.len() - 1));
            (is_name && has_same && self.is_a(row.given[0], of) == Some(true)).then_some((name, row.given.len() == 1))
        })
    }

    /// How a method of another language differs from ours.
    pub(super) fn differs(&self, of: &Ty, method: &str) -> Option<String> {
        rows(method, true).find_map(|row| match row.here {
            Differs(why) if self.is_a(row.given[0], of) == Some(true) => Some(why.replace('*', &row.name)),
            _ => None,
        })
    }

    /// Is this what a row wants? `None` if its type isn't known.
    fn is_a(&self, wanted: &str, t: &Ty) -> Option<bool> {
        let t = self.resolve(t);
        let kind = match &t {
            Ty::Error => return None,
            Ty::Var(v) => match self.vars[*v as usize].kind {
                Kind::Int => "int",
                Kind::Float => "float",
                _ => return None,
            },
            Ty::Con(name, _) => builtin_key(name),
            _ => "",
        };
        let item = || match &t {
            Ty::Con(_, args) if kind == "Vector" => args.first(),
            _ => None,
        };
        let is_int = matches!(kind, "int" | "uint");

        match wanted {
            "text" => Some(kind == "String"),
            "int" => Some(is_int),
            "count" => Some(matches!(&t, Ty::Con(name, _) if name == "usize") || matches!(t, Ty::Var(_)) && is_int),
            "float" => Some(kind == "float"),
            "map" => Some(kind == "Map"),
            "set" => Some(kind == "Set"),
            "ints" => item().map_or(Some(false), |t| self.is_a("int", t)),
            "floats" => item().map_or(Some(false), |t| self.is_a("float", t)),
            // Two floats, or two objects of JavaScript, aren't compared as ours are.
            "list" => item().map_or(Some(false), |t| self.is_a("float", t).map(|is_float| !is_float)),
            "plains" => item().map_or(Some(false), |t| match self.resolve(t) {
                Ty::Con(name, _) => Some(INTS.contains(&&*name) || matches!(&*name, "String" | "char" | "bool")),
                _ => self.is_a("int", t),
            }),
            _ => Some(true),
        }
    }

    /// `text`, `list` and the others are types. `filled` is a text that isn't empty, `byte` a
    /// number up to 255, and `minus` a function that subtracts. `any` is everything, and
    /// `list.begin` is a `.begin` of one.
    fn is_what(&self, wanted: &str, e: &Expr) -> Option<bool> {
        match (wanted, &e.kind) {
            ("filled", ExprKind::Str(parts)) => {
                Some(parts.iter().any(|part| matches!(part, StrPart::Text(text) if !text.is_empty())))
            }
            ("filled", _) => Some(false),
            ("byte", ExprKind::Int(n, _)) => Some(n.to_string().parse::<u8>().is_ok()),
            ("byte", _) => Some(false),
            ("minus", _) => Some(is_minus(e)),
            ("any", _) => Some(true),
            // The type of a number that an unknown function was given is lost.
            ("int" | "count" | "float", ExprKind::Int(_, None)) => Some(wanted != "float"),
            ("int" | "count" | "float", ExprKind::Float(_, _, None)) => Some(wanted == "float"),
            _ => self.expr_types.get(&(e as *const Expr)).and_then(|t| self.is_a(wanted, t)),
        }
    }

    /// Says what a function of another language is here, once a call of it has brought errors.
    #[inline(never)]
    pub(super) fn offer_ours(&mut self, e: &Expr, errors: usize) {
        let (f, args) = match &e.kind {
            ExprKind::Call(f, args) => (&**f, values(args)),
            ExprKind::Field(..) | ExprKind::Name(_) => (e, Some(vec![])),
            _ => return,
        };
        let Some(args) = args else { return };
        let is_unknown = first_name(f).is_some_and(|name| self.lookup(name).is_none());
        let (name, given) = match (&f.kind, path(f).filter(|_| is_unknown)) {
            (_, Some(path)) => (path, args),
            (ExprKind::Field(of, name), None) => (name.clone(), [&**of].into_iter().chain(args).collect()),
            _ => return,
        };
        let is_method = !is_unknown;
        // `split()` has an error at its `()`.
        let nothing = match &e.kind {
            ExprKind::Call(_, args) if given.len() == 1 => args.first().map(|a| &a.value.span),
            _ => None,
        };
        let is_its = |error: &super::CheckError| match is_method {
            true => error.span == f.span || error.span == e.span || Some(&error.span) == nothing,
            false => error.span.start == f.span.start && error.code == "unknown-name",
        };
        let Some(at) = self.errors[errors..].iter().position(is_its) else { return };
        let Some((row, values)) = self.row_of(&name, is_method, &given) else { return };

        let written = |text: &str| text.replace('*', &row.name);
        let of = given.first().and_then(|of| self.expr_types.get(&(*of as *const Expr)));
        let is_renamed = is_method && of.is_some_and(|of| self.renamed(of, &name).is_some());
        let error = &mut self.errors[errors + at];

        match row.here {
            Same(_) if is_renamed => error.fix.iter_mut().for_each(|fix| fix.applies = Applies::Machine),
            Differs(why) => (error.help, error.fix) = (Some(written(why)), None),
            Same(ours) => {
                let ours = written(ours);
                let values: Vec<Span> = values.iter().map(|v| v.span.clone()).collect();
                error.help = Some(format!("write `{ours}`"));
                error.fix = Some(Fix::ours(&e.span, &values, &ours));
            }
        }

        // `xs.begin` is a part of this mistake.
        let parts = row.given.iter().zip(&given).filter(|(wanted, _)| wanted.contains('.'));
        let parts: Vec<Span> = parts.map(|(_, e)| uncalled(e).span.clone()).collect();
        let mut later = self.errors.split_off(errors);
        later.retain(|error| !parts.contains(&error.span));
        self.errors.append(&mut later);
    }

    /// The row for what is `given`, and the values that `a`, `b` and `c` stand for.
    fn row_of<'e>(&self, name: &str, is_method: bool, given: &[&'e Expr]) -> Option<(Found, Vec<&'e Expr>)> {
        let count = rows(name, is_method).filter(|row| row.given.len() == given.len()).count();

        rows(name, is_method).filter(|row| row.given.len() == given.len()).find_map(|row| {
            let mut values = Vec::new();
            let mut known = Vec::new();

            for (wanted, &e) in row.given.iter().zip(given) {
                let (wanted, e) = match (wanted.split_once('.'), &uncalled(e).kind) {
                    (None, _) => (*wanted, e),
                    (Some((wanted, end)), ExprKind::Field(of, name)) if name == end => (wanted, &**of),
                    _ => return None,
                };

                known.push((wanted, self.is_what(wanted, e)));
                values.push(e);
            }

            // One that isn't known yet is as the other one of a `max`, or the row is the only one.
            let is_it = |(wanted, fits): &(&str, Option<bool>)| {
                fits.unwrap_or(count == 1 || known.contains(&(*wanted, Some(true))))
            };

            if !known.iter().all(is_it) {
                return None;
            }

            let is_one = row.given.iter().any(|wanted| wanted.contains('.'));

            if is_one && !values.windows(2).all(|two| is_same_place(two[0], two[1])) {
                return None;
            }

            Some((row, values))
        })
    }

    /// `"-" * 20` and `[0] * 9`. A text and a list have functions for that.
    pub(super) fn repeats(&mut self, of: &Expr, count: &Expr, of_type: &Ty, times: &Ty, span: &Span) -> bool {
        let Ty::Con(name, args) = self.resolve(of_type) else { return false };

        if !matches!(name.as_str(), "String" | "Vector") || !self.is_number(times) {
            return false;
        }

        // The type of a number that is only written here.
        if matches!(self.resolve(times), Ty::Var(_)) {
            let _ = self.unify(times, &Ty::Con("usize".into(), Vec::new()), &count.span);
        }

        args.iter().for_each(|item| self.give_up(item));

        let (what, help, first, call) = match &of.kind {
            _ if name == "String" => ("a text", "write `text.repeat n`", Some(&of.span), "$a.repeat $b"),
            ExprKind::Array(items) => {
                let item = if let [item] = &items[..] { Some(&item.span) } else { None };
                ("a list", "`Vector.filled n item` makes a list of `n` equal items", item, "Vector.filled $b $a")
            }
            _ => ("a list", "`Vector.filled n item` makes a list of `n` equal items", None, ""),
        };
        let e = self.error("type-mismatch", span, format!("`*` doesn't repeat {what}"));
        e.help = Some(help.into());
        e.fix = first.and_then(|first| Fix::as_call(Applies::Maybe, &of.span, first, &count.span, call));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_fits_on_a_screen() {
        for (language, rows) in LANGUAGES {
            assert!(rows.len() <= 32, "{language} has {}", rows.len());
        }
    }
}
