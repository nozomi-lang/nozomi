//! Random functions that count with small numbers: a built program must stop
//! where the interpreter stops, and print the same. `ranges.rs` leaves out the
//! overflow and index checks it can prove, and a debug build says when one was needed.
//!
//! Set `NOZOMI_NUMBERS_SEED` for other functions, `NOZOMI_NUMBERS` for more of
//! them, and `NOZOMI_NUMBERS_SHOW` to print them.

mod common;

use common::{setting, Rng};
use nozomi_compiler::build::{build, to_rust, BuildError};
use nozomi_compiler::check::check_file_facts;
use nozomi_compiler::disk::{for_test, run_new};
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::link::{link, Linked};
use std::fmt::Write;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const FUNCTIONS: usize = 400;
const INPUTS: [(i32, i32); 7] = [(0, 0), (3, 7), (60, 1), (100, 5), (127, 128), (200, 90), (255, 254)];
const TYPES: [(&str, i64, i64); 4] = [("u8", 0, 255), ("i8", -128, 127), ("u16", 0, 65535), ("i16", -32768, 32767)];

/// Writes one function. All of its numbers have the same type.
struct Writer<'r> {
    rng: &'r mut Rng,
    of: (&'static str, i64, i64),
    text: String,
    indent: usize,
    /// What can be read here, and what can be changed.
    names: Vec<String>,
    changing: Vec<String>,
    count: usize,
    in_loop: bool,
    /// What a `return` gives here: a number, or an Option of one.
    gives_option: bool,
}

