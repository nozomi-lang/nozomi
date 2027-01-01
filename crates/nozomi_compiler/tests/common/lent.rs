//! Random functions that lend, keep, move and drop the same few values in any order, so
//! many of them are wrong. `check` has to find those before `rustc` or Miri does.

use super::Rng;
use std::fmt::Write as _;

const PRELUDE: &str = r#"struct Tag deriving Debug
  s: &String

struct Loud<T>
  v: T

struct Bag
  all: &mut Vector<&String>

struct Look
  f: () -> usize

let same (s: &String) : &String = s

let either (a: &String) (b: &String) : &String = if a.len > b.len then a else b

let put (all: &mut Vector<&String>) (s: &String) =
  all.push s

let swap_in (all: &mut Vector<&String>) (s: &String) : &String =
  replace (&mut all[0]) s

let longer (all: &mut Vector<String>) : &mut String =
  all.push "l"
  &mut all[0]

let head (all: &Vector<&String>) : &String = all[0]

let tell (f: () -> usize) = print (f ())

let twice (f: () -> ()) =
  f ()
  f ()

let each_of (all: &Vector<String>) (f: &String -> ()) =
  for s in all
    f s
"#;

const END: &str = r#"
impl<T: Debug> Drop for Loud<T>
  let drop &mut self = print "bye #{self.v:?}"
"#;

const WAITS: &str = r#"
struct Office
  desks: Vector<Channel<&String>>

let hand_in (o: &Office) (s: &String) =
  _ = o.desks[0].try_send s

let async say (s: &String) : usize =
  _ = await Time.sleep (millis 0)
  s.len

let async put_later (all: &mut Vector<&String>) (s: &String) =
  _ = await Time.sleep (millis 0)
  all.push s

let async grow (all: &mut Vector<String>) =
  _ = await Time.sleep (millis 0)
  all.push "g"

let async run (f: () -> async usize) : usize = await f ()

let async run_with (f: &String -> async ()) (s: &String) = await f s
"#;

pub fn prelude(waits: bool, has_end: bool) -> String {
    format!("{PRELUDE}{}{}", if has_end { END } else { "" }, if waits { WAITS } else { "" })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Text,
    Texts,
    Lent,
    LentTexts,
    MaybeLent,
    LentMap,
    Tag,
    Loud,
    Bag,
    MutText,
    MutTexts,
    Looks,
    Changes,
    Keeps,
    Stored,
    Channel,
    Office,
    SayWork,
    Work,
    SayAgain,
    WorkWith,
}

use Kind::*;

/// What a `&String` comes from, texts most often.
const LENDS: [Kind; 8] = [Text, Text, Texts, Lent, LentTexts, Tag, MutText, MaybeLent];

struct Gen<'r> {
    rng: &'r mut Rng,
    waits: bool,
    out: String,
    indent: usize,
    vars: Vec<(String, Kind)>,
    count: usize,
}

pub fn function(rng: &mut Rng, name: &str, waits: bool) -> String {
    let mut g = Gen { rng, waits, out: String::new(), indent: 1, vars: Vec::new(), count: 0 };
    writeln!(g.out, "let{} {name} (seed_n: i32) =", if waits { " async" } else { "" }).unwrap();
    g.new(Text);
    g.new(Texts);

    if g.rng.chance(1, 2) {
        g.new(LentTexts);
    }

    for _ in 0..2 + g.rng.below(5) {
        g.statement(2);
    }

    g.look();

    g.out.push_str("  print \"end:#{seed_n}\"\n\n");
    g.out
}

