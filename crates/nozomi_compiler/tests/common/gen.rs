//! Shared type-directed Nozomi program generator and delta-debugging helpers,
//! used by both `random_programs.rs` and `crates/nozomi/tests/fuzz_tools.rs`.

#![allow(dead_code)]

use super::{chains, closures, ends, lent, options, own, plain, replaced, Rng};
use std::fmt::Write as _;
use std::time::{Duration, Instant};

pub const SYNC_PRELUDE: &str = r#"struct Pair deriving Clone, Debug, Eq
  a: i32
  b: String

struct Hold
  r: &mut i32
  tag: String

struct RefBox
  s: &String

struct Handler
  f: i32 -> i32

struct MutHandler
  f: i32 -> ()

enum Item deriving Clone, Debug, Eq
  | Num i32
  | Text String
  | Both i32 String
  | Empty

enum MutWrap
  | Mut (&mut i32)
  | Plain i32

trait Score
  val score : &self -> i32
  default val double_score : &self -> i32
  let double_score &self = self.score * 2

impl Score for Pair
  let score &self = self.a

impl Score for Item
  let score &self =
    match self with
      | .Num n -> n
      | .Text s -> i32.truncate_from s.len
      | .Both n _ -> n
      | .Empty -> 0

let id_val<T> (x: T) : T = x

let pick_ref<T> (flag: bool) (a: &T) (b: &T) : &T = if flag then a else b

let apply_fn<T> (f: T -> T) (x: T) : T = f x

let total_score<T: Score> (x: &T) : i32 = x.double_score

let first_str (xs: &Vector<String>) (fb: &String) : &String =
  match xs.first with
    | Some s -> s
    | None -> fb

let maybe_div (a: i32) (b: i32) : Result<i32, String> =
  fail "zero" if b == 0
  Ok (a / b)

let parse_opt (s: &String) : i32? = s.parse.ok
"#;

pub const ASYNC_PRELUDE: &str = r#"let bump_ref (x: &mut i32) (d: i32) : &mut i32 =
  x += d
  &mut x

struct Loud
  name: String

impl Drop for Loud
  let drop &mut self = print "drop:#{self.name}"

struct AsyncBox
  f: () -> async String

enum AsyncWrap
  | F (() -> async String)
  | Plain String

let async read_s (s: &String) : String = s.clone

let async add_async (a: i32) (b: i32) : i32 = a + b

let async noop_async (a: i32) =
  _ = a +% 1

let async send_one (ch: &Channel<i32>) (v: i32) =
  _ = await ch.send v
  ch.close
"#;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Runs in both the interpreter and the built binary (`changes_copy == false`).
    InterpSync,
    /// Uses `&mut` inside values and returned `&mut` (native build).
    MutBorrows,
    /// Uses `async`/`await`, `Task.scope`, `Channel`, and `Drop` (native build).
    AsyncDrop,
}

#[derive(Clone, PartialEq, Eq)]
enum VTy {
    I32,
    Str,
    Bool,
    Pair,
    VecI32,
    MapI32,
    OptI32,
}

struct Var {
    name: String,
    ty: VTy,
    mutable: bool,
}

struct Gen<'r> {
    rng: &'r mut Rng,
    mode: Mode,
    out: String,
    indent: usize,
    vars: Vec<Var>,
    counter: usize,
    in_loop: bool,
}