impl Writer<'_> {
    fn line(&mut self, text: &str) {
        writeln!(self.text, "{:1$}{text}", "", self.indent * 2).unwrap();
    }
    fn fresh(&mut self, start: &str) -> String {
        self.count += 1;
        format!("{start}{}", self.count)
    }

    fn literal(&mut self) -> String {
        let (_, least, most) = self.of;

        let n = match self.rng.below(5) {
            0 => most - self.rng.below(8) as i64,
            1 => least + self.rng.below(8) as i64,
            2 => self.rng.below(120) as i64,
            _ => self.rng.below(5) as i64,
        };

        if n < 0 {
            format!("({n})")
        } else {
            n.to_string()
        }
    }
    fn number(&mut self, depth: usize) -> String {
        match self.rng.below(if depth == 0 { 4 } else { 9 }) {
            0 => self.literal(),
            1..=3 => self.rng.pick(&self.names).clone(),
            4 => {
                let (name, other) = (self.rng.pick(&self.names).clone(), self.number(depth - 1));
                format!("({name}.{} {other})", self.rng.pick(&["min", "max"]))
            }
            5 => format!("({} {} {})", self.number(depth - 1), self.rng.pick(&["/", "%"]), 1 + self.rng.below(100)),
            _ => {
                let (a, b) = (self.number(depth - 1), self.number(depth - 1));
                format!("({a} {} {b})", self.rng.pick(&["+", "-", "+%", "-%", "*%"]))
            }
        }
    }
    /// A number with a name in it, which says of which type it is.
    fn typed_number(&mut self, depth: usize) -> String {
        let name = self.rng.pick(&self.names).clone();

        match self.rng.below(2) {
            0 if depth > 0 => {
                format!("({name} {} {})", self.rng.pick(&["+", "-", "*", "+%", "-%"]), self.number(depth - 1))
            }
            _ => name,
        }
    }
    fn test(&mut self, depth: usize) -> String {
        if depth > 0 && self.rng.below(3) == 0 {
            let (a, b) = (self.test(depth - 1), self.test(depth - 1));
            return match self.rng.below(3) {
                0 => format!("({a} && {b})"),
                1 => format!("({a} || {b})"),
                _ => format!("!({a})"),
            };
        }

        // Most compare a name with a literal, which says the most.
        let is_plain = self.rng.below(4) > 0;

        let (a, b) = match is_plain {
            true => (self.typed_number(0), self.literal()),
            false => (self.typed_number(depth), self.number(0)),
        };

        format!("{a} {} {b}", self.rng.pick(&["<", "<=", ">", ">=", "==", "!="]))
    }
    /// A number of which `ranges.rs` knows a lot.
    fn known_number(&mut self) -> String {
        let (name, most) = (self.typed_number(0), 1 + self.rng.below(120));

        match self.rng.below(3) {
            0 => self.literal(),
            1 => format!("({name} % {most})"),
            _ => format!("({name}.min {most})"),
        }
    }
    fn result(&mut self) -> String {
        let n = self.number(1);

        if self.gives_option {
            format!("(Some {n})")
        } else {
            n
        }
    }

    /// A block, whose names end with it. `ends` writes its last line.
    fn block(&mut self, depth: usize, ends: impl FnOnce(&mut Self)) {
        let (names, changing) = (self.names.len(), self.changing.len());
        self.indent += 1;

        for _ in 0..1 + self.rng.below(2) {
            self.statement(depth);
        }

        ends(self);
        self.indent -= 1;
        self.names.truncate(names);
        self.changing.truncate(changing);
    }
    fn body(&mut self, depth: usize) {
        let outside = std::mem::replace(&mut self.in_loop, true);
        self.block(depth, |_| {});
        self.in_loop = outside;
    }

    /// `n |> fun k -> …`: a `return` in it leaves only this. With a `try` in it,
    /// it gives an Option.
    fn called_at_once(&mut self, depth: usize, name: &str) {
        let (of, given, k) = (self.of.0, self.number(1), self.fresh("k"));
        let outside = (std::mem::take(&mut self.in_loop), self.gives_option);
        self.gives_option = self.rng.below(3) == 0;
        let result = if self.gives_option { format!("{name}_maybe") } else { format!("{name}: {of}") };
        self.line(&format!("let {result} = {given} |> fun ({k}: {of}) ->"));
        self.names.push(k);
        self.block(depth, |w| {
            if w.gives_option {
                let (got, given) = (w.fresh("n"), w.number(0));
                w.line(&format!("let {got} = try small_{of} {given}"));
                w.names.push(got);
                w.statement(0);
            }

            let result = w.result();
            w.line(&result);
        });
        self.names.pop();

        if self.gives_option {
            let other = self.literal();
            self.line(&format!("let {name}: {of} = {name}_maybe.unwrap_or {other}"));
        }

        (self.in_loop, self.gives_option) = outside;
    }

    /// A `match` whose first guard may change something, though it only runs
    /// when its pattern matches.
    fn choice(&mut self, depth: usize) {
        let (on, first) = (self.typed_number(1), self.rng.below(5));
        self.line(&format!("match {on} with"));
        self.indent += 1;
        let (k, changed) = (self.fresh("k"), self.rng.pick(&self.changing).clone());
        let (value, test) = (self.number(0), self.number(0));
        self.line(&format!("| {first} when ({value} |> fun ({k}: {}) ->", self.of.0));
        let value = self.number(0);
        self.line(&format!("    {changed} = {value}"));
        self.line(&format!("    {k} > {test}) ->"));
        self.block(depth, |_| {});
        let (n, test) = (self.fresh("n"), self.literal());
        self.line(&format!("| {n} when {n} > {test} ->"));
        self.names.push(n);
        self.block(depth, |_| {});
        self.names.pop();
        self.line("| _ ->");
        self.block(depth, |_| {});
        self.indent -= 1;
    }

    /// `a - b` where a test compared them, unless something changes one of them first.
    fn difference(&mut self, depth: usize) {
        let (a, b) = (self.rng.pick(&self.names).clone(), self.rng.pick(&self.names).clone());
        let (name, less) = (self.fresh("x"), self.rng.below(2));
        let (test, word) = *self.rng.pick(&[(">=", "if"), (">", "if"), (">", "if"), (">=", "while"), ("!=", "if")]);
        self.line(&format!("{word} {a} {test} {b} {}", if word == "if" { "then" } else { "" }).trim_end().to_string());
        // A `continue` would run the `while` for ever, since it ends with its last line.
        let outside = std::mem::take(&mut self.in_loop);
        self.block(depth, |w| {
            w.line(&format!("let {name} = {a} - {b} - {less}"));
            w.names.push(name);
            let result = w.result();
            w.line(&if word == "if" { "()".to_string() } else { format!("return {result}") });
        });
        self.in_loop = outside;
    }

    /// `row[2]` where a test looked at its length, unless something changes it first.
    fn item(&mut self, depth: usize) {
        let (name, at) = (self.fresh("x"), self.rng.below(3));
        let count = at + usize::from(self.rng.below(6) > 0);

        match self.rng.below(5) {
            0 => self.line(&format!("if row.len > {} then", count.max(1) - 1)),
            1 => self.line(&format!("if row.len >= {count} then")),
            2 => self.line(&format!("if !(row.len < {count} || row.is_empty) then")),
            3 => self.line(&format!("for _ in {}..row.len", count.max(1) - 1)),
            _ => {
                self.line("match row with");
                self.line(&format!("  | [{}..] ->", "_, ".repeat(count.max(1))));
            }
        }

        let is_match = self.text.ends_with("->\n");
        self.indent += usize::from(is_match);
        self.block(depth, |w| {
            w.line(&format!("let {name} = row[{at}]"));
            w.names.push(name);
            w.statement(0);
        });

        if is_match {
            self.line("| _ -> ()");
        }

        self.indent -= usize::from(is_match);
    }

    fn change_row(&mut self) {
        let value = self.number(0);

        match self.rng.below(4) {
            0 => self.line("_ = row.pop"),
            1 => self.line("row.truncate 1"),
            _ => self.line(&format!("row.push {value}")),
        }
    }

    fn statement(&mut self, depth: usize) {
        match self.rng.below(12) {
            0 if depth > 0 => return self.difference(depth - 1),
            1 if depth > 0 => return self.item(depth - 1),
            2 => return self.change_row(),
            _ => {}
        }

        let kind = self.rng.below(if depth == 0 { 9 } else { 18 });

        match kind {
            0 | 1 => {
                let (name, value) = (self.fresh("x"), self.number(2));
                self.line(&format!("let {name}: {} = {value}", self.of.0));
                self.names.push(name);
            }
            2..=5 => {
                let name = self.rng.pick(&self.changing).clone();
                let value = if self.rng.below(2) == 0 { self.number(1) } else { self.known_number() };
                let op = *self.rng.pick(&["=", "=", "=", "+=", "-="]);
                self.line(&format!("{name} {op} {value}"));
            }
            6 | 7 => {
                let (value, test) = (self.result(), self.test(1));
                self.line(&format!("return {value} if {test}"));
            }
            8 if self.in_loop => {
                let (jump, test) = (*self.rng.pick(&["break", "continue"]), self.test(1));
                self.line(&format!("{jump} if {test}"));
            }
            8..=10 => {
                let test = self.test(1);
                self.line(&format!("if {test} then"));
                self.block(depth.saturating_sub(1), |_| {});

                if self.rng.below(2) == 0 {
                    self.line("else");
                    self.block(depth.saturating_sub(1), |_| {});
                }
            }
            11 => {
                let (count, test) = (self.fresh("round"), self.test(1));
                self.line(&format!("let mut {count}: {} = 0", self.of.0));
                let most = 1 + self.rng.below(9);
                self.line(&format!("while {count} < {most} && {test}"));
                self.names.push(count.clone());
                self.indent += 1;
                self.line(&format!("{count} += 1"));
                self.indent -= 1;
                self.body(depth - 1);
            }
            12 | 13 => {
                let (i, start) = (self.fresh("i"), self.rng.below(4));
                let (end, dots) = (start + self.rng.below(9), *self.rng.pick(&["..", "..="]));
                let changes = self.rng.below(2) == 0;
                self.line(&format!("let {i}_from: {} = {start}", self.of.0));
                self.line(&format!("for {}{i} in {i}_from{dots}{end}", if changes { "mut " } else { "" }));
                self.names.push(i.clone());

                if changes {
                    self.changing.push(i);
                }

                self.body(depth - 1);
                self.names.pop();

                if changes {
                    self.changing.pop();
                }
            }
            14 => self.choice(depth - 1),
            _ => {
                let name = self.fresh("x");
                self.called_at_once(depth - 1, &name);
                self.names.push(name);
            }
        }
    }

    fn function(&mut self, name: &str) {
        let of = self.of.0;
        self.line(&format!("let {name} (a: {of}) (b: {of}) : {of} ="));
        self.names = vec!["a".into(), "b".into(), "v".into(), "w".into()];
        self.changing = vec!["v".into(), "w".into()];
        self.indent = 1;
        let start = self.literal();
        self.line("let mut v = a");
        self.line(&format!("let mut w: {of} = {start}"));
        self.line(&format!("let mut row: Vector<{of}> = [1, 2, 3]"));
        self.indent = 0;
        self.block(2, |w| {
            w.called_at_once(1, "last");
            w.names.push("last".into());
            let value = format!("({} +% {} +% {})", w.typed_number(1), w.typed_number(1), w.typed_number(1));
            w.line(&value);
            w.names.pop();
        });
        self.text.push('\n');
    }
}

