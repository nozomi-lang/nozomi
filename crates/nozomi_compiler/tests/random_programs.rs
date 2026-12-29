//! Differential fuzzer: generates typed Nozomi programs heavily weighted toward
//! stored closures, borrows in values, and futures, then checks that `check`,
//! `run`, and `build` agree (same acceptance, same output, same exit status,
//! no `rustc` error, no compiler panic, and termination within a time limit).
//!
//! Many functions are batched into one program so `rustc` runs once per batch.
//! Any failure is isolated to one function and shrunk automatically.
//!
//! Environment variables:
//! - `NOZOMI_FUZZ_SEED`: starting seed (default `1`)
//! - `NOZOMI_FUZZ_BATCHES`: number of batches to run (default `4`)
//! - `NOZOMI_FUZZ_SECONDS`: run continuously with incrementing seeds for this many seconds
//! - `NOZOMI_FUZZ_CONTINUE`: if set, keep running after a find and report all distinct finds at the end
//! - `NOZOMI_FUZZ_SHOW`: print generated batches

mod common;

use common::{install_panic_hook, run_catching, setting, Rng};
use nozomi_compiler::build::{build, check, check_to_run, to_rust, BuildError, ToRun};
use nozomi_compiler::disk::for_test;
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::must_build::{must_build, uses_tasks};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const DEFAULT_SEED: u64 = 1;
const DEFAULT_BATCHES: usize = 6;
const FUNS_PER_BATCH: usize = 20;
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
const BUILD_TIMEOUT: Duration = Duration::from_secs(60);
const RUN_TIMEOUT: Duration = Duration::from_secs(5);
const SHRINK_BUDGET: Duration = Duration::from_secs(15);

// ---------------------------------------------------------------------------
// Prelude
// ---------------------------------------------------------------------------

const SYNC_PRELUDE: &str = r#"struct Pair deriving Clone, Debug, Eq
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

const ASYNC_PRELUDE: &str = r#"let bump_ref (x: &mut i32) (d: i32) : &mut i32 =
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

// ---------------------------------------------------------------------------
// Typed program generator
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Runs in both the interpreter and the built binary (`changes_copy == false`).
    InterpSync,
    /// Uses `&mut` inside values and returned `&mut` (native build).
    MutBorrows,
    /// Uses `async`/`await`, `Task.scope`, `Channel`, and `Drop` (native build).
    AsyncDrop,
}

#[derive(Clone, PartialEq, Eq)]
#[allow(dead_code)]
enum VTy {
    I32,
    Str,
    Bool,
    Pair,
    Item,
    VecI32,
    VecStr,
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

    // --- High-weight generators: stored closures, borrows in values, futures ---