impl Gen<'_> {
    fn line(&mut self, s: &str) {
        writeln!(self.out, "{:1$}{s}", "", self.indent * 2).unwrap();
    }

    fn fresh(&mut self, prefix: &str) -> String {
        self.counter += 1;
        format!("{prefix}{}", self.counter)
    }

    fn pick_var(&mut self, ty: VTy, want_mut: bool) -> Option<String> {
        let matches: Vec<String> =
            self.vars.iter().filter(|v| v.ty == ty && (!want_mut || v.mutable)).map(|v| v.name.clone()).collect();
        if matches.is_empty() {
            None
        } else {
            Some(self.rng.pick(&matches).clone())
        }
    }

    fn i32_lit(&mut self) -> String {
        let v = *self.rng.pick(&[-10, -1, 0, 1, 2, 3, 5, 7, 12, 42]);
        if v < 0 {
            format!("({v}i32)")
        } else {
            format!("{v}i32")
        }
    }

    fn str_lit(&mut self) -> String {
        let s = *self.rng.pick(&["\"a\"", "\"hi\"", "\"café\"", "\"日本語\"", "\"12\"", "\"x,y\"", "\"\""]);
        s.to_string()
    }

    fn expr_i32(&mut self, depth: usize) -> String {
        if depth > 0 && self.rng.chance(1, 3) {
            let a = self.expr_i32(depth - 1);
            let b = self.expr_i32(depth - 1);
            let op = *self.rng.pick(&["+", "-", "+%", "-%", "*%"]);
            return format!("({a} {op} {b})");
        }
        if let Some(v) = self.pick_var(VTy::I32, false) {
            if self.rng.chance(2, 3) {
                return v;
            }
        }
        self.i32_lit()
    }

    fn expr_str(&mut self) -> String {
        if let Some(v) = self.pick_var(VTy::Str, false) {
            if self.rng.chance(2, 3) {
                return format!("{v}.clone");
            }
        }
        self.str_lit()
    }

    fn expr_bool(&mut self) -> String {
        match self.rng.below(4) {
            0 => "true".into(),
            1 => "false".into(),
            2 => {
                let a = self.expr_i32(0);
                let b = self.expr_i32(0);
                let op = *self.rng.pick(&["==", "!=", "<", "<=", ">", ">="]);
                format!("({a} {op} {b})")
            }
            _ => self.pick_var(VTy::Bool, false).unwrap_or_else(|| "true".into()),
        }
    }

    fn expr_item(&mut self) -> String {
        match self.rng.below(4) {
            0 => format!("Item.Num {}", self.expr_i32(0)),
            1 => format!("Item.Text {}", self.expr_str()),
            2 => format!("Item.Both {} {}", self.expr_i32(0), self.expr_str()),
            _ => "Item.Empty".into(),
        }
    }

    fn stmt_stored_closure(&mut self) {
        let a = self.pick_var(VTy::I32, true).unwrap_or_else(|| {
            let n = self.fresh("ca");
            self.line(&format!("let mut {n}: i32 = 1"));
            self.vars.push(Var { name: n.clone(), ty: VTy::I32, mutable: true });
            n
        });
        let b = self.fresh("cb");
        self.line(&format!("let mut {b}: i32 = 2"));
        let flag = self.expr_bool();

        match self.rng.below(9) {
            0 => {
                let f = self.fresh("f");
                let annotate = self.rng.chance(1, 2);
                if annotate {
                    self.line(&format!("let mut {f}: i32 -> () ="));
                } else {
                    self.line(&format!("let mut {f} ="));
                }
                self.indent += 1;
                self.line(&format!("if {flag} then"));
                self.indent += 1;
                self.line("fun (arg: i32) ->");
                self.indent += 1;
                self.line(&format!("{a} += arg"));
                self.indent -= 2;
                self.line("else");
                self.indent += 1;
                self.line("fun (arg: i32) ->");
                self.indent += 1;
                self.line(&format!("{b} += arg"));
                self.indent -= 3;
                let arg = self.i32_lit();
                self.line(&format!("{f} {arg}"));
                self.line(&format!("drop {f}"));
                self.line(&format!("print \"#{{{a}}} #{{{b}}}\""));
            }
            1 => {
                let h = self.fresh("h");
                let k = self.expr_i32(0);
                let use_move = self.rng.chance(1, 2);
                let mv = if use_move { "move " } else { "" };
                self.line(&format!("let {h} = Handler {{ f: {mv}fun x -> x +% {k} }}"));
                let arg = self.i32_lit();
                self.line(&format!("print ({h}.f {arg})"));
            }
            2 => {
                let h = self.fresh("mh");
                self.line(&format!("let mut {h} = MutHandler {{ f: fun arg ->"));
                self.indent += 1;
                self.line(&format!("{b} += arg"));
                self.indent -= 1;
                self.line("}");
                self.line(&format!("{h}.f 3"));
                self.line(&format!("drop {h}"));
                self.line(&format!("print {b}"));
            }
            3 => {
                let fs = self.fresh("fs");
                let k = self.expr_i32(0);
                self.line(&format!("let {fs}: Vector<i32 -> i32> = [fun x -> x +% 1, move fun x -> x *% 2 +% {k}]"));
                self.line(&format!("let mut acc_{fs}: i32 = 0"));
                self.line(&format!("for g in {fs}"));
                self.indent += 1;
                self.line(&format!("acc_{fs} = acc_{fs} +% (g 4)"));
                self.indent -= 1;
                self.line(&format!("print acc_{fs}"));
            }
            4 => {
                let mp = self.fresh("fm");
                self.line(&format!("let mut {mp}: Map<String, i32 -> i32> = Map.new"));
                self.line(&format!("{mp}.insert \"inc\" (fun x -> x +% 1)"));
                self.line(&format!("{mp}.insert \"dbl\" (fun x -> x *% 2)"));
                self.line(&format!("if let Some g = {mp}.get \"dbl\" then print (g 5)"));
            }
            5 => {
                let s = self.expr_str();
                let g = self.fresh("g");
                self.line(&format!("let {g}: &String -> usize = move fun p -> {s}.len + p.len"));
                self.line(&format!("print ({g} \"ok\")"));
                let v = self.expr_i32(0);
                self.line(&format!("print (apply_fn (fun arg -> arg +% 3) {v})"));
            }
            6 => {
                let mk = self.fresh("mk");
                let k = self.expr_i32(0);
                let v = self.expr_i32(0);
                self.line(&format!("let {mk} = fun (c: i32) -> move fun (y: i32) -> y +% c"));
                self.line(&format!("let {mk}_f = {mk} {k}"));
                self.line(&format!("print ({mk}_f {v})"));
            }
            7 => {
                let opt = self.fresh("ofn");
                let k = self.expr_i32(0);
                self.line(&format!("let {opt}: (i32 -> i32)? = if {flag} then Some (fun y -> y +% {k}) else None"));
                self.line(&format!("if let Some g = {opt} then print (g 5i32)"));
            }
            _ => {
                let f = self.fresh("mf");
                let sel = self.expr_i32(0);
                self.line(&format!("let {f}: i32 -> i32 ="));
                self.indent += 1;
                self.line(&format!("match {sel} with"));
                self.indent += 1;
                self.line(&format!("| 0 | 1 -> fun y -> y +% {a}"));
                self.line(&format!("| _ -> fun y -> y *% 2 +% {b}"));
                self.indent -= 2;
                self.line(&format!("print ({f} 4i32)"));
            }
        }
    }

    fn stmt_borrows_in_values(&mut self) {
        let n = self.fresh("bn");
        let init_n = self.i32_lit();
        self.line(&format!("let mut {n}: i32 = {init_n}"));
        let s = self.fresh("bs");
        let init_s = self.str_lit();
        self.line(&format!("let mut {s} = {init_s}"));

        let choice = if self.mode == Mode::InterpSync { 4 + self.rng.below(3) } else { self.rng.below(8) };

        match choice {
            0 => {
                let h = self.fresh("hold");
                self.line(&format!("let {h} = Hold {{ r: &mut {n}, tag: {s}.clone }}"));
                self.line(&format!("{h}.r += 5"));
                self.line(&format!("print \"#{{{h}.tag}}:#{{{n}}}\""));
            }
            1 => {
                let w = self.fresh("mw");
                let flag = self.expr_bool();
                self.line(&format!("let mut {w} = if {flag} then MutWrap.Mut &mut {n} else MutWrap.Plain 9"));
                self.line(&format!("match &mut {w} with"));
                self.indent += 1;
                self.line("| .Mut r -> r += 4");
                self.line("| .Plain k -> k += 1");
                self.indent -= 1;
                self.line(&format!("print {n}"));
            }
            2 => {
                let t = self.fresh("tp");
                self.line(&format!("let {t} = (&mut {n}, \"t\")"));
                self.line(&format!("{t}.0 += 7"));
                self.line(&format!("print \"#{{{t}.1}}:#{{{n}}}\""));
            }
            3 => {
                if self.mode == Mode::AsyncDrop {
                    let r = self.fresh("rm");
                    self.line(&format!("let mut {r} = bump_ref (&mut {n}) 3i32"));
                    self.line(&format!("{r} += 2i32"));
                    self.line(&format!("print {n}"));
                } else {
                    let vs = self.fresh("vstr");
                    self.line(&format!("let {vs} = [{s}.clone, \"z\"]"));
                    self.line(&format!("print (first_str {vs} \"fb\")"));
                }
            }
            4 => {
                let s2 = self.fresh("bs2");
                let lit2 = self.str_lit();
                self.line(&format!("let {s2} = {lit2}"));
                let rb = self.fresh("rb");
                let flag = self.expr_bool();
                self.line(&format!("let {rb} = RefBox {{ s: pick_ref {flag} {s} {s2} }}"));
                let vs = self.fresh("vs");
                self.line(&format!("let {vs}: Vector<&String> = [&{s}, {rb}.s]"));
                self.line(&format!("print \"#{{{vs}:?}}\""));
            }
            5 => {
                let old = self.fresh("old");
                self.line(&format!("let {old} = replace (&mut {s}) \"swapped\""));
                let opt = self.fresh("opt");
                self.line(&format!("let mut {opt}: String? = Some {old}"));
                self.line(&format!("print \"#{{{opt}.take:?}} #{{{s}}}\""));
            }
            6 => {
                let s2 = self.fresh("bm2");
                let lit2 = self.str_lit();
                self.line(&format!("let {s2} = {lit2}"));
                let mb = self.fresh("mb");
                self.line(&format!("let mut {mb}: Map<String, &String> = Map.new"));
                self.line(&format!("{mb}.insert \"a\" &{s}"));
                self.line(&format!("{mb}.insert \"b\" &{s2}"));
                self.line(&format!("print \"#{{{mb}.get \"a\":?}} #{{{mb}.len}}\""));
            }
            _ => {
                let n2 = self.fresh("bn2");
                self.line(&format!("let mut {n2}: i32 = 10i32"));
                let rv = self.fresh("rv");
                self.line(&format!("let mut {rv} = [&mut {n}, &mut {n2}]"));
                self.line(&format!("for mut e in {rv}"));
                self.indent += 1;
                self.line("e += 1i32");
                self.indent -= 1;
                self.line(&format!("print \"#{{{n}}} #{{{n2}}}\""));
            }
        }
    }

    fn stmt_async_or_drop(&mut self) {
        match self.rng.below(8) {
            0 => {
                let a = self.expr_i32(0);
                let b = self.expr_i32(0);
                let r = self.fresh("jr");
                self.line(&format!("let ({r}a, {r}b) = await join (add_async {a} {b}) (add_async {b} 1)"));
                self.line(&format!("print \"#{{{r}a}} #{{{r}b}}\""));
            }
            1 => {
                let s = self.fresh("as_s");
                self.line(&format!("let {s} = \"A\".repeat 32"));
                let fut = self.fresh("fut");
                match self.rng.below(3) {
                    0 => {
                        let fs = self.fresh("afs");
                        self.line(&format!("let {fs}: Vector<() -> async String> = [move fun () -> read_s {s}]"));
                        self.line(&format!("let {fut} = {fs}[0] ()"));
                        self.line(&format!("print (await {fut}).len"));
                    }
                    1 => {
                        let bx = self.fresh("abx");
                        self.line(&format!("let {bx} = AsyncBox {{ f: move fun () -> read_s {s} }}"));
                        self.line(&format!("let {fut} = {bx}.f ()"));
                        self.line(&format!("print (await {fut}).len"));
                    }
                    _ => {
                        let aw = self.fresh("aw");
                        self.line(&format!("let {aw} = AsyncWrap.F (move fun () -> read_s {s})"));
                        self.line(&format!("let {fut} ="));
                        self.indent += 1;
                        self.line(&format!("match {aw} with"));
                        self.indent += 1;
                        self.line("| .F g -> g ()");
                        self.line("| .Plain p -> read_s p");
                        self.indent -= 2;
                        self.line(&format!("print (await {fut}).len"));
                    }
                }
            }
            2 => {
                let m = self.fresh("mx");
                let s = self.fresh("ts");
                let lit = self.str_lit();
                self.line(&format!("let {s} = {lit}"));
                self.line(&format!("let {m}: Mutex<i32> = Mutex.new 0"));
                self.line("await Task.scope fun tasks ->");
                self.indent += 1;
                self.line("tasks.spawn (noop_async 1i32)");
                self.line(&format!("let mut g = {m}.lock"));
                self.line(&format!("g.value += i32.truncate_from {s}.len"));
                self.indent -= 1;
                self.line(&format!("print {m}.lock.value"));
            }
            3 => {
                let ch = self.fresh("ch");
                let v = self.expr_i32(0);
                self.line(&format!("let {ch} = Channel.new 2"));
                self.line(&format!("let (_, res_{ch}) = await join (send_one {ch} {v}) {ch}.recv"));
                self.line(&format!("print \"#{{res_{ch}:?}}\""));
            }
            4 => {
                let d1 = self.fresh("d");
                self.line(&format!("let mut {d1} = Loud {{ name: \"1\" }}"));
                self.line(&format!("let {d1}_2 = Loud {{ name: \"2\" }}"));
                self.line(&format!("_ = replace (&mut {d1}) (Loud {{ name: \"3\" }})"));
                self.line(&format!("print {d1}_2.name"));
            }
            5 => {
                let d = self.fresh("dl");
                self.line("for i in 0i32..3");
                self.indent += 1;
                self.line(&format!("let {d} = Loud {{ name: \"#{{i}}\" }}"));
                self.line(&format!("print {d}.name"));
                self.line("break if i == 1");
                self.indent -= 1;
            }
            6 => {
                let ch = self.fresh("sch");
                let v = self.expr_i32(0);
                self.line(&format!("let {ch} = Channel.new 2"));
                self.line(&format!("_ = await {ch}.send {v}"));
                self.line(&format!("{ch}.close"));
                self.line("select");
                self.indent += 1;
                self.line(&format!("| Ok n <- {ch}.recv when n > 0 -> print \"pos:#{{n}}\""));
                self.line(&format!("| Ok n <- {ch}.recv -> print \"nonpos:#{{n}}\""));
                self.line(&format!("| Err _ <- {ch}.recv -> print \"closed\""));
                self.indent -= 1;
            }
            _ => {
                let acc = self.fresh("pa");
                self.line(&format!("let {acc}: Atomic<i32> = Atomic.new 0i32"));
                self.line("par for i in 0i32..8");
                self.indent += 1;
                self.line(&format!("_ = {acc}.fetch_add i .Relaxed"));
                self.indent -= 1;
                let pv = self.fresh("pv");
                self.line(&format!("let mut {pv}: Vector<i32> = [1, 2, 3]"));
                self.line(&format!("par for mut e in {pv}"));
                self.indent += 1;
                self.line("e = e *% 2");
                self.indent -= 1;
                self.line(&format!("print \"#{{{acc}.load .Relaxed}} #{{{pv}:?}}\""));
            }
        }
    }

    fn stmt_general(&mut self, depth: usize) {
        match self.rng.below(11) {
            0 => {
                let it = self.expr_item();
                let res = self.fresh("mr");
                self.line(&format!("let {res} ="));
                self.indent += 1;
                self.line(&format!("match {it} with"));
                self.indent += 1;
                self.line("| .Num n when n > 0 -> n +% 10");
                self.line("| .Num (-10..=0) -> -1");
                self.line("| .Num n -> n");
                self.line("| .Text s when !s.is_empty -> i32.truncate_from s.len");
                self.line("| .Both n s -> n +% i32.truncate_from s.len");
                self.line("| _ -> 0");
                self.indent -= 2;
                self.line(&format!("print {res}"));
                self.vars.push(Var { name: res, ty: VTy::I32, mutable: false });
            }
            1 => {
                let i = self.fresh("i");
                let acc = self.fresh("acc");
                self.line(&format!("let mut {acc}: i32 = 0"));
                self.line(&format!("for {i} in 0i32..6"));
                let was_loop = std::mem::replace(&mut self.in_loop, true);
                self.indent += 1;
                self.line(&format!("continue if {i} == 2"));
                self.line(&format!("break if {i} > 4"));
                self.line(&format!("{acc} = {acc} +% {i}"));
                if depth > 0 && self.rng.chance(1, 2) {
                    self.stmt(depth - 1);
                }
                self.indent -= 1;
                self.in_loop = was_loop;
                self.line(&format!("print {acc}"));
                self.vars.push(Var { name: acc, ty: VTy::I32, mutable: true });
            }
            2 => {
                let a = self.expr_i32(0);
                let b = self.expr_i32(0);
                let r = self.fresh("tr");
                self.line(&format!("let {r}: Result<i32, String> = {a} |> fun x ->"));
                self.indent += 1;
                self.line(&format!("let q = try maybe_div x {b}"));
                self.line("Ok (q +% 1)");
                self.indent -= 1;
                self.line(&format!("print \"#{{{r}:?}}\""));
            }
            3 => {
                let v = self.fresh("vec");
                let x = self.expr_i32(0);
                self.line(&format!("let mut {v}: Vector<i32> = [{x}, 2, -1, 5]"));
                self.line(&format!("for mut e in {v}"));
                self.indent += 1;
                self.line("e = e +% 1");
                self.indent -= 1;
                self.line(&format!("let sum_{v} = {v}.filter (_ > 0) |> .map (_ *% 2) |> .fold 0 (+%)"));
                self.line(&format!("print \"#{{{v}.sorted:?}} #{{sum_{v}}}\""));
                self.vars.push(Var { name: v, ty: VTy::VecI32, mutable: true });
            }
            4 => {
                let m = self.fresh("mp");
                let k = self.str_lit();
                self.line(&format!("let mut {m}: Map<String, i32> = Map.new"));
                self.line(&format!("{m}[{k}] += 3"));
                self.line(&format!("if let Some v = {m}.get_mut {k} then v += 2"));
                self.line(&format!("print \"#{{{m}.get {k}:?}} #{{{m}.len}}\""));
                self.vars.push(Var { name: m, ty: VTy::MapI32, mutable: true });
            }
            5 => {
                let n = self.expr_i32(0);
                let u = self.fresh("u");
                self.line(&format!("let {u}: u8 = u8.truncate_from {n}"));
                self.line(&format!("let {u}64: i64 = i64.from {n}"));
                self.line(&format!("let {u}f: f64 = f64.from {n} + 0.5"));
                self.line(&format!("print \"#{{{u} <<% 1}} #{{{u}64 +% 10}} #{{{u}f:.1}}\""));
            }
            6 => {
                let s = self.fresh("tx");
                let lit = self.str_lit();
                self.line(&format!("let {s} = {lit}"));
                self.line(&format!("print \"#{{{s}.len}} #{{{s}.chars.count}} #{{{s}.upper}} #{{{s}.trim}}\""));
                self.vars.push(Var { name: s, ty: VTy::Str, mutable: false });
            }
            7 => {
                let p = self.fresh("pr");
                let it = self.expr_item();
                let pa = self.expr_i32(0);
                let pb = self.expr_str();
                self.line(&format!("let {p} = Pair {{ a: {pa}, b: {pb} }}"));
                self.line(&format!("print \"#{{total_score {p}}} #{{total_score ({it})}} #{{id_val {p}.a}}\""));
                self.vars.push(Var { name: p, ty: VTy::Pair, mutable: false });
            }
            8 => {
                let s = self.expr_str();
                let o = self.fresh("op");
                self.line(&format!("let {o} = parse_opt {s}"));
                self.line(&format!("print \"#{{{o}.unwrap_or 99}}\""));
                self.vars.push(Var { name: o, ty: VTy::OptI32, mutable: false });
            }
            9 => {
                let cv = self.fresh("cv");
                self.line(&format!("let {cv}: Vector<i32> = [1, 2, 3, 2, 1]"));
                self.line(&format!("let {cv}_fm = {cv}.flat_map (fun k -> [k, k +% 1]) |> .take 4"));
                self.line(&format!("let {cv}_t = {cv}.to_set"));
                self.line(&format!("print \"#{{{cv}_fm:?}} #{{{cv}_t.contains 2}}\""));
            }
            _ => {
                let st = self.fresh("st");
                self.line(&format!("let {st} = Set.from [\"a\", \"b\"] |> .union (Set.from [\"b\", \"c\"])"));
                let sp = self.fresh("sp");
                self.line(&format!("let {sp} = \"a,b,c\".split \",\" |> .reversed"));
                self.line(&format!("print \"#{{{st}.len}} #{{{sp}:?}}\""));
            }
        }
    }

    fn stmt(&mut self, depth: usize) {
        let roll = self.rng.below(100);
        match self.mode {
            Mode::InterpSync => {
                if roll < 40 {
                    self.stmt_stored_closure();
                } else if roll < 65 {
                    self.stmt_borrows_in_values();
                } else {
                    self.stmt_general(depth);
                }
            }
            Mode::MutBorrows => {
                if roll < 35 {
                    self.stmt_stored_closure();
                } else if roll < 80 {
                    self.stmt_borrows_in_values();
                } else {
                    self.stmt_general(depth);
                }
            }
            Mode::AsyncDrop => {
                if roll < 45 {
                    self.stmt_async_or_drop();
                } else if roll < 75 {
                    self.stmt_stored_closure();
                } else if roll < 90 {
                    self.stmt_borrows_in_values();
                } else {
                    self.stmt_general(depth);
                }
            }
        }
    }

    fn build_fn(&mut self, name: &str) {
        let kw = if self.mode == Mode::AsyncDrop { "let async" } else { "let" };
        self.line(&format!("{kw} {name} (seed_n: i32) ="));
        self.indent = 1;
        self.vars = vec![
            Var { name: "seed_n".into(), ty: VTy::I32, mutable: false },
            Var { name: "x".into(), ty: VTy::I32, mutable: true },
            Var { name: "s".into(), ty: VTy::Str, mutable: true },
        ];
        self.line("let mut x: i32 = seed_n");
        let init_s = self.str_lit();
        self.line(&format!("let mut s = {init_s}"));
        let count = 2 + self.rng.below(3);
        for _ in 0..count {
            self.stmt(1);
        }
        self.line("print \"end:#{x}:#{s.len}\"");
        self.indent = 0;
        self.out.push('\n');
    }
}