/// A program that calls the function with this number.
fn program(seed: u64, count: usize) -> String {
    let mut rng = Rng::from_seed(seed);
    let (mut text, mut calls) = (String::new(), String::new());

    for (of, ..) in TYPES {
        writeln!(text, "let small_{of} (n: {of}) = if n > 100 then None else Some n\n").unwrap();
    }

    for i in 0..count {
        let of = TYPES[i % TYPES.len()];
        let mut w = Writer {
            rng: &mut rng,
            of,
            text: String::new(),
            indent: 0,
            names: vec![],
            changing: vec![],
            count: 0,
            in_loop: false,
            gives_option: false,
        };
        w.function(&format!("f{i}"));
        text.push_str(&w.text);
        let (last, of) = (if i + 1 == count { "_".to_string() } else { i.to_string() }, of.0);
        writeln!(calls, "    | {last} -> print (f{i} ({of}.truncate_from a) ({of}.truncate_from b))").unwrap();
    }

    text + "let main (which: u32) (a: i32) (b: i32) =\n  match which with\n" + &calls
}

#[test]
fn built_programs_stop_where_the_interpreter_stops() {
    let seed = setting("NOZOMI_NUMBERS_SEED").unwrap_or(1);
    let count = setting("NOZOMI_NUMBERS").map_or(FUNCTIONS, |n| n as usize);
    let source = program(seed, count);

    if std::env::var("NOZOMI_NUMBERS_SHOW").is_ok() {
        println!("{source}");
    }

    let Linked { file, sources, errors, .. } = link("main.nz", &source);
    assert!(errors.is_empty(), "{errors:?}");
    let (errors, facts) = check_file_facts(&file);
    let shown: Vec<String> = errors.iter().map(|e| format!("{}: {}", sources.place(&e.span), e.message)).collect();
    assert!(shown.is_empty(), "{}", shown.join("\n"));

    let work = for_test("test-numbers");
    let built = work.join("program");

    if let Err(e) = build("main.nz", &source, &work, &built, false) {
        let BuildError::Program(errors, sources) = e else { panic!("it doesn't build") };
        let shown = errors.iter().map(|e| format!("{}: {}", sources.place(&e.span), e.message));
        panic!("{}", shown.collect::<Vec<_>>().join("\n"));
    }

    let run = |args: &[String]| {
        let (code, said) = run_checked(&file, args.to_vec(), Output::Capture(String::new()), facts.clone());
        let Output::Capture(said) = said else { unreachable!() };
        code.map_or_else(
            |e| {
                let calls =
                    e.calls.iter().map(|(name, at, _)| format!("  in `{name}`, called at {}\n", sources.place(at)));
                format!("error: {}\n --> {}\n{}", e.msg, sources.place(&e.span), calls.collect::<String>())
            },
            |_| said,
        )
    };
    let (next, stopped) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let all = count * INPUTS.len();
    let check_some = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);

        if i >= all {
            break;
        }

        let (a, b) = INPUTS[i % INPUTS.len()];
        let args = [(i / INPUTS.len()).to_string(), a.to_string(), b.to_string()];
        let expected = run(&args);
        let out = run_new(Command::new(&built).args(&args)).unwrap();
        let got = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        assert_eq!(got, expected, "f{} {a} {b}, with seed {seed}", args[0]);
        stopped.fetch_add(expected.starts_with("error") as usize, Ordering::Relaxed);
    };
    std::thread::scope(|s| (0..4).for_each(|_| drop(s.spawn(check_some))));
    // Not much is compared if nearly all of them stop, or none.
    let stopped = stopped.into_inner();
    println!("{all} runs, {stopped} of them stop");
    assert!((all / 5..all * 4 / 5).contains(&stopped), "{stopped} of {all} runs stop");
}

/// Rust works out what a method is given before the place that it changes.
#[test]
fn an_argument_that_changes_a_place_leaves_its_check() {
    for change in ["rows[usize.from (place + 100)].push", "fill &mut rows[usize.from (place + 100)]"] {
        let source = format!(
            "let fill (row: &mut Vector<u8>) (x: u8) = row.push x\n
let main (n: u8) =
  let mut rows: Vector<Vector<u8>> = Vector.filled 256 []
  let mut place = n.min 100
  {change} (1 |> fun k ->
    place = 200
    k)
  fill (&mut rows[0]) place
  print rows[44].len"
        );
        let Ok(rust) = to_rust("main.nz", &source) else { panic!("it doesn't build: {source}") };
        assert!(rust.source.contains("nz::Num::add(place_"), "{source}");
    }
}