    /// Stored closure in `if`/`match`, struct, tuple, Vector, or Map, with or without type annotation.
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
            // 1. Mutating closure in if-branch (with or without explicit type annotation)
            0 => {
                let f = self.fresh("f");
                let annotate = self.rng.chance(1, 2);
                if annotate {
                    self.line(&format!("let {f}: i32 -> () ="));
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
            // 2. Stored pure closure in Handler struct
            1 => {
                let h = self.fresh("h");
                let k = self.expr_i32(0);
                let use_move = self.rng.chance(1, 2);
                let mv = if use_move { "move " } else { "" };
                self.line(&format!("let {h} = Handler {{ f: {mv}fun x -> x +% {k} }}"));
                let arg = self.i32_lit();
                self.line(&format!("print ({h}.f {arg})"));
            }
            // 3. Stored mutating closure in MutHandler struct + drop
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
            // 4. Vector of stored closures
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
            // 5. Stored closure in Map
            4 => {
                let mp = self.fresh("fm");
                self.line(&format!("let mut {mp}: Map<String, i32 -> i32> = Map.new"));
                self.line(&format!("{mp}.insert \"inc\" (fun x -> x +% 1)"));
                self.line(&format!("{mp}.insert \"dbl\" (fun x -> x *% 2)"));
                self.line(&format!("if let Some g = {mp}.get \"dbl\" then print (g 5)"));
            }
            // 6. Closure passed to generic apply_fn or capturing String by move
            5 => {
                let s = self.expr_str();
                let g = self.fresh("g");
                self.line(&format!("let {g}: &String -> usize = move fun p -> {s}.len + p.len"));
                self.line(&format!("print ({g} \"ok\")"));
                let v = self.expr_i32(0);
                self.line(&format!("print (apply_fn (fun arg -> arg +% 3) {v})"));
            }
            // 7. Nested closure returning a move closure
            6 => {
                let mk = self.fresh("mk");
                let k = self.expr_i32(0);
                let v = self.expr_i32(0);
                self.line(&format!("let {mk} = fun (c: i32) -> move fun (y: i32) -> y +% c"));
                self.line(&format!("let {mk}_f = {mk} {k}"));
                self.line(&format!("print ({mk}_f {v})"));
            }
            // 8. Stored closure in Option
            7 => {
                let opt = self.fresh("ofn");
                let k = self.expr_i32(0);
                self.line(&format!("let {opt}: (i32 -> i32)? = if {flag} then Some (fun y -> y +% {k}) else None"));
                self.line(&format!("if let Some g = {opt} then print (g 5i32)"));
            }
            // 9. Stored closure chosen by match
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

    /// Borrows (`&` and `&mut`) inside structs, enums, tuples, Vectors, and returned from functions.
    fn stmt_borrows_in_values(&mut self) {
        let n = self.fresh("bn");
        let init_n = self.i32_lit();
        self.line(&format!("let mut {n}: i32 = {init_n}"));
        let s = self.fresh("bs");
        let init_s = self.str_lit();
        self.line(&format!("let mut {s} = {init_s}"));

        // In InterpSync mode, avoid storing `&mut` inside values (which sets `changes_copy`)
        // so the batch runs in both the interpreter and the built binary.
        let choice = if self.mode == Mode::InterpSync { 4 + self.rng.below(3) } else { self.rng.below(8) };

        match choice {
            // 1. &mut inside struct Hold
            0 => {
                let h = self.fresh("hold");
                self.line(&format!("let {h} = Hold {{ r: &mut {n}, tag: {s}.clone }}"));
                self.line(&format!("{h}.r += 5"));
                self.line(&format!("print \"#{{{h}.tag}}:#{{{n}}}\""));
            }
            // 2. &mut inside enum MutWrap + match &mut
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
            // 3. &mut inside tuple
            2 => {
                let t = self.fresh("tp");
                self.line(&format!("let {t} = (&mut {n}, \"t\")"));
                self.line(&format!("{t}.0 += 7"));
                self.line(&format!("print \"#{{{t}.1}}:#{{{n}}}\""));
            }
            // 4. Returned &mut from bump_ref (native mode) or first_str (sync mode)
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
            // 5. &String in RefBox + pick_ref + Vector<&String>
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
            // 6. replace + Option.take
            5 => {
                let old = self.fresh("old");
                self.line(&format!("let {old} = replace (&mut {s}) \"swapped\""));
                let opt = self.fresh("opt");
                self.line(&format!("let mut {opt}: String? = Some {old}"));
                self.line(&format!("print \"#{{{opt}.take:?}} #{{{s}}}\""));
            }
            // 7. Map<String, &String> (borrows in Map)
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
            // 8. Vector<&mut i32> mutated in loop (native modes only)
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

    /// Futures, channels, Task.scope, stored async closures, and Drop order (only in AsyncDrop mode).
    fn stmt_async_or_drop(&mut self) {
        match self.rng.below(8) {
            // 1. join of two async calls
            0 => {
                let a = self.expr_i32(0);
                let b = self.expr_i32(0);
                let r = self.fresh("jr");
                self.line(&format!("let ({r}a, {r}b) = await join (add_async {a} {b}) (add_async {b} 1)"));
                self.line(&format!("print \"#{{{r}a}} #{{{r}b}}\""));
            }
            // 2. Stored move async closure in Vector / AsyncBox / AsyncWrap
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
            // 3. Task.scope with Mutex and borrow
            2 => {
                let m = self.fresh("mx");
                let s = self.fresh("ts");
                let lit = self.str_lit();
                self.line(&format!("let {s} = {lit}"));
                self.line(&format!("let {m}: Mutex<i32> = Mutex.new 0"));
                self.line("await Task.scope fun tasks ->");
                self.indent += 1;
                self.line(&format!("tasks.spawn (noop_async 1i32)"));
                self.line(&format!("let mut g = {m}.lock"));
                self.line(&format!("g.value += i32.truncate_from {s}.len"));
                self.indent -= 1;
                self.line(&format!("print {m}.lock.value"));
            }
            // 4. Channel send + recv via join
            3 => {
                let ch = self.fresh("ch");
                let v = self.expr_i32(0);
                self.line(&format!("let {ch} = Channel.new 2"));
                self.line(&format!("let (_, res_{ch}) = await join (send_one {ch} {v}) {ch}.recv"));
                self.line(&format!("print \"#{{res_{ch}:?}}\""));
            }
            // 5. Drop order with shadowing and replace
            4 => {
                let d1 = self.fresh("d");
                self.line(&format!("let mut {d1} = Loud {{ name: \"1\" }}"));
                self.line(&format!("let {d1}_2 = Loud {{ name: \"2\" }}"));
                self.line(&format!("_ = replace (&mut {d1}) (Loud {{ name: \"3\" }})"));
                self.line(&format!("print {d1}_2.name"));
            }
            // 6. Drop order inside loop with break
            5 => {
                let d = self.fresh("dl");
                self.line("for i in 0i32..3");
                self.indent += 1;
                self.line(&format!("let {d} = Loud {{ name: \"#{{i}}\" }}"));
                self.line(&format!("print {d}.name"));
                self.line("break if i == 1");
                self.indent -= 1;
            }
            // 7. select on Channel with guard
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
            // 8. par for with Atomic and par for mut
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

    /// Match with nested patterns & guards, loops with break/continue, try/fail, collections, numbers, text.
    fn stmt_general(&mut self, depth: usize) {
        match self.rng.below(11) {
            // 1. match on Item with guards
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
            // 2. Loop with break if / continue if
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
            // 3. try + Result + Option via immediate closure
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
            // 4. Vector chains + for mut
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
            // 5. Map operations (index +=, get_mut, remove)
            4 => {
                let m = self.fresh("mp");
                let k = self.str_lit();
                self.line(&format!("let mut {m}: Map<String, i32> = Map.new"));
                self.line(&format!("{m}[{k}] += 3"));
                self.line(&format!("if let Some v = {m}.get_mut {k} then v += 2"));
                self.line(&format!("print \"#{{{m}.get {k}:?}} #{{{m}.len}}\""));
                self.vars.push(Var { name: m, ty: VTy::MapI32, mutable: true });
            }
            // 6. Numbers of different widths & floats
            5 => {
                let n = self.expr_i32(0);
                let u = self.fresh("u");
                self.line(&format!("let {u}: u8 = u8.truncate_from {n}"));
                self.line(&format!("let {u}64: i64 = i64.from {n}"));
                self.line(&format!("let {u}f: f64 = f64.from {n} + 0.5"));
                self.line(&format!("print \"#{{{u} <<% 1}} #{{{u}64 +% 10}} #{{{u}f:.1}}\""));
            }
            // 7. Text & non-ASCII methods
            6 => {
                let s = self.fresh("tx");
                let lit = self.str_lit();
                self.line(&format!("let {s} = {lit}"));
                self.line(&format!("print \"#{{{s}.len}} #{{{s}.chars.count}} #{{{s}.upper}} #{{{s}.trim}}\""));
                self.vars.push(Var { name: s, ty: VTy::Str, mutable: false });
            }
            // 8. Generics & trait bounds (Pair, Item, Score)
            7 => {
                let p = self.fresh("pr");
                let it = self.expr_item();
                let pa = self.expr_i32(0);
                let pb = self.expr_str();
                self.line(&format!("let {p} = Pair {{ a: {pa}, b: {pb} }}"));
                self.line(&format!("print \"#{{total_score {p}}} #{{total_score ({it})}} #{{id_val {p}.a}}\""));
                self.vars.push(Var { name: p, ty: VTy::Pair, mutable: false });
            }
            // 9. Option + parse_opt + if/else
            8 => {
                let s = self.expr_str();
                let o = self.fresh("op");
                self.line(&format!("let {o} = parse_opt {s}"));
                self.line(&format!("print \"#{{{o}.unwrap_or 99}}\""));
                self.vars.push(Var { name: o, ty: VTy::OptI32, mutable: false });
            }
            // 10. Iterator chains: flat_map, tally, take
            9 => {
                let cv = self.fresh("cv");
                self.line(&format!("let {cv}: Vector<i32> = [1, 2, 3, 2, 1]"));
                self.line(&format!("let {cv}_fm = {cv}.flat_map (fun k -> [k, k +% 1]) |> .take 4"));
                self.line(&format!("let {cv}_t = {cv}.tally"));
                self.line(&format!("print \"#{{{cv}_fm:?}} #{{{cv}_t.get 2:?}}\""));
            }
            // 11. Set operations + String split/reversed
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

struct Batch {
    mode: Mode,
    prelude: String,
    funs: Vec<String>,
}

impl Batch {
    fn generate(seed: u64, count: usize) -> Batch {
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

    /// Assemble selected function indices into one complete Nozomi program.
    fn assemble(&self, indices: &[usize]) -> String {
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

// ---------------------------------------------------------------------------
// Differential Oracle
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct Bug {
    kind: String,
    detail: String,
    source: String,
}

fn format_build_error(e: BuildError) -> String {
    match e {
        BuildError::Tool(m) | BuildError::Elsewhere(m) => m,
        BuildError::Program(errors, sources) => errors
            .iter()
            .map(|e| format!("{}: error[{}]: {}", sources.place(&e.span), e.code, e.message))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// Run a compiled binary with a timeout, killing it if it hangs.
fn run_binary(bin: &Path, args: &[String], timeout: Duration) -> Result<(Option<i32>, String, String), String> {
    let mut child = Command::new(bin)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn binary: {e}"))?;

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let out = child.wait_with_output().map_err(|e| e.to_string())?;
                return Ok((
                    out.status.code(),
                    String::from_utf8_lossy(&out.stdout).into_owned(),
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ));
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("binary timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Check a single standalone program (`let main () = ...`) for any bug.
/// Returns `Some((kind, detail))` if it exhibits a bug.
fn test_standalone(source: &str, work: &Path) -> Option<(String, String)> {
    let src_owned = source.to_string();
    let chk = match run_catching("fuzz-check".into(), CHECK_TIMEOUT, move || check("main.nz", &src_owned)) {
        Ok(Ok(res)) => res,
        Ok(Err((at, msg))) => return Some(("check-panic".into(), format!("panic at {at}: {msg}"))),
        Err(()) => return Some(("check-timeout".into(), "check timed out".into())),
    };

    // `build::check` returns `Ok((warnings, _))` when there are no errors, and
    // `Err(BuildError::Program(errors, _))` when there are errors.
    let check_ok = chk.is_ok();

    if !check_ok {
        // Verify `build` (`to_rust`) does not accept a program that `check` rejected.
        let src2 = source.to_string();
        match run_catching("fuzz-torust".into(), CHECK_TIMEOUT, move || to_rust("main.nz", &src2)) {
            Ok(Ok(Ok(_))) => {
                return Some((
                    "build-accepted-invalid".into(),
                    "check rejected program, but to_rust accepted it".into(),
                ));
            }
            Ok(Err((at, msg))) => return Some(("to-rust-panic".into(), format!("panic at {at}: {msg}"))),
            Err(()) => return Some(("to-rust-timeout".into(), "to_rust timed out".into())),
            Ok(Ok(Err(_))) => return None,
        }
    }

    // `check` passed: now `build` must also succeed.
    let bin = work.join("prog");
    let _ = std::fs::remove_file(&bin);
    let src3 = source.to_string();
    let work_owned = work.to_path_buf();
    let bin_owned = bin.clone();
    let bld = match run_catching("fuzz-build".into(), BUILD_TIMEOUT, move || {
        build("main.nz", &src3, &work_owned, &bin_owned, false)
    }) {
        Ok(Ok(res)) => res,
        Ok(Err((at, msg))) => return Some(("build-panic".into(), format!("panic at {at}: {msg}"))),
        Err(()) => return Some(("build-timeout".into(), "build timed out".into())),
    };

    if let Err(e) = bld {
        return Some(("build-failed-after-check".into(), format_build_error(e)));
    }

    // Run built binary.
    let (exe_code, exe_out, exe_err) = match run_binary(&bin, &[], RUN_TIMEOUT) {
        Ok(v) => v,
        Err(msg) => return Some(("exe-timeout".into(), msg)),
    };
    if exe_code.is_none() {
        return Some(("exe-signal".into(), format!("binary terminated by signal\nstderr: {exe_err}")));
    }

    // Compare with interpreter when the program doesn't require native build.
    let Ok(ToRun { file, facts, uses_rust, changes_copy, .. }) = check_to_run("main.nz", source, false) else {
        return None;
    };
    if uses_rust || changes_copy || must_build(&file) || uses_tasks(&file) {
        return None;
    }

    let interp = match run_catching("fuzz-run".into(), RUN_TIMEOUT, move || {
        let (res, out) = run_checked(&file, vec![], Output::Capture(String::new()), facts);
        let Output::Capture(said) = out else { unreachable!() };
        (res.map_err(|e| e.msg), said)
    }) {
        Ok(Ok(v)) => v,
        Ok(Err((at, msg))) => return Some(("run-panic".into(), format!("interpreter panic at {at}: {msg}"))),
        Err(()) => return Some(("run-timeout".into(), "interpreter timed out".into())),
    };

    let (run_res, run_out) = interp;
    let run_ok = run_res.is_ok();
    let exe_ok = exe_code == Some(0);
    if run_ok != exe_ok {
        return Some((
            "exit-code-diff".into(),
            format!(
                "run_ok={run_ok} (err={:?}), exe_code={exe_code:?}\nrun_out={run_out:?}\nexe_out={exe_out:?}\nexe_err={exe_err:?}",
                run_res.err()
            ),
        ));
    }
    if run_ok && run_out != exe_out {
        return Some(("stdout-diff".into(), format!("run_out:\n{run_out}\n--- exe_out:\n{exe_out}")));
    }
    None
}

// ---------------------------------------------------------------------------
// Shrinker (delta-debugging on top-level items and indented statements)
// ---------------------------------------------------------------------------

/// Split a Nozomi source into top-level chunks (each starting at column 0).
fn split_top_level(source: &str) -> Vec<String> {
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
/// A statement is a line with indent >= 2 plus any immediately following lines with strictly greater indent.
/// Never touches `main` or its body.
fn stmt_ranges(lines: &[&str]) -> Vec<std::ops::Range<usize>> {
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

fn shrink(initial: String, expected_kind: &str, work: &Path) -> String {
    let deadline = Instant::now() + SHRINK_BUDGET;
    let mut best = initial;

    let still_fails = |cand: &str| -> bool {
        if Instant::now() >= deadline {
            return false;
        }
        if !(cand.contains("\nlet main")
            || cand.contains("\nlet async main")
            || cand.starts_with("let main")
            || cand.starts_with("let async main"))
        {
            return false;
        }
        matches!(test_standalone(cand, work), Some((k, _)) if k == expected_kind)
    };

    // Phase 1: Drop unused top-level items (chunked delta-debugging, like smallest.rs).
    let mut items = split_top_level(&best);
    let mut chunk = (items.len() / 2).max(1);
    while chunk > 0 && Instant::now() < deadline {
        let mut at = 0;
        while at < items.len() && Instant::now() < deadline {
            let end = (at + chunk).min(items.len());
            // Never remove `main`.
            if items[at..end].iter().any(|s| s.starts_with("let main") || s.starts_with("let async main")) {
                at += chunk;
                continue;
            }
            let mut cand_items = items.clone();
            cand_items.drain(at..end);
            let cand = cand_items.concat();
            if still_fails(&cand) {
                items = cand_items;
                best = cand;
            } else {
                at += chunk;
            }
        }
        chunk /= 2;
    }

    // Phase 2: Delta-debug indented statements inside functions (chunked, then single).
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
                if cand.len() < best.len() && still_fails(&cand) {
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

// ---------------------------------------------------------------------------
// Batch execution & isolation
// ---------------------------------------------------------------------------

/// Isolate a failing batch to a single function index via binary search.
fn bisect_function(batch: &Batch, indices: &[usize], work: &Path, fails: impl Fn(&str) -> bool) -> usize {
    let mut cur = indices.to_vec();
    while cur.len() > 1 {
        let mid = cur.len() / 2;
        let left = &cur[..mid];
        let right = &cur[mid..];
        if fails(&batch.assemble(left)) {
            cur = left.to_vec();
        } else if fails(&batch.assemble(right)) {
            cur = right.to_vec();
        } else {
            break;
        }
    }
    let _ = work;
    cur[0]
}

fn check_batch(seed: u64, work: &Path, stats: &mut Stats) -> Option<Bug> {
    let batch = Batch::generate(seed, FUNS_PER_BATCH);
    let all: Vec<usize> = (0..batch.funs.len()).collect();
    let source = batch.assemble(&all);

    if std::env::var("NOZOMI_FUZZ_SHOW").is_ok() {
        eprintln!("=== seed {seed} ===\n{source}");
    }

    // 1. Run `check` on the whole batch.
    let src_owned = source.clone();
    let chk = match run_catching(format!("fuzz-check-{seed}"), CHECK_TIMEOUT, move || check("main.nz", &src_owned)) {
        Ok(Ok(res)) => res,
        Ok(Err((at, msg))) => {
            let idx = bisect_function(&batch, &all, work, |s| {
                let s = s.to_string();
                matches!(run_catching("bisect".into(), CHECK_TIMEOUT, move || check("main.nz", &s)), Ok(Err(_)))
            });
            let shrunk = shrink(batch.assemble(&[idx]), "check-panic", work);
            return Some(Bug { kind: "check-panic".into(), detail: format!("panic at {at}: {msg}"), source: shrunk });
        }
        Err(()) => {
            return Some(Bug { kind: "check-timeout".into(), detail: "check timed out".into(), source });
        }
    };

    // Determine which functions passed `check`.
    // `build::check` returns `Ok((warnings, _))` when there are no errors,
    // and `Err(BuildError::Program(errors, sources))` when there are errors.
    let clean_indices: Vec<usize> = match chk {
        Ok(_) => all,
        Err(BuildError::Program(errors, sources)) => {
            if std::env::var("NOZOMI_FUZZ_SHOW").is_ok() {
                for e in errors.iter().take(10) {
                    eprintln!("  check err: {} [{}]: {}", sources.place(&e.span), e.code, e.message);
                }
            }
            let mut bad = BTreeSet::new();
            let mut fn_starts: Vec<(usize, usize)> = Vec::new();
            for (line_no, line) in source.lines().enumerate() {
                if let Some(rest) = line.strip_prefix("let f").or_else(|| line.strip_prefix("let async f")) {
                    if let Some(num_str) = rest.split_whitespace().next() {
                        if let Ok(idx) = num_str.parse::<usize>() {
                            fn_starts.push((line_no + 1, idx));
                        }
                    }
                }
            }
            for e in &errors {
                let (_, text, at) = sources.locate(&e.span);
                let line = nozomi_compiler::line_col(text, at.start).0;
                if let Some(&(_, idx)) = fn_starts.iter().rev().find(|&&(start, _)| start <= line) {
                    bad.insert(idx);
                } else {
                    bad.extend(0..batch.funs.len());
                }
            }
            // Spot-check the first rejected function: `to_rust` must also reject it.
            if let Some(&bad_idx) = bad.iter().next() {
                let single = batch.assemble(&[bad_idx]);
                if let Some((kind, detail)) = test_standalone(&single, work) {
                    let shrunk = shrink(single, &kind, work);
                    return Some(Bug { kind, detail, source: shrunk });
                }
            }
            all.into_iter().filter(|i| !bad.contains(i)).collect()
        }
        Err(e) => {
            if std::env::var("NOZOMI_FUZZ_SHOW").is_ok() {
                eprintln!("  check BuildError: {}", format_build_error(e));
            }
            return None;
        }
    };

    if clean_indices.is_empty() {
        return None;
    }

    let clean_source = batch.assemble(&clean_indices);
    // Re-verify the filtered batch is check-clean.
    if let Err(e) = check("main.nz", &clean_source) {
        if std::env::var("NOZOMI_FUZZ_SHOW").is_ok() {
            eprintln!("  clean_source check err: {}", format_build_error(e));
        }
        return None;
    }

    stats.checked_ok += clean_indices.len();
    stats.batches_built += 1;

    // 2. Build the whole clean batch ONCE with `rustc`.
    let bin = work.join("batch_prog");
    let _ = std::fs::remove_file(&bin);
    let src_for_build = clean_source.clone();
    let work_owned = work.to_path_buf();
    let bin_owned = bin.clone();
    let bld = match run_catching(format!("fuzz-build-{seed}"), BUILD_TIMEOUT, move || {
        build("main.nz", &src_for_build, &work_owned, &bin_owned, false)
    }) {
        Ok(Ok(res)) => res,
        Ok(Err((at, msg))) => {
            let idx = bisect_function(
                &batch,
                &clean_indices,
                work,
                |s| matches!(test_standalone(s, work), Some((k, _)) if k == "build-panic"),
            );
            let shrunk = shrink(batch.assemble(&[idx]), "build-panic", work);
            return Some(Bug { kind: "build-panic".into(), detail: format!("panic at {at}: {msg}"), source: shrunk });
        }
        Err(()) => {
            return Some(Bug { kind: "build-timeout".into(), detail: "build timed out".into(), source: clean_source });
        }
    };

    if let Err(e) = bld {
        let detail = format_build_error(e);
        let idx = bisect_function(
            &batch,
            &clean_indices,
            work,
            |s| matches!(test_standalone(s, work), Some((k, _)) if k == "build-failed-after-check"),
        );
        let single = batch.assemble(&[idx]);
        let kind = "build-failed-after-check";
        let shrunk = shrink(single, kind, work);
        return Some(Bug { kind: kind.into(), detail, source: shrunk });
    }

    // 3. Execute each function in the built binary and (for sync batches) in the interpreter.
    let checked_for_run = check_to_run("main.nz", &clean_source, false).ok();
    let can_interpret = checked_for_run
        .as_ref()
        .is_some_and(|tr| !tr.uses_rust && !tr.changes_copy && !must_build(&tr.file) && !uses_tasks(&tr.file));

    for (pos, &fn_idx) in clean_indices.iter().enumerate() {
        let args = if clean_indices.len() == 1 { vec![] } else { vec![pos.to_string()] };
        let (exe_code, exe_out, exe_err) = match run_binary(&bin, &args, RUN_TIMEOUT) {
            Ok(v) => v,
            Err(msg) => {
                let single = batch.assemble(&[fn_idx]);
                let shrunk = shrink(single, "exe-timeout", work);
                return Some(Bug { kind: "exe-timeout".into(), detail: msg, source: shrunk });
            }
        };
        if exe_code.is_none() {
            let single = batch.assemble(&[fn_idx]);
            let shrunk = shrink(single, "exe-signal", work);
            return Some(Bug {
                kind: "exe-signal".into(),
                detail: format!("terminated by signal\nstderr: {exe_err}"),
                source: shrunk,
            });
        }

        if can_interpret {
            stats.interpreted += 1;
            let tr = checked_for_run.as_ref().unwrap();
            let file_clone = tr.file.clone();
            let facts_clone = tr.facts.clone();
            let args_clone = args.clone();
            let interp = match run_catching(format!("fuzz-run-{seed}-{pos}"), RUN_TIMEOUT, move || {
                let (res, out) = run_checked(&file_clone, args_clone, Output::Capture(String::new()), facts_clone);
                let Output::Capture(said) = out else { unreachable!() };
                (res.map_err(|e| e.msg), said)
            }) {
                Ok(Ok(v)) => v,
                Ok(Err((at, msg))) => {
                    let single = batch.assemble(&[fn_idx]);
                    let shrunk = shrink(single, "run-panic", work);
                    return Some(Bug {
                        kind: "run-panic".into(),
                        detail: format!("interpreter panic at {at}: {msg}"),
                        source: shrunk,
                    });
                }
                Err(()) => {
                    let single = batch.assemble(&[fn_idx]);
                    let shrunk = shrink(single, "run-timeout", work);
                    return Some(Bug {
                        kind: "run-timeout".into(),
                        detail: "interpreter timed out".into(),
                        source: shrunk,
                    });
                }
            };

            let (run_res, run_out) = interp;
            let run_ok = run_res.is_ok();
            let exe_ok = exe_code == Some(0);
            if run_ok != exe_ok {
                let single = batch.assemble(&[fn_idx]);
                let detail = format!(
                    "run_ok={run_ok} (err={:?}), exe_code={exe_code:?}\nrun_out={run_out:?}\nexe_out={exe_out:?}\nexe_err={exe_err:?}",
                    run_res.err()
                );
                let shrunk = shrink(single, "exit-code-diff", work);
                return Some(Bug { kind: "exit-code-diff".into(), detail, source: shrunk });
            }
            if run_ok && run_out != exe_out {
                let single = batch.assemble(&[fn_idx]);
                let detail = format!("run_out:\n{run_out}\n--- exe_out:\n{exe_out}");
                let shrunk = shrink(single, "stdout-diff", work);
                return Some(Bug { kind: "stdout-diff".into(), detail, source: shrunk });
            }
        }
    }

    None
}

#[derive(Default)]
struct Stats {
    checked_ok: usize,
    batches_built: usize,
    interpreted: usize,
}

#[test]
fn random_programs_agree_across_check_run_and_build() {
    install_panic_hook();
    let start_seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let max_seconds = setting("NOZOMI_FUZZ_SECONDS");
    let batches = setting("NOZOMI_FUZZ_BATCHES").map_or(DEFAULT_BATCHES, |n| n as usize);
    let keep_going = std::env::var("NOZOMI_FUZZ_CONTINUE").is_ok();

    let work = for_test(&format!("test-fuzz-{start_seed}-{}", std::process::id()));
    let started = Instant::now();
    let mut seed = start_seed;
    let mut done_batches = 0usize;
    let mut stats = Stats::default();
    let mut findings: Vec<String> = Vec::new();
    let mut seen_sources: BTreeSet<String> = BTreeSet::new();

    loop {
        if let Some(secs) = max_seconds {
            if started.elapsed() >= Duration::from_secs(secs) {
                break;
            }
        } else if done_batches >= batches {
            break;
        }

        if let Some(bug) = check_batch(seed, &work, &mut stats) {
            let cmd = format!(
                "NOZOMI_FUZZ_SEED={seed} NOZOMI_FUZZ_BATCHES=1 cargo test -p nozomi_compiler --test random_programs -- --nocapture"
            );
            let report = format!(
                "=== FIND ({}) with seed {seed} ===\n{}\nRepeat: `{cmd}`\n--- minimal program\n{}",
                bug.kind, bug.detail, bug.source
            );
            if seen_sources.insert(bug.source) {
                eprintln!("{report}");
                findings.push(report);
            }
            if !keep_going {
                break;
            }
        }

        seed += 1;
        done_batches += 1;
    }

    let _ = std::fs::remove_dir_all(&work);
    let _ = std::panic::take_hook();
    let generated = done_batches * FUNS_PER_BATCH;
    eprintln!(
        "fuzzer ran {done_batches} batches ({generated} generated, {} check-clean, {} built, {} interpreted) in {:.1}s, {} finding(s)",
        stats.checked_ok,
        stats.batches_built,
        stats.interpreted,
        started.elapsed().as_secs_f64(),
        findings.len()
    );
    assert!(findings.is_empty(), "fuzzer found {} bug(s):\n\n{}", findings.len(), findings.join("\n\n"));
    assert!(
        stats.checked_ok >= generated / 2,
        "too few generated functions passed check: {} of {generated}",
        stats.checked_ok
    );
}