pub struct Batch {
    pub mode: Mode,
    pub prelude: String,
    pub funs: Vec<String>,
}

impl Batch {
    pub fn generate(seed: u64, count: usize) -> Batch {
        let mut rng = Rng::from_seed(seed);
        let mode = match seed % 3 {
            0 => Mode::AsyncDrop,
            1 => Mode::InterpSync,
            _ => Mode::MutBorrows,
        };
        let prelude = match mode {
            Mode::InterpSync | Mode::MutBorrows => SYNC_PRELUDE.to_string(),
            Mode::AsyncDrop => format!("{SYNC_PRELUDE}\n{ASYNC_PRELUDE}"),
        };
        let mut funs = Vec::with_capacity(count);
        for i in 0..count {
            let mut g =
                Gen { rng: &mut rng, mode, out: String::new(), indent: 0, vars: vec![], counter: 0, in_loop: false };
            g.build_fn(&format!("f{i}"));
            funs.push(g.out);
        }
        Batch { mode, prelude, funs }
    }

    /// Functions that lend the same values in any order.
    pub fn lent(seed: u64, count: usize) -> Batch {
        let mut rng = Rng::from_seed(seed);
        let mode = if seed % 2 == 0 { Mode::MutBorrows } else { Mode::AsyncDrop };
        let waits = mode == Mode::AsyncDrop;
        let funs = (0..count).map(|i| lent::function(&mut rng, &format!("f{i}"), waits)).collect();
        Batch { mode, prelude: lent::prelude(waits, seed % 4 != 0), funs }
    }