impl Gen<'_> {
    fn line(&mut self, s: &str) {
        writeln!(self.out, "{:1$}{s}", "", self.indent * 2).unwrap();
    }
    fn some(&mut self, kinds: &[Kind]) -> Option<(String, Kind)> {
        let all: Vec<_> = self.vars.iter().filter(|v| kinds.contains(&v.1)).cloned().collect();
        (!all.is_empty()).then(|| self.rng.pick(&all).clone())
    }
    /// A variable of this kind, made here if there is none.
    fn var(&mut self, kind: Kind) -> String {
        match self.some(&[kind]) {
            Some((name, _)) => name,
            None => self.new(kind),
        }
    }
    fn gone(&mut self, name: &str) {
        if self.rng.chance(9, 10) {
            self.vars.retain(|v| v.0 != name);
        }
    }

    /// A `&String` to something.
    fn lent(&mut self) -> String {
        loop {
            let Some((name, kind)) = self.some(&LENDS) else {
                return self.new(Lent);
            };
            let i = self.rng.below(2);
            let part = match kind {
                Text => format!("&{name}"),
                Texts => format!("&{name}[{i}]"),
                Lent => name,
                LentTexts => match self.rng.below(3) {
                    0 => format!("(head {name})"),
                    _ => format!("{name}[0]"),
                },
                Tag => format!("{name}.s"),
                MutText => format!("&*{name}"),
                _ => {
                    let other = self.var(Lent);
                    format!("({name}.unwrap_or {other})")
                }
            };
            return match self.rng.below(8) {
                0 => format!("(same {})", self.plain(part)),
                1 => {
                    let (a, b) = (self.plain(part), self.lent());
                    let b = self.plain(b);
                    format!("(either {a} {b})")
                }
                _ => part,
            };
        }
    }
    /// The same as an argument, which a call borrows by itself.
    fn plain(&mut self, part: String) -> String {
        match part.strip_prefix('&') {
            Some(rest) if !rest.starts_with('*') => rest.to_string(),
            Some(_) => format!("({part})"),
            None => part,
        }
    }
    fn argument(&mut self) -> String {
        let part = self.lent();
        self.plain(part)
    }

    fn new(&mut self, kind: Kind) -> String {
        self.count += 1;
        let n = self.count;
        let name = format!("{}{n}", &format!("{kind:?}").to_lowercase());

        match kind {
            Text => self.line(&format!("let mut {name} = \"t{n}\".upper")),
            Texts => self.line(&format!("let mut {name} = [\"v{n}\".upper, \"w\"]")),
            Lent => {
                let s = self.lent_or_text();
                self.line(&format!("let mut {name}: &String = {s}"));
            }
            LentTexts => {
                let s = self.lent_or_text();
                self.line(&format!("let mut {name}: Vector<&String> = [{s}]"));
            }
            MaybeLent => {
                let value = match (self.rng.below(3), self.some(&[LentTexts])) {
                    (0, Some((all, _))) => format!("{all}.first"),
                    _ => format!("Some {}", self.lent()),
                };
                self.line(&format!("let mut {name}: &String? = {value}"));
            }
            LentMap => {
                let s = self.argument();
                self.line(&format!("let mut {name}: Map<u32, &String> = Map.new"));
                self.line(&format!("_ = {name}.insert 1 {s}"));
            }
            Tag => {
                let s = self.lent();
                self.line(&format!("let mut {name} = Tag {{ s: {s} }}"));
            }
            Loud => match self.rng.below(3) {
                0 => {
                    let s = self.lent();
                    self.line(&format!("let mut {name} = Loud {{ v: [{s}] }}"));
                }
                1 => {
                    let s = self.lent();
                    self.line(&format!("let mut {name} = [Loud {{ v: {s} }}]"));
                }
                _ => {
                    let s = self.lent();
                    self.line(&format!("let mut {name} = Loud {{ v: Some {s} }}"));
                }
            },
            Bag => {
                let all = self.var(LentTexts);
                self.line(&format!("let mut {name} = Bag {{ all: &mut {all} }}"));
            }
            MutText => {
                let value = match self.rng.below(3) {
                    0 => format!("&mut {}", self.var(Text)),
                    1 => format!("longer &mut {}", self.var(Texts)),
                    _ => format!("&mut {}[0]", self.var(Texts)),
                };
                self.line(&format!("let {name}: &mut String = {value}"));
            }
            MutTexts => {
                let v = self.var(Texts);
                self.line(&format!("let {name}: &mut Vector<String> = &mut {v}"));
            }
            Looks => {
                let moves = if self.rng.chance(1, 4) { "move " } else { "" };
                let of = self.measured();
                self.line(&format!("let {name} = {moves}fun () -> {of}"));
            }
            Changes => {
                self.line(&format!("let {name} = fun () ->"));
                self.indent += 1;
                self.change();
                self.indent -= 1;
            }
            Keeps => {
                let all = self.var(LentTexts);
                self.line(&format!("let {name} = fun (s: &String) ->"));
                self.indent += 1;
                let value = if self.rng.chance(1, 4) { self.argument() } else { "s".into() };
                self.line(&format!("{all}.push {value}"));
                self.indent -= 1;
            }
            Stored => {
                let moves = if self.rng.chance(1, 4) { "move " } else { "" };
                let of = self.measured();
                self.line(&format!("let {name} = Look {{ f: {moves}fun () -> {of} }}"));
            }
            Channel => self.line(&format!("let {name}: Channel<&String> = Channel.new 4")),
            Office => {
                let ch = self.new(Channel);
                self.line(&format!("let {name} = Office {{ desks: [{ch}] }}"));
                self.vars.retain(|v| v.0 != ch);
            }
            SayWork => {
                let value = match (self.rng.below(3), self.some(&[SayAgain])) {
                    (0, Some((f, _))) => format!("{f} ()"),
                    (1, _) => "say \"own\".upper".into(),
                    _ => format!("say {}", self.argument()),
                };
                self.line(&format!("let {name} = {value}"));
            }
            Work => {
                let value = match self.rng.below(5) {
                    0 => format!("grow &mut {}", self.var(Texts)),
                    1 => {
                        let all = self.var(LentTexts);
                        format!("put_later &mut {all} \"own\".upper")
                    }
                    2 => {
                        let f = self.var(WorkWith);
                        self.work_with(&f)
                    }
                    _ => {
                        let (all, s) = (self.var(LentTexts), self.argument());
                        format!("put_later &mut {all} {s}")
                    }
                };
                self.line(&format!("let {name} = {value}"));
            }
            SayAgain => {
                let moves = if self.rng.chance(1, 3) { "move " } else { "" };
                let s = self.argument();
                self.line(&format!("let {name} = {moves}fun () -> say {s}"));
            }
            WorkWith => {
                let all = self.var(LentTexts);
                let ty = *self.rng.pick(&["&String", "&String", "String"]);
                self.line(&format!("let {name} = fun (s: {ty}) -> put_later &mut {all} s"));
            }
        }

        self.vars.push((name.clone(), kind));
        name
    }
    fn work_with(&mut self, f: &str) -> String {
        let is_own = self.out.contains(&format!("{f} = fun (s: String)"));
        let s = if is_own { "\"of\".upper".into() } else { self.argument() };
        format!("{f} {s}")
    }
    fn lent_or_text(&mut self) -> String {
        // What is taken out of a `MaybeLent` needs a `Lent` in turn, and so on without an end.
        let is_enough = |v: &(String, Kind)| LENDS.contains(&v.1) && v.1 != MaybeLent;

        if !self.vars.iter().any(is_enough) {
            "&\"x\"".into()
        } else {
            self.lent()
        }
    }

    /// A `usize` that looks at a variable.
    fn measured(&mut self) -> String {
        match self.some(&[Text, Texts, Lent, LentTexts, MutText, MutTexts, LentMap]) {
            Some((name, _)) => format!("{name}.len"),
            None => "0".into(),
        }
    }

    fn change(&mut self) {
        let all = [Text, Texts, LentTexts, LentTexts, Lent, MaybeLent, LentMap, Tag, Bag, MutText, MutTexts];
        let (name, kind) = self.some(&all).unwrap_or_else(|| (self.new(Text), Text));

        match kind {
            Text if self.rng.chance(1, 2) => self.line(&format!("{name} = \"new\".upper")),
            Text | MutText => self.line(&format!("{name}.push_str \"+\"")),
            Texts => match self.rng.below(5) {
                0 => self.line(&format!("{name} = [\"new\".upper, \"n\"]")),
                1 => self.line(&format!("{name}[0].push_str \"!\"")),
                2 => self.line(&format!("{name}[1..].reverse")),
                _ => self.line(&format!("{name}.push \"p\"")),
            },
            MutTexts => self.line(&format!("{name}.push \"m\"")),
            Lent => {
                let s = self.lent();
                self.line(&format!("{name} = {s}"));
            }
            MaybeLent => {
                let s = self.lent();
                self.line(&format!("{name} = Some {s}"));
            }
            LentMap => {
                let s = self.argument();
                self.line(&format!("_ = {name}.insert {} {s}", self.count));
            }
            Tag => {
                let s = self.lent();
                self.line(&format!("{name}.s = {s}"));
            }
            Bag => {
                let s = self.argument();
                self.line(&format!("{name}.all.push {s}"));
            }
            _ => {
                let s = self.argument();
                match self.rng.below(5) {
                    0 => self.line(&format!("put &mut {name} {s}")),
                    1 => self.line(&format!("_ = swap_in &mut {name} {s}")),
                    2 => {
                        let s = self.lent();
                        self.line(&format!("{name} = [{s}]"));
                    }
                    _ => self.line(&format!("{name}.push {s}")),
                }
            }
        }
    }

    fn look(&mut self) {
        let Some((name, kind)) = self.vars.last().cloned().filter(|_| self.rng.chance(1, 3)).or_else(|| {
            let all = self.vars.clone();
            (!all.is_empty()).then(|| self.rng.pick(&all).clone())
        }) else {
            return;
        };

        match kind {
            Text | Lent | MutText => self.line(&format!("print {name}")),
            Texts | LentTexts | MaybeLent | LentMap | Tag | MutTexts => {
                self.line(&format!("print \"#{{{name}:?}}\""));
            }
            Loud => self.line(&format!("drop {name}")),
            Bag => self.line(&format!("print {name}.all.len")),
            Looks if self.rng.chance(1, 2) => self.line(&format!("tell {name}")),
            Looks => self.line(&format!("print ({name} ())")),
            Changes if self.rng.chance(1, 2) => self.line(&format!("twice {name}")),
            Changes => self.line(&format!("{name} ()")),
            Keeps => {
                if self.rng.chance(1, 3) {
                    let v = self.var(Texts);
                    self.line(&format!("each_of {v} {name}"));
                } else {
                    let s = self.argument();
                    self.line(&format!("{name} {s}"));
                }
            }
            Stored => self.line(&format!("print (({name}.f) ())")),
            Channel if self.rng.chance(1, 2) => self.line(&format!("print \"#{{{name}.try_recv:?}}\"")),
            Channel => {
                let s = self.argument();
                self.line(&format!("_ = {name}.try_send {s}"));
            }
            Office if self.rng.chance(1, 2) => self.line(&format!("print \"#{{{name}.desks[0].try_recv:?}}\"")),
            Office => {
                let s = self.argument();
                self.line(&format!("hand_in {name} {s}"));
            }
            SayWork => {
                self.line(&format!("print (await {name})"));
                self.gone(&name);
            }
            Work => {
                self.line(&format!("await {name}"));
                self.gone(&name);
            }
            SayAgain if self.rng.chance(1, 2) => self.line(&format!("print (await run {name})")),
            SayAgain => self.line(&format!("print (await {name} ())")),
            WorkWith => {
                let work = self.work_with(&name);
                self.line(&format!("await {work}"));
            }
        }
    }

    /// Statements of their own, whose variables end with them.
    fn inside(&mut self, head: &str, depth: usize) {
        self.line(head);
        self.indent += 1;
        let before = self.vars.len();
        let names: Vec<String> = self.vars.iter().map(|v| v.0.clone()).collect();

        for _ in 0..1 + self.rng.below(3) {
            self.statement(depth - 1);
        }

        self.line("()");
        self.indent -= 1;
        self.vars.retain(|v| names.contains(&v.0));
        debug_assert!(self.vars.len() <= before);
    }

    fn statement(&mut self, depth: usize) {
        match self.rng.below(100) {
            0..40 => {
                let plain = [
                    Text, Texts, Lent, Lent, LentTexts, MaybeLent, LentMap, Tag, Loud, Bag, MutText, MutText, MutTexts,
                    Looks, Changes, Changes, Keeps, Keeps, Stored,
                ];
                let waits = [Channel, Office, SayWork, Work, Work, SayAgain, WorkWith];
                let kind = match self.waits && self.rng.chance(2, 5) {
                    true => *self.rng.pick(&waits),
                    false => *self.rng.pick(&plain),
                };
                self.new(kind);
            }
            40..62 => self.change(),
            62..80 => self.look(),
            80..85 => {
                let Some((name, _)) = self.some(&[Text, Texts, LentTexts, Tag, Loud, Bag, LentMap, Stored]) else {
                    return;
                };
                self.line(&format!("drop {name}"));
                self.gone(&name);
            }
            85..88 => {
                let Some((name, kind)) = self.some(&[Text, Texts, LentTexts, Tag, Bag, LentMap, Stored, Changes])
                else {
                    return;
                };
                self.count += 1;
                let to = format!("moved{}", self.count);
                self.line(&format!("let mut {to} = {name}"));
                self.gone(&name);
                self.vars.push((to, kind));
            }
            88..91 => {
                let v = self.var(Texts);
                self.line(&format!("match &{v} with"));
                self.line("  | [first, ..rest] ->");
                self.indent += 2;
                let all = self.var(LentTexts);
                let s = *self.rng.pick(&["first", "rest[0]"]);
                self.line(&format!("{all}.push {s}"));
                self.change();
                self.indent -= 2;
                self.line("  | _ -> ()");
            }
            _ if depth == 0 => self.change(),
            91..97 => self.inside("if seed_n == 3 then", depth),
            _ => self.inside("for _ in 0..2", depth),
        }
    }
}