    /// Functions with a `fun` that lends.
    pub fn closures(seed: u64, count: usize) -> Batch {
        let mut rng = Rng::from_seed(seed);
        let funs = (0..count).map(|i| closures::function(&mut rng, &format!("f{i}"), seed / 4 % 2 == 0)).collect();
        Batch { mode: Mode::MutBorrows, prelude: closures::PRELUDE.into(), funs }
    }

    /// Functions with a `fun` that takes a borrow along, where that place gets another one. Every
    /// second batch has only what the old engine of `nozomi run` can do itself, without a build.
    pub fn replaced(seed: u64, count: usize) -> Batch {
        let mut rng = Rng::from_seed(seed);
        let funs = (0..count).map(|i| replaced::function(&mut rng, &format!("f{i}"), seed % 2 == 1)).collect();
        Batch { mode: Mode::MutBorrows, prelude: replaced::PRELUDE.into(), funs }
    }

    /// Functions with chains of steps, and with a `fun` that has a state.
    pub fn chains(seed: u64, count: usize) -> Batch {
        let mut rng = Rng::from_seed(seed);
        let (number, largest) = *rng.pick(&[
            ("i32", "2147483647"),
            ("i64", "9223372036854775807"),
            // One more needs 128 bits.
            ("i128", "9223372036854775807"),
            ("i128", "170141183460469231731687303715884105727"),
        ]);
        let with_number = |text: &str| text.replace("i32", number).replace("2147483647", largest);
        let funs = (0..count).map(|i| with_number(&chains::function(&mut rng, &format!("f{i}")))).collect();
        Batch { mode: Mode::InterpSync, prelude: with_number(chains::PRELUDE), funs }
    }

    /// Functions with types that have an order, a `==` or a `clone` of their own, and with Maps.
    /// Every third one has Options inside one another.
    pub fn own(seed: u64, count: usize) -> Batch {
        let mut rng = Rng::from_seed(seed);
        let function = |i: usize| if i % 3 == 2 { options::function } else { own::function };
        let funs = (0..count).map(|i| function(i)(&mut rng, &format!("f{i}"))).collect();
        Batch { mode: Mode::InterpSync, prelude: own::PRELUDE.into(), funs }
    }

    /// Functions whose values print when they end.
    pub fn ends(seed: u64, count: usize) -> Batch {
        let mut rng = Rng::from_seed(seed);
        let funs = (0..count).map(|i| ends::function(&mut rng, &format!("f{i}"))).collect();
        Batch { mode: Mode::InterpSync, prelude: ends::PRELUDE.into(), funs }
    }

    /// Functions with plain values.
    pub fn plain(seed: u64, count: usize) -> Batch {
        let mut rng = Rng::from_seed(seed);
        let keeps_mut = seed.is_multiple_of(4);
        let funs = (0..count).map(|i| plain::function(&mut rng, &format!("f{i}"), keeps_mut)).collect();
        let prelude = [plain::PRELUDE, if keeps_mut { plain::KEEPS_MUT } else { "" }].concat();
        Batch { mode: Mode::InterpSync, prelude, funs }
    }

    pub fn assemble(&self, indices: &[usize]) -> String {
        let mut src = self.prelude.clone();
        src.push('\n');
        for &i in indices {
            src.push_str(&self.funs[i]);
        }
        let is_async = self.mode == Mode::AsyncDrop;
        let kw = if is_async { "let async main" } else { "let main" };
        let aw = if is_async { "await " } else { "" };
        if indices.len() == 1 {
            let i = indices[0];
            writeln!(src, "{kw} () =\n  {aw}f{i} 3").unwrap();
        } else {
            writeln!(src, "{kw} (which: u32) =\n  match which with").unwrap();
            for (pos, &i) in indices.iter().enumerate() {
                let arm = if pos + 1 == indices.len() { "_".to_string() } else { pos.to_string() };
                writeln!(src, "    | {arm} -> {aw}f{i} 3").unwrap();
            }
        }
        src
    }
}

/// Split a Nozomi source into top-level chunks (each starting at column 0).
pub fn split_top_level(source: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut cur = String::new();
    for line in source.lines() {
        let starts_top = !line.is_empty() && !line.starts_with(' ') && !line.starts_with('\t');
        if starts_top && !cur.trim().is_empty() {
            items.push(std::mem::take(&mut cur));
        }
        cur.push_str(line);
        cur.push('\n');
    }
    if !cur.trim().is_empty() {
        items.push(cur);
    }
    items
}

/// Find removable statement spans (line index ranges) inside a source file.
/// Never touches `main` or its body.
pub fn stmt_ranges(lines: &[&str]) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if lines[i].starts_with("let main") || lines[i].starts_with("let async main") {
            break;
        }
        let indent = lines[i].len() - lines[i].trim_start_matches(' ').len();
        if indent >= 2 && !trimmed.is_empty() && !trimmed.starts_with('|') && !trimmed.starts_with("else") {
            let mut end = i + 1;
            while end < lines.len() {
                if lines[end].starts_with("let main") || lines[end].starts_with("let async main") {
                    break;
                }
                let t = lines[end].trim();
                let ind = lines[end].len() - lines[end].trim_start_matches(' ').len();
                if t.is_empty() || ind > indent {
                    end += 1;
                } else {
                    break;
                }
            }
            ranges.push(i..end);
        }
        i += 1;
    }
    ranges
}

/// Delta-debug a failing source file using `still_fails`, within `budget`.
pub fn shrink_source(
    initial: String,
    budget: Duration,
    keep_main: bool,
    mut still_fails: impl FnMut(&str) -> bool,
) -> String {
    let deadline = Instant::now() + budget;
    let mut best = initial;

    let has_main = |s: &str| {
        !keep_main
            || s.contains("\nlet main")
            || s.contains("\nlet async main")
            || s.starts_with("let main")
            || s.starts_with("let async main")
    };

    // Phase 1: Drop unused top-level items (chunked delta-debugging).
    let mut items = split_top_level(&best);
    let mut chunk = (items.len() / 2).max(1);
    while chunk > 0 && Instant::now() < deadline {
        let mut at = 0;
        while at < items.len() && Instant::now() < deadline {
            let end = (at + chunk).min(items.len());
            if keep_main && items[at..end].iter().any(|s| s.starts_with("let main") || s.starts_with("let async main"))
            {
                at += chunk;
                continue;
            }
            let mut cand_items = items.clone();
            cand_items.drain(at..end);
            let cand = cand_items.concat();
            if has_main(&cand) && still_fails(&cand) {
                items = cand_items;
                best = cand;
            } else {
                at += chunk;
            }
        }
        chunk /= 2;
    }

    // Phase 2: Delta-debug indented statements inside functions.
    let mut changed = true;
    while changed && Instant::now() < deadline {
        changed = false;
        let snapshot = best.clone();
        let lines: Vec<&str> = snapshot.lines().collect();
        let ranges = stmt_ranges(&lines);
        let mut chunk = (ranges.len() / 2).max(1);
        while chunk > 0 && Instant::now() < deadline {
            let mut at = 0;
            while at < ranges.len() && Instant::now() < deadline {
                let end = (at + chunk).min(ranges.len());
                let lo = ranges[at].start;
                let hi = ranges[at..end].iter().map(|r| r.end).max().unwrap_or(lo);
                if hi <= lo || hi > lines.len() {
                    at += chunk;
                    continue;
                }
                let mut cand_lines = lines.clone();
                cand_lines.drain(lo..hi);
                let cand = cand_lines.join("\n") + "\n";
                if cand.len() < best.len() && has_main(&cand) && still_fails(&cand) {
                    best = cand;
                    changed = true;
                    break;
                }
                at += chunk;
            }
            if changed {
                break;
            }
            chunk /= 2;
        }
    }

    best
}
