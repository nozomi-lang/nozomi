//! The tree-walking interpreter.
//!
//! It runs a parsed file directly, with values checked at run time. It trusts
//! the program on borrows and types, which `nozomi run` checks first, and
//! reports the mistakes it meets as run-time errors.

use crate::arguments::{self, Flag, Stop, Texts};
use crate::ast::*;
use crate::builtins;
use crate::builtins::steps::{gives_steps, takes_steps, Steps};
use crate::check::{by_int_type, Constant, Ty, INTS};
use crate::usage::{self, Parameter};
use crate::value::*;
use crate::Whole;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::cell::{Cell, RefCell};
use std::io::{Cursor, IsTerminal};
use std::ops::Range;
use std::rc::Rc;
use std::vec::IntoIter;

#[derive(Debug, Clone)]
pub struct RtError {
    pub msg: String,
    pub span: Span,
    /// The functions of the program that it is in, the innermost first, and
    /// where each was called. The number counts equal ones in a row.
    pub calls: Vec<(String, Span, usize)>,
    /// How many are left out of `calls`.
    pub more_calls: usize,
    /// Is it the fault of the call that led into the library?
    of_call: bool,
    /// It is no error: `Process.exit` ends the program with this code.
    exit: Option<u8>,
}

impl RtError {
    pub fn new(span: &Span, msg: impl Into<String>) -> RtError {
        RtError { msg: msg.into(), span: span.clone(), calls: Vec::new(), more_calls: 0, of_call: false, exit: None }
    }
    /// The program ends here with this code.
    pub fn exit(span: &Span, code: u8) -> RtError {
        RtError { exit: Some(code), ..RtError::new(span, "") }
    }
    pub fn exit_code(&self) -> Option<u8> {
        self.exit
    }
    /// It is the fault of whoever called the library.
    pub fn of_call(self) -> RtError {
        RtError { of_call: true, ..self }
    }

    /// Nothing calls `main`.
    pub fn leave_out_main(&mut self) {
        match self.more_calls {
            0 => _ = self.calls.pop(),
            _ => self.more_calls -= 1,
        }
    }

    /// It went through this call. Only calls in the program are shown. Of those of the library's
    /// functions, it is the one that led to an error there.
    pub fn add_call(
        &mut self,
        name: Option<String>,
        span: &Span,
        of_library: bool,
        is_library: impl Fn(&Span) -> bool,
    ) {
        if is_library(span) {
            return;
        }

        if of_library && self.of_call {
            (self.span, self.of_call) = (span.clone(), false);
            return;
        }

        let is_first = self.calls.is_empty() && self.more_calls == 0;
        let Some(name) = name.filter(|_| !of_library || is_first && is_library(&self.span)) else { return };
        let is_full = self.calls.len() == SHOWN_CALLS;

        match self.calls.last_mut() {
            Some((last, at, count)) if self.more_calls == 0 && *last == name && at == span => *count += 1,
            _ if is_full => self.more_calls += 1,
            _ => self.calls.push((name, span.clone(), 1)),
        }
    }
}

pub const PAST_ITS_TYPE: &str = "this range ends past the largest value of its type: only a `for` loop can go that far";

pub fn too_deep(calls: usize) -> String {
    let limit = match (calls / 1000, calls % 1000) {
        (0, calls) => calls.to_string(),
        (thousands, calls) => format!("{thousands},{calls:03}"),
    };
    format!("the call stack is too deep (more than {limit} nested calls)")
}

/// The same, if the calls took all of the stack before that.
pub fn stack_is_full(calls: usize) -> String {
    format!("the call stack is too deep ({calls} nested calls)")
}

pub enum Ctrl<'a> {
    Err(RtError),
    Return(Value<'a>),
    Break,
    Continue,
    /// The function calls itself as its last step, so it starts again.
    Again(Box<Again<'a>>),
}

pub struct Again<'a> {
    receiver: Option<Value<'a>>,
    args: Vec<(Option<String>, Value<'a>)>,
    /// Where the receiver and each `&mut` argument live, by its number.
    receiver_at: Option<Slot<'a>>,
    places: Vec<(usize, Slot<'a>)>,
    /// `Walker.go_down walker 1`, where the receiver is the first argument.
    is_named: bool,
    span: Span,
}

const TOO_LARGE: &str = "`nozomi run` can't make a range of numbers this large: build the program";

pub type R<'a, T> = Result<T, Ctrl<'a>>;

thread_local! {
    /// Whether an error stopped the program. A program can't catch one.
    static HAS_STOPPED: Cell<bool> = const { Cell::new(false) };
}

pub fn has_stopped() -> bool {
    HAS_STOPPED.get()
}

pub fn err<'a, T>(span: &Span, msg: impl Into<String>) -> R<'a, T> {
    HAS_STOPPED.set(true);
    Err(Ctrl::Err(RtError::new(span, msg)))
}

/// The checker only lets a `u8` through.
fn exit_code(v: &Value) -> u8 {
    match v {
        Value::Int(n) => u8::try_from(*n).expect("the code is a u8"),
        _ => 0,
    }
}

fn exit<'a, T>(span: &Span, code: u8) -> R<'a, T> {
    HAS_STOPPED.set(true);
    Err(Ctrl::Err(RtError::exit(span, code)))
}

/// `Intrinsics.refuse`: a function of the library doesn't take what it got.
pub fn refuse<'a, T>(span: &Span, msg: String) -> R<'a, T> {
    HAS_STOPPED.set(true);
    Err(Ctrl::Err(RtError::new(span, msg).of_call()))
}

pub enum Output {
    Stdout,
    Capture(String),
    /// Whoever wants each text as it comes.
    Live(Box<dyn FnMut(Stream, &str) + Send>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stream {
    Out,
    Errors,
}

/// What is around a program that the interpreter runs.
pub struct World {
    /// What the program calls itself when it shows its usage.
    pub program: String,
    /// The command line.
    pub args: Vec<String>,
    pub out: Output,
    /// How many bytes for `Output::Stdout` wait until they go out together. A person at a terminal
    /// sees each `print` at once, as from a built program.
    pub kept_bytes: usize,
    /// What the program reads, if that isn't the input of this process.
    pub input: Option<Cursor<String>>,
    /// Nanoseconds since any moment, for `Time.now`.
    pub clock: fn() -> i64,
    /// Milliseconds since 1970, for `Time.unix_millis`.
    pub unix_millis: fn() -> i64,
    /// Are there files, other programs and an environment?
    pub has_system: bool,
    /// How many calls can be inside each other.
    pub max_calls: usize,
    /// How much of the stack they can take, with `USUAL_COST` for a small one.
    pub max_nested: usize,
    /// How many bytes of it they can take. A web page can't tell, and has only the other two.
    pub max_stack: usize,
}

/// Prints for a program. If nobody reads it any more, the program ends, as a built one does.
pub(crate) fn print_all(text: &[u8]) {
    use std::io::Write;
    let mut stdout = std::io::stdout().lock();

    if stdout.write_all(text).and_then(|_| stdout.flush()).is_err() {
        std::process::exit(1);
    }
}

/// The stack of a thread that runs a program.
pub const STACK: usize = 1 << 30;
/// What is left of it for the last call, and to free what the program had.
const SPARE_STACK: usize = 1 << 26;

impl World {
    /// This process, as `nozomi run` has it.
    pub fn new(args: Vec<String>, out: Output) -> World {
        World {
            program: "main".into(),
            args,
            kept_bytes: if std::io::stdout().is_terminal() { 0 } else { 8192 },
            out,
            input: None,
            clock: builtins::nanos_since_start,
            unix_millis: builtins::unix_millis,
            has_system: true,
            max_calls: MAX_CALLS,
            max_nested: usize::MAX,
            max_stack: STACK - SPARE_STACK,
        }
    }
}

pub struct Interp<'a> {
    library: Vec<Span>,
    pub types: HashMap<String, Rc<TypeInfo<'a>>>,
    traits: HashMap<String, &'a TraitDef>,
    /// Does a type have an `impl Clone`?
    clones_by_hand: bool,
    pub globals: Env<'a>,
    /// Variant name -> the enums that declare it.
    variants: HashMap<String, Vec<(Rc<TypeInfo<'a>>, usize)>>,
    builtin_types: RefCell<HashMap<String, Rc<TypeInfo<'a>>>>,
    self_ty: Vec<Rc<TypeInfo<'a>>>,
    /// How many calls are inside each other, and what they left of the stack.
    calls: usize,
    nested_left: usize,
    /// An address in the stack where the program starts.
    stack_start: usize,
    /// Which sides to try next of a pattern with `|`, in an arm with a `when`.
    sides: Option<Sides>,
    pub world: World,
    pub stdout_buf: Vec<u8>,
    /// The integer type of each arithmetic operation, from the checker:
    /// a `u8` traps at 256.
    pub int_ops: HashMap<Span, IntType>,
    pub singles: HashSet<Span>,
    pub doubles: HashSet<Span>,
    durations: HashSet<Span>,
    variant_enums: HashMap<Span, String>,
    wrapped_errors: HashMap<Span, (String, String)>,
    map_entries: HashMap<Span, String>,
    map_targets: HashSet<Span>,
    ordered_updates: HashSet<Span>,
    calls_in_places: HashSet<Span>,
    value_params: Rc<HashSet<Span>>,
    dropped_results: HashSet<Span>,
    last_calls: HashSet<Span>,
    own_names: HashSet<Span>,
    copied_windows: HashSet<Span>,
    /// The next one of those has something to do after it.
    is_not_last: bool,
    main_types: Vec<Ty>,
    /// The program ends with the number that `main` gives.
    gives_code: bool,
    /// What the function that just returned left in its receiver and its
    /// parameters, if it borrows any of them with `&mut`.
    lent: Lent<'a>,
    /// The value of the next expression goes to something that takes its items
    /// one by one, so the steps of a chain may stay steps.
    wants_steps: bool,
    /// The names that each `move fun` mentions.
    named: HashMap<*const Expr, Rc<[&'a str]>>,
    /// Closures whose result is dropped, because it is an `ignorable val`.
    dropped_closures: HashSet<Span>,
}

/// Goes through the sides of each `|` in a pattern, in the order of `alternatives` in
/// `lower/patterns.rs`: those of the last `|` change first.
#[derive(Default)]
struct Sides {
    /// For each `|`, the side whose turn it is, and how many there are.
    turns: Vec<(usize, usize)>,
    /// How many of them this round has come to.
    seen: usize,
}
impl Sides {
    fn next(&mut self, count: usize) -> usize {
        if self.seen == self.turns.len() {
            self.turns.push((0, count));
        }

        self.seen += 1;
        self.turns[self.seen - 1].0
    }
    /// Is there another round?
    fn go_on(&mut self) -> bool {
        self.turns.truncate(self.seen);
        self.seen = 0;

        while let Some((at, count)) = self.turns.last_mut() {
            *at += 1;

            if at < count {
                return true;
            }

            self.turns.pop();
        }

        false
    }
}

#[derive(Default)]
struct Lent<'a> {
    receiver: Option<Value<'a>>,
    /// None for a parameter that isn't a `&mut`: nothing comes back from it.
    params: Vec<(Option<&'a str>, Option<Value<'a>>)>,
}

const MAX_CALLS: usize = 100_000;
/// How much of the stack each of these takes, compared to the others. A small
/// function that calls itself takes `USUAL_COST` for each call.
const EXPRESSION_COST: usize = 1;
const CALL_COST: usize = 2;
const BUILTIN_COST: usize = 3;
pub const USUAL_COST: usize = CALL_COST + 3 * EXPRESSION_COST;
const SHOWN_CALLS: usize = 8;

/// An address in the part of the stack that is in use now.
#[inline(always)]
pub fn stack_place() -> usize {
    let here = 0_u8;
    std::ptr::from_ref(&here).addr()
}

/// Run `file`: its top-level statements in order, then `main` if it has
/// one, with `args` as the command line. Returns the exit code.
pub fn run(file: &File, args: Vec<String>, out: Output) -> (Result<i32, RtError>, Output) {
    run_checked(file, args, out, crate::check::Facts::default())
}

/// `run`, with the integer types the checker found.
pub fn run_checked(
    file: &File,
    args: Vec<String>,
    out: Output,
    facts: crate::check::Facts,
) -> (Result<i32, RtError>, Output) {
    run_in(World::new(args, out), file, "main", facts)
}

/// Run one test, and give what it prints.
pub fn run_test(file: &File, test: &str, facts: crate::check::Facts) -> (Result<i32, RtError>, String) {
    let (result, out) = run_in(World::new(vec![], Output::Capture(String::new())), file, test, facts);
    (result, if let Output::Capture(text) = out { text } else { String::new() })
}

/// Run the function `start`, which is `main` or a test.
pub fn run_in(world: World, file: &File, start: &str, facts: crate::check::Facts) -> (Result<i32, RtError>, Output) {
    let mut it = Interp::with_facts(world, facts);
    it.gives_code &= start == "main";
    let result = match it.run_file(file, start) {
        Err(RtError { exit: Some(code), .. }) if start == "main" => Ok(code.into()),
        // The rest of a test has to run.
        Err(e @ RtError { exit: Some(_), .. }) => {
            let code = e.exit.unwrap_or(0);
            let msg = format!("this ends the program with code {code}, before the test is over");
            Err(RtError { msg, exit: None, ..e })
        }
        result => result,
    };
    it.flush();
    (result, it.world.out)
}

/// Works out these constants, which need nothing of the program but each other, and gives why one
/// stops.
pub fn work_out<'a>(file: &'a File, all: &[Constant<'a>], facts: crate::check::Facts) -> Vec<Option<RtError>> {
    let world = World { has_system: false, ..World::new(vec![], Output::Capture(String::new())) };
    let mut it = Interp::with_facts(world, facts);
    HAS_STOPPED.set(false);
    let globals = it.globals.clone();
    it.library = file.library.clone();
    it.register_items(&file.items, &globals);
    let mut values: Vec<Option<Value>> = Vec::new();
    let mut errors = Vec::new();

    for c in all {
        let env = Scope::new(Some(globals.clone()));
        let is_known = c.is_plain
            && c.uses.iter().all(|n| match &values[*n] {
                Some(v) => {
                    env.define(all[*n].name, Slot::constant(v.clone()));
                    true
                }
                None => false,
            });
        let done = if is_known { it.eval(c.value, &env).map(Some) } else { Ok(None) };
        let (value, error) = match done {
            Ok(value) => (value, None),
            Err(Ctrl::Err(e)) => (None, Some(e)),
            Err(_) => (None, None),
        };
        values.push(value);
        errors.push(error);
    }

    HAS_STOPPED.set(false);
    errors
}

impl<'a> Interp<'a> {
    fn with_facts(world: World, facts: crate::check::Facts) -> Self {
        let mut it = Interp::new(world);
        it.int_ops = facts.int_ops.into_iter().map(|(span, name)| (span, IntType::new(name))).collect();
        it.singles = facts.singles;
        it.doubles = facts.doubles;
        it.durations = facts.durations;
        it.main_types = facts.main;
        it.gives_code = facts.gives_code;
        it.variant_enums = facts.variants;
        it.wrapped_errors = facts.wrapped_errors;
        it.map_entries = facts.map_entries;
        it.map_targets = facts.map_targets;
        it.ordered_updates = facts.ordered_updates;
        it.calls_in_places = facts.calls_in_places;
        it.value_params = facts.value_params.into();
        it.dropped_results = facts.dropped_results;
        it.dropped_closures = facts.dropped_closures;
        it.last_calls = facts.last_calls;
        it.own_names = facts.own_names;
        it.copied_windows = facts.copied_windows;
        it
    }

    pub fn new(world: World) -> Self {
        Interp {
            types: HashMap::new(),
            traits: HashMap::new(),
            clones_by_hand: false,
            globals: Scope::new(None),
            variants: HashMap::new(),
            builtin_types: RefCell::new(HashMap::new()),
            self_ty: Vec::new(),
            calls: 0,
            nested_left: world.max_nested,
            stack_start: stack_place(),
            sides: None,
            world,
            library: Vec::new(),
            stdout_buf: Vec::new(),
            int_ops: HashMap::new(),
            singles: HashSet::new(),
            doubles: HashSet::new(),
            durations: HashSet::new(),
            variant_enums: HashMap::new(),
            wrapped_errors: HashMap::new(),
            map_entries: HashMap::new(),
            map_targets: HashSet::new(),
            ordered_updates: HashSet::new(),
            calls_in_places: HashSet::new(),
            value_params: Rc::default(),
            dropped_results: HashSet::new(),
            last_calls: HashSet::new(),
            own_names: HashSet::new(),
            copied_windows: HashSet::new(),
            is_not_last: false,
            main_types: Vec::new(),
            gives_code: false,
            lent: Lent::default(),
            wants_steps: false,
            named: HashMap::new(),
            dropped_closures: HashSet::new(),
        }
    }

    pub fn write_out(&mut self, s: &str) {
        self.write_bytes(s.as_bytes());
    }

    /// Only the real output takes bytes that aren't text.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        match &mut self.world.out {
            Output::Capture(buf) => buf.push_str(&String::from_utf8_lossy(bytes)),
            Output::Live(write) => write(Stream::Out, &String::from_utf8_lossy(bytes)),
            Output::Stdout => {
                self.stdout_buf.extend(bytes);

                if self.stdout_buf.len() > self.world.kept_bytes {
                    self.flush();
                }
            }
        }
    }

    pub fn write_err(&mut self, s: &str) {
        match &mut self.world.out {
            Output::Capture(buf) => buf.push_str(s),
            Output::Live(write) => write(Stream::Errors, s),
            Output::Stdout => {
                self.flush();
                eprint!("{s}");
            }
        }
    }

    pub fn flush(&mut self) {
        if !self.stdout_buf.is_empty() {
            print_all(&self.stdout_buf);
            self.stdout_buf.clear();
        }
    }

    fn run_file(&mut self, file: &'a File, start: &str) -> Result<i32, RtError> {
        HAS_STOPPED.set(false);
        let globals = self.globals.clone();
        self.library = file.library.clone();
        self.register_items(&file.items, &globals);

        for stmt in &file.items {
            if is_item(stmt) {
                continue;
            }

            match self.exec(stmt, &globals) {
                Ok(()) => {}
                Err(Ctrl::Err(e)) => return Err(e),
                Err(Ctrl::Return(_)) => return Ok(0),
                Err(_) => {}
            }
        }

        let Some(main) = globals.lookup(start) else { return Ok(0) };
        let Value::Func(f) = main.get() else { return Ok(0) };
        let Func::User { def, .. } = &*f else { return Ok(0) };

        let args = self.world.args.clone();

        let argv = match self.main_args(def, &args) {
            Ok(a) => a,
            Err(stop) if stop.is_help => {
                self.write_out(&(stop.text + "\n"));
                return Ok(0);
            }
            Err(stop) => {
                self.write_err(&(stop.text + "\n"));
                return Ok(2);
            }
        };

        let span = def.span.clone();
        // An error with its own `Display` is shown as that text.
        let result = self.apply(&Value::Func(f.clone()), argv, &span).and_then(|v| match &v {
            Value::Variant(var) if var.name == "Err" => {
                let e = var.fields.borrow()[0].clone();
                Ok(Value::variant("Err", vec![self.displayed(e, &span)?]))
            }
            _ => Ok(v),
        });

        match result {
            Ok(v) => match v {
                Value::Variant(var) if var.name == "Err" => {
                    let e = var.fields.borrow()[0].clone();
                    let msg = builtins::display(&e);
                    self.flush();
                    self.write_err(&format!("error: {msg}\n"));
                    Ok(1)
                }
                Value::Variant(var) if self.gives_code => Ok(exit_code(&var.fields.borrow()[0]).into()),
                v if self.gives_code => Ok(exit_code(&v).into()),
                _ => Ok(0),
            },
            Err(Ctrl::Err(mut e)) => {
                e.leave_out_main();
                Err(e)
            }
            Err(_) => Ok(0),
        }
    }

    /// `main`'s parameters are the command line: positional
    /// parameters are arguments, labelled ones are `--flags`.
    fn main_args(&mut self, def: &'a FnDef, args: &[String]) -> Result<Vec<(Option<String>, Value<'a>)>, Stop> {
        let mut out = Vec::new();

        if def.unit_param || def.params.is_empty() {
            return Ok(out);
        }

        // A type that nothing fixes is text, as in a built program.
        let unknown = Ty::Tuple(Vec::new());
        let types: Vec<&Ty> = (0..def.params.len()).map(|i| self.main_types.get(i).unwrap_or(&unknown)).collect();
        let names: Vec<String> =
            def.params.iter().map(|p| p.label.clone().unwrap_or_else(|| crate::print::pat(&p.pat))).collect();
        let is_switch = |p: &Param, ty: &Ty| p.label.is_some() && is_named(ty, "bool");
        let parameters: Vec<_> = (def.params.iter().zip(&names).zip(&types).zip(def.docs.iter().skip(1)))
            .map(|(((p, name), ty), docs)| Parameter {
                name,
                docs,
                is_flag: p.label.is_some(),
                may_be_missing: p.default.is_some() || is_named(ty, "Option"),
                is_switch: is_switch(p, ty),
            })
            .collect();
        let (usage, help) = (usage::usage(&parameters), usage::help(&parameters));
        let texts = Texts { about: &def.docs[0], usage: &usage, help: &help };
        let program = self.world.program.clone();
        let flags: Vec<Flag> =
            (parameters.iter().filter(|p| p.is_flag)).map(|p| Flag { name: p.name, is_switch: p.is_switch }).collect();
        let given = arguments::read(&program, &texts, &flags, args.to_vec())?;
        let usage = || Stop::from(texts.usage(&program));
        let mut pos = given.positional.iter();
        let wrong = |m: String| Stop::from(format!("{m}\n{}", usage().text));

        for ((p, name), ty) in def.params.iter().zip(&names).zip(types) {
            let read = |text: &str, ty: &Ty| parse_arg(text, ty, name).map_err(wrong);

            match &p.label {
                None => match ty {
                    // A Vector takes the arguments that are left.
                    Ty::Con(n, of) if n == "Vector" => {
                        let items = pos.by_ref().map(|text| read(text, &of[0])).collect::<Result<_, _>>()?;
                        out.push((None, Value::list(items)));
                    }
                    _ => {
                        let Some(text) = pos.next() else { return Err(usage()) };
                        out.push((None, read(text, ty)?));
                    }
                },
                Some(label) => match given.flags.iter().rev().find(|f| f.0 == *label).map(|f| &f.1) {
                    Some(None) => out.push((Some(label.clone()), Value::Bool(true))),
                    Some(Some(text)) => out.push((Some(label.clone()), read(text, ty)?)),
                    None if p.default.is_some() => {}
                    None if is_named(ty, "Option") => out.push((Some(label.clone()), Value::none())),
                    None => return Err(usage()),
                },
            }
        }

        Ok(out)
    }

    // ------------------------------------------------------------- items

    pub fn register_items(&mut self, items: &'a [Stmt], env: &Env<'a>) {
        for item in items {
            match item {
                Stmt::Struct(s) => {
                    let ty = Rc::new(TypeInfo {
                        name: s.name.clone(),
                        kind: TypeKind::Struct { fields: s.fields.iter().map(|f| f.0.clone()).collect() },
                        copy: s.deriving.iter().any(|d| d == "Copy"),
                        deriving: s.deriving.clone(),
                        collection: crate::link::collection(s, &self.library),
                        methods: RefCell::new(HashMap::new()),
                        by_hand: Cell::default(),
                        has_destructor: Cell::new(false),
                    });
                    self.types.insert(s.name.clone(), ty);
                }
                Stmt::Enum(e) => {
                    let variants: Vec<VariantInfo> = e
                        .variants
                        .iter()
                        .map(|v| VariantInfo {
                            name: v.name.clone(),
                            arity: match &v.payload {
                                VariantPayload::None => 0,
                                VariantPayload::Tuple(t) => t.len(),
                                VariantPayload::Record(r) => r.len(),
                            },
                            record: match &v.payload {
                                VariantPayload::Record(r) => Some(r.iter().map(|f| f.0.clone()).collect()),
                                _ => None,
                            },
                        })
                        .collect();
                    let ty = Rc::new(TypeInfo {
                        name: e.name.clone(),
                        kind: TypeKind::Enum { variants },
                        copy: e.deriving.iter().any(|d| d == "Copy"),
                        deriving: e.deriving.clone(),
                        collection: None,
                        methods: RefCell::new(HashMap::new()),
                        by_hand: Cell::default(),
                        has_destructor: Cell::new(false),
                    });

                    if let TypeKind::Enum { variants } = &ty.kind {
                        for (i, v) in variants.iter().enumerate() {
                            self.variants.entry(v.name.clone()).or_default().push((ty.clone(), i));
                        }
                    }

                    self.types.insert(e.name.clone(), ty);
                }
                Stmt::Trait(t) => {
                    self.traits.insert(t.name.clone(), t);
                }
                _ => {}
            }
        }

        for item in items {
            if let Stmt::Impl(imp) = item {
                let Some(name) = type_last_name(&imp.ty) else { continue };

                let ty = match self.types.get(&name) {
                    Some(t) => t.clone(),
                    None => self.builtin_type(&name),
                };

                let trait_name = imp.trait_name.as_ref().and_then(type_last_name);

                if trait_name.as_deref() == Some("Drop") {
                    // The library's destructors only free memory, which happens anyway.
                    ty.has_destructor.set(!self.library.iter().any(|r| r.contains(&imp.span.start)));
                    continue;
                }

                for it in &imp.items {
                    if let Stmt::Fns { fns, .. } = it {
                        for f in fns {
                            ty.methods.borrow_mut().insert(f.name.clone(), f);
                        }
                    }
                }

                // A trait's default methods, where the impl doesn't override them.
                if let Some(trait_name) = trait_name {
                    if let Some(tr) = self.traits.get(&trait_name) {
                        for it in &tr.items {
                            if let Stmt::Fns { fns, .. } = it {
                                for f in fns {
                                    ty.methods.borrow_mut().entry(f.name.clone()).or_insert(f);
                                }
                            }
                        }
                    }

                    let mut by_hand = ty.by_hand.get();

                    match trait_name.as_str() {
                        "Eq" => by_hand.eq = Some("eq"),
                        "Ord" => {
                            let has_eq = by_hand.eq.is_some() || ty.deriving.iter().any(|d| d == "Eq");
                            by_hand.eq = if has_eq { by_hand.eq } else { Some("cmp") };
                            by_hand.ord = true;
                        }
                        "Clone" => (by_hand.clone, self.clones_by_hand) = (true, true),
                        _ => {}
                    }

                    ty.by_hand.set(by_hand);
                }
            }
        }

        for item in items {
            if let Stmt::Fns { fns, .. } = item {
                for f in fns {
                    env.define(&f.name, Slot::own(Self::function(f, env)));
                }
            }
        }
    }

    fn function(f: &'a FnDef, env: &Env<'a>) -> Value<'a> {
        Value::Func(Rc::new(Func::User { def: f, env: env.clone(), fallible: fn_is_fallible(f), self_ty: None }))
    }

    pub fn builtin_type(&self, name: &str) -> Rc<TypeInfo<'a>> {
        self.builtin_types
            .borrow_mut()
            .entry(name.to_string())
            .or_insert_with(|| {
                Rc::new(TypeInfo {
                    name: name.to_string(),
                    kind: TypeKind::Builtin,
                    copy: true,
                    deriving: Vec::new(),
                    collection: None,
                    methods: RefCell::new(HashMap::new()),
                    by_hand: Cell::default(),
                    has_destructor: Cell::new(false),
                })
            })
            .clone()
    }

    // ------------------------------------------------------------- statements

    pub fn exec(&mut self, stmt: &'a Stmt, env: &Env<'a>) -> R<'a, ()> {
        match stmt {
            Stmt::Let { pat, value, else_, span, .. } => {
                let (v, at) = self.locate_borrow(value, env)?;

                // `let (name, n) = &mut pair`: both are places in it.
                let in_place = !matches!(pat.kind, PatKind::Bind { .. }) && is_mut_ref(value);
                let v = if in_place { v } else { v.copied() };
                let mut binds = Vec::new();

                if self.match_whole(pat, &v, at, in_place, &mut binds)? {
                    for (n, s) in binds {
                        env.define(&n, s);
                    }

                    Ok(())
                } else if let Some(e) = else_ {
                    self.eval(e, env)?;
                    err(
                        span,
                        "the `else` of a `let … else` must leave the block (`return`, `fail`, `continue` or `break`)",
                    )
                } else {
                    err(&pat.span, format!("the value {} doesn't match this pattern", builtins::debug(&v)))
                }
            }
            Stmt::Fns { fns, .. } => {
                // A local function sees what is there now, and its own group.
                let seen = Scope::seeing(env.clone(), env.vars.borrow().len() + fns.len());

                for f in fns {
                    env.define(&f.name, Slot::own(Self::function(f, &seen)));
                }

                Ok(())
            }
            Stmt::Struct(_) | Stmt::Enum(_) | Stmt::Impl(_) | Stmt::Trait(_) => {
                self.register_items(std::slice::from_ref(stmt), env);
                Ok(())
            }
            Stmt::Const { name, value, .. } => {
                let v = self.eval(value, env)?;
                env.define(name, Slot::constant(v));
                Ok(())
            }
            Stmt::Type(_) | Stmt::Decl { .. } | Stmt::Mod { .. } | Stmt::Use { .. } => Ok(()),
            Stmt::Val(_) | Stmt::Extern(_) => Ok(()),
            Stmt::Assign { target, op, value, span } => {
                if has_index(target) && (op.is_none() || self.ordered_updates.contains(&target.span)) {
                    return self.assign_in_order(target, *op, value, env, span);
                }

                let rhs = self.eval(value, env)?.copied();
                self.assign(target, *op, rhs, None, env, span)
            }
            // `par for` may run its items in any order, so in order is fine.
            Stmt::For { par, mutable, pat, iter, body, span } => {
                self.wants_steps = !par;

                // `for x in &mut xs` is `for mut x in xs`.
                match &iter.kind {
                    ExprKind::Ref { mutable: true, expr } => self.exec_for(true, pat, expr, body, env, span),
                    _ => self.exec_for(*mutable, pat, iter, body, env, span),
                }
            }
            Stmt::While { cond, body, .. } => {
                loop {
                    let c = self.eval(cond, env)?;

                    if !self.truthy(&c, &cond.span)? {
                        break;
                    }

                    match self.eval(body, env) {
                        Ok(_) | Err(Ctrl::Continue) => {}
                        Err(Ctrl::Break) => break,
                        Err(e) => return Err(e),
                    }
                }

                Ok(())
            }
            Stmt::Return { value, guard, .. } => {
                if !self.guard(guard, env)? {
                    return Ok(());
                }

                let v = match value {
                    Some(v) => self.eval(v, env)?,
                    None => Value::Unit,
                };

                Err(Ctrl::Return(v))
            }
            Stmt::Continue { guard, .. } => {
                if self.guard(guard, env)? {
                    Err(Ctrl::Continue)
                } else {
                    Ok(())
                }
            }
            Stmt::Break { guard, .. } => {
                if self.guard(guard, env)? {
                    Err(Ctrl::Break)
                } else {
                    Ok(())
                }
            }
            Stmt::Fail { value, guard, .. } => {
                if !self.guard(guard, env)? {
                    return Ok(());
                }

                let v = self.eval(value, env)?;
                Err(Ctrl::Return(Value::err(v)))
            }
            Stmt::Expr(e) => {
                self.eval(e, env)?;
                Ok(())
            }
        }
    }

    fn guard(&mut self, guard: &'a Option<Expr>, env: &Env<'a>) -> R<'a, bool> {
        match guard {
            None => Ok(true),
            Some(g) => {
                let v = self.eval(g, env)?;
                self.truthy(&v, &g.span)
            }
        }
    }

    fn truthy(&self, v: &Value<'a>, span: &Span) -> R<'a, bool> {
        match v {
            Value::Bool(b) => Ok(*b),
            other => err(span, format!("expected a `bool`, found {}", other.type_name())),
        }
    }

    fn exec_for(
        &mut self,
        by_place: bool,
        pat: &'a Pat,
        iter: &'a Expr,
        body: &'a Expr,
        env: &Env<'a>,
        span: &Span,
    ) -> R<'a, ()> {
        let run = |this: &mut Self, value: Value<'a>, place: Option<(Container<'a>, usize)>| -> R<'a, bool> {
            let scope = Scope::new(Some(env.clone()));
            let mut binds = Vec::new();

            if !this.match_pat(pat, &value, place, by_place, &mut binds)? {
                return err(&pat.span, format!("the value {} doesn't match this pattern", builtins::debug(&value)));
            }

            for (n, s) in binds {
                scope.define(&n, s);
            }

            match this.eval(body, &scope) {
                Ok(_) | Err(Ctrl::Continue) => Ok(true),
                Err(Ctrl::Break) => Ok(false),
                Err(e) => Err(e),
            }
        };

        // Counted here, so that a loop to the largest number of a type works.
        if let ExprKind::Range { start, end, inclusive } = &iter.kind {
            std::mem::take(&mut self.wants_steps);
            let (first, end) = self.bounds(start, end, env, &iter.span)?;
            let Ok(first) = i128::try_from(first) else { return err(&iter.span, TOO_LARGE) };
            // A loop that would count past an `i128` stops long before.
            let end = i128::try_from(end).unwrap_or(if end.is_negative() { i128::MIN } else { i128::MAX });
            let last = if *inclusive { Some(end) } else { end.checked_sub(1) };
            return self.count(first, last, |this, n| run(this, n, None));
        }

        let (it, at) = match by_place && is_place(iter) {
            true => self.locate_change(iter, env)?,
            false => (self.eval(iter, env)?, None),
        };

        if self.indexes_text(&it) {
            let Value::Int(len) = self.call_member(&it, "len", span)? else { unreachable!() };

            for i in 0..len {
                let word = self.index(&it, &Value::Int(i), span, span)?;

                if !run(self, word, None)? {
                    break;
                }
            }

            return Ok(());
        }

        if by_place && self.is_sorted_map(&it) {
            let mut walk = self.items_of(it.clone(), span)?;
            let mut entries = Vec::new();

            while let Some(entry) = self.next_item(&mut walk, span)? {
                entries.push(entry);
            }

            for entry in entries {
                let held = Container::List(Rc::new(RefCell::new(vec![entry.clone()])));
                let goes_on = run(self, entry, Some((held.clone(), 0)));

                // Written back also when the body leaves the loop.
                if let Value::Tuple(entry) = held.get(0) {
                    let (key, value) = (entry.borrow()[0].clone(), entry.borrow()[1].clone());
                    self.sorted_insert(&it, key, value, span)?;
                }

                if !goes_on? {
                    break;
                }
            }

            return Ok(());
        }

        // A walk that is changed goes back to where it came from.
        let at = at.filter(|_| self.has_method(&it, "next"));
        let it = self.items_of(it, span)?;
        // `for mut item in walk` goes on where the last loop stopped.
        let it = if by_place { it } else { it.copied() };

        match it {
            Value::List(list) => {
                let mut i = 0;

                loop {
                    let len = list.borrow().len();

                    if i >= len {
                        break;
                    }

                    let v = list.borrow()[i].clone();
                    let place = if by_place { Some((Container::List(list.clone()), i)) } else { None };

                    if !run(self, v, place)? {
                        break;
                    }

                    i += 1;
                }
            }
            Value::Steps(steps) => {
                while let Some(item) = steps.next(self)? {
                    if !run(self, item, None)? {
                        break;
                    }
                }
            }
            Value::Range(r) => return self.count(r.0, r.1.checked_sub(1), |this, n| run(this, n, None)),
            Value::Map(m) => {
                let entries: Vec<_> =
                    m.borrow().entries.iter().map(|(k, v)| Value::tuple(vec![k.clone(), v.clone()])).collect();
                for (i, e) in entries.into_iter().enumerate() {
                    let held = Container::List(Rc::new(RefCell::new(vec![e.clone()])));
                    let goes_on = run(self, e, by_place.then(|| (held.clone(), 0)));

                    // Written back also when the body leaves the loop.
                    if let (true, Value::Tuple(e)) = (by_place, held.get(0)) {
                        m.borrow_mut().entries[i].1 = e.borrow()[1].clone();
                    }

                    if !goes_on? {
                        break;
                    }
                }
            }
            mut walk if self.has_method(&walk, "next") => {
                let result = loop {
                    let Some(item) = self.next_item(&mut walk, span)? else { break Ok(()) };

                    match run(self, item, None) {
                        Ok(true) => {}
                        Ok(false) => break Ok(()),
                        Err(e) => break Err(e),
                    }
                };

                if let Some(at) = at.filter(|_| !walk.is_shared()) {
                    at.set(walk);
                }

                return result;
            }
            other => return err(&iter.span, format!("can't loop over a {}", other.type_name())),
        }

        Ok(())
    }

    /// Run `body` on the numbers from `first` through `last`, until it says to stop.
    fn count(
        &mut self,
        first: i128,
        last: Option<i128>,
        mut body: impl FnMut(&mut Self, Value<'a>) -> R<'a, bool>,
    ) -> R<'a, ()> {
        let Some(last) = last.filter(|last| first <= *last) else { return Ok(()) };
        let mut n = first;

        while body(self, Value::number(n))? && n < last {
            n += 1;
        }

        Ok(())
    }

    fn bounds(&mut self, start: &'a Expr, end: &'a Expr, env: &Env<'a>, span: &Span) -> R<'a, (Whole, Whole)> {
        let a = self.eval(start, env)?;
        let b = self.eval(end, env)?;

        match (a.as_whole(), b.as_whole()) {
            (Some(a), Some(b)) => Ok((a, b)),
            _ => err(span, format!("a range needs integers, found {} and {}", a.type_name(), b.type_name())),
        }
    }

    /// A range that the step `name` follows, where that is different from a range alone.
    fn range_before(&mut self, e: &'a Expr, name: Option<&str>, env: &Env<'a>) -> R<'a, Option<Value<'a>>> {
        let (ExprKind::Range { start, end, inclusive }, Some(name)) = (&e.kind, name) else { return Ok(None) };
        let is_backwards = name == "reversed";

        if *inclusive != is_backwards || !gives_steps(name) {
            return Ok(None);
        }

        std::mem::take(&mut self.wants_steps);
        let (a, b) = self.bounds(start, end, env, &e.span)?;
        let (a, b) = (i128::try_from(a).ok(), i128::try_from(b).ok());

        // As in a loop, the end of `(0..=255).reversed` can be the largest number of a type.
        let end = if is_backwards { b.and_then(|b| b.checked_add(1)) } else { b };

        match (a, end) {
            (Some(a), Some(end)) => Ok(Some(Value::range(a, end))),
            // Nobody gets to the end of `0..u128.MAX`, not even with `skip`.
            (Some(a), None) if !is_backwards && i128::MAX - a.max(0) > 1 << 100 => Ok(Some(Value::range(a, i128::MAX))),
            _ => err(&e.span, TOO_LARGE),
        }
    }

    /// `place = value`, where the place has an index. As in a built program, its indices come
    /// first, then the value, and only then the place. A Map comes before its key.
    fn assign_in_order(
        &mut self,
        target: &'a Expr,
        op: Option<BinOp>,
        value: &'a Expr,
        env: &Env<'a>,
        span: &Span,
    ) -> R<'a, ()> {
        let (base, idx) = match &target.kind {
            ExprKind::Index(base, idx) => (base, Some(idx)),
            ExprKind::Field(base, _) => (base, None),
            ExprKind::Ref { expr, .. } | ExprKind::Unsafe(expr) => {
                return self.assign_in_order(expr, op, value, env, span)
            }
            _ => unreachable!("it has an index"),
        };

        // Nobody can tell when a variable is read, so that needs no look at its type.
        if let (Some(idx), Some(at)) = (idx, variable(base, env)) {
            let index = self.eval(idx, env)?.deep_clone();
            let new = self.eval(value, env)?.copied();
            return self.assign(target, op, new, Some((at.get(), index)), env, span);
        }

        let is_map = self.map_targets.contains(&target.span);

        if let Some(idx) = idx.filter(|_| is_map || !has_index(base)) {
            let (mut keys, mut path) = (Vec::new(), Path::default());
            let is_entry = self.is_entry(base);
            // An entry of another Map is only made once the value is there.
            let map = if is_map && !is_entry && op.is_none() { Some(self.eval(base, env)?) } else { None };

            if map.is_none() {
                self.keys_before(base, env, &mut keys, &mut path.indices)?;
            }

            // The value may change the variable that the index came from.
            let index = self.eval(idx, env)?.deep_clone();
            let new = self.eval(value, env)?.copied();
            let mut known = Known { keys: keys.into_iter(), path };
            let of = map.map_or_else(|| self.holder(base, env, &mut known), Ok)?;
            return self.assign(target, op, new, Some((of, index)), env, span);
        }

        let mut path = Path::default();
        self.indices(target, env, &mut path.indices)?;
        let new = self.eval(value, env)?.copied();
        let (of, _) = self.follow(base, env, &mut path)?;
        let index = path.indices.pop().unwrap_or(Value::Unit);
        self.assign(target, op, new, Some((of, index)), env, span)
    }

    /// The indices that `follow` passes on its way to a place, from left to right.
    fn indices(&mut self, place: &'a Expr, env: &Env<'a>, all: &mut Vec<Value<'a>>) -> R<'a, ()> {
        match &place.kind {
            ExprKind::Field(..) if self.calls_in_places.contains(&place.span) => Ok(()),
            ExprKind::Field(base, _) | ExprKind::Ref { expr: base, .. } | ExprKind::Unsafe(base) => {
                self.indices(base, env, all)
            }
            ExprKind::Index(base, idx) if !matches!(idx.kind, ExprKind::Range { .. }) => {
                self.indices(base, env, all)?;
                all.push(self.eval(idx, env)?.deep_clone());
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// What `m[k] op= rhs` starts with if the key is new.
    fn first_value(&self, rhs: &Value<'a>, span: &Span) -> Value<'a> {
        let is_duration = |t: &&Rc<TypeInfo<'a>>| crate::link::is_duration(&t.name);

        match self.types.values().find(is_duration).filter(|_| self.durations.contains(span)) {
            Some(ty) => Value::Struct(Rc::new(Obj { ty: ty.clone(), fields: RefCell::new(vec![Value::Int(0)]) })),
            None => builtins::zero_like(rhs),
        }
    }

    /// `target op= rhs`. `found` has what the target is a part of, and its index, if they
    /// are known already.
    fn assign(
        &mut self,
        target: &'a Expr,
        op: Option<BinOp>,
        rhs: Value<'a>,
        found: Option<(Value<'a>, Value<'a>)>,
        env: &Env<'a>,
        span: &Span,
    ) -> R<'a, ()> {
        let combine = |this: &mut Self, old: Value<'a>| -> R<'a, Value<'a>> {
            match op {
                None => Ok(rhs.clone()),
                Some(op) => builtins::binop(this, op, old, rhs.clone(), span),
            }
        };

        match &target.kind {
            ExprKind::Name(n) => {
                let Some(slot) = env.lookup(n) else { return err(&target.span, format!("`{n}` is not defined")) };
                let new = combine(self, slot.get())?;
                slot.set(new);
                Ok(())
            }
            ExprKind::Field(base, field) => {
                let b = match found {
                    Some((b, _)) => b,
                    None => self.eval(base, env)?,
                };

                match &b {
                    Value::Struct(o) => {
                        let TypeKind::Struct { fields } = &o.ty.kind else { unreachable!() };
                        let Some(i) = fields.iter().position(|f| f == field) else {
                            return err(&target.span, format!("`{}` has no field `{field}`", o.ty.name));
                        };
                        let old = o.fields.borrow()[i].clone();
                        let new = combine(self, old)?;
                        o.fields.borrow_mut()[i] = new;
                        Ok(())
                    }
                    Value::Tuple(t) => {
                        let Ok(i) = field.parse::<usize>() else { unreachable!("the checker knows its parts") };
                        let old = t.borrow()[i].clone();
                        let new = combine(self, old)?;
                        t.borrow_mut()[i] = new;
                        Ok(())
                    }
                    other => err(&target.span, format!("can't assign to a field of a {}", other.type_name())),
                }
            }
            ExprKind::Index(base, idx) => {
                let (b, i) = match found {
                    Some(found) => found,
                    None => (self.holder(base, env, &mut Known::default())?, self.eval(idx, env)?),
                };

                match &b {
                    Value::List(list) => {
                        let n = builtins::index_of(&i, list.borrow().len(), &idx.span)?;
                        let old = list.borrow()[n].clone();
                        let new = combine(self, old)?;
                        list.borrow_mut()[n] = new;
                        Ok(())
                    }
                    Value::Map(m) => {
                        // `m[k] op= v` inserts the default first.
                        let Some(key) = i.key() else { return err(&idx.span, "this value can't be a map key") };
                        let old = m.borrow().get(&key).cloned();

                        let old = match (old, op) {
                            (Some(v), _) => v,
                            (None, None) => Value::Unit,
                            (None, Some(_)) => self.first_value(&rhs, span),
                        };

                        let new = combine(self, old)?;
                        // The key is borrowed: the map builds its own.
                        let own = if m.borrow().get(&key).is_some() { i } else { i.deep_clone() };
                        m.borrow_mut().insert(key, own, new);
                        Ok(())
                    }
                    Value::Struct(_) if self.has_method(&b, "index_place") => {
                        let slot = self.index_place(&b, &i, span)?;
                        slot.set(combine(self, slot.get())?);
                        Ok(())
                    }
                    // A SortedMap inserts a missing key.
                    Value::Struct(_) => {
                        let old = match op {
                            Some(_) => self.sorted_get(&b, &i, span)?.unwrap_or_else(|| self.first_value(&rhs, span)),
                            None => Value::Unit,
                        };

                        let new = combine(self, old)?;
                        self.sorted_insert(&b, i, new, span)
                    }
                    other => err(&target.span, format!("can't index into a {}", other.type_name())),
                }
            }
            ExprKind::Unary(UnOp::Deref, inner) if op.is_some() => {
                let p = self.eval(inner, env)?;

                if !matches!(p, Value::Ptr(..)) {
                    return self.assign(inner, op, rhs, None, env, span);
                }

                let new = combine(self, builtins::read_slot(&p, span)?)?;
                builtins::write_slot(&p, new, span)
            }
            ExprKind::Unary(UnOp::Deref, inner) => {
                // `*self = …`: whoever lent the value must see the new one.
                let old = self.eval(inner, env)?;

                if matches!(old, Value::Ptr(..)) {
                    return builtins::write_slot(&old, rhs, span);
                }

                if !old.replace(&rhs) {
                    return self.assign(inner, op, rhs, None, env, span);
                }

                Ok(())
            }
            ExprKind::Ref { expr: inner, .. } | ExprKind::Unsafe(inner) => self.assign(inner, op, rhs, None, env, span),
            _ => err(&target.span, "this can't be assigned to"),
        }
    }

    // ------------------------------------------------------------- patterns

    /// Match `v` against `pat`, collecting bindings. `place` is where `v`
    /// lives when it was reached through `&mut`.
    pub fn match_pat(
        &mut self,
        pat: &'a Pat,
        v: &Value<'a>,
        place: Option<(Container<'a>, usize)>,
        mutable: bool,
        binds: &mut Vec<(String, Slot<'a>)>,
    ) -> R<'a, bool> {
        if let Value::Lent(at) = v {
            if let PatKind::Bind { name, .. } = &pat.kind {
                binds.push((name.clone(), (**at).clone()));
                return Ok(true);
            }

            return self.match_whole(pat, &at.get(), Some((**at).clone()), true, binds);
        }

        match &pat.kind {
            PatKind::Wild => Ok(true),
            PatKind::Bind { name, .. } => {
                let mutable = mutable && !self.own_names.contains(&pat.span);
                binds.push((name.clone(), bound(v, place, mutable)));
                Ok(true)
            }
            PatKind::Unit => Ok(matches!(v, Value::Unit)),
            PatKind::Lit(e) => {
                let lit = self.eval(e, &self.globals.clone())?;
                builtins::values_eq(self, &lit, v, &pat.span)
            }
            PatKind::Range { start, end, inclusive } => {
                let env = self.globals.clone();
                let (start, end) = (self.eval(start, &env)?, self.eval(end, &env)?);
                let from_start = builtins::compare(self, &start, v, &pat.span)?;
                let to_end = builtins::compare(self, v, &end, &pat.span)?;
                Ok(from_start.is_le() && if *inclusive { to_end.is_le() } else { to_end.is_lt() })
            }
            PatKind::Tuple(items) => {
                let Value::Tuple(t) = v else { return Ok(false) };
                let parts = t.borrow().clone();

                if parts.len() != items.len() {
                    return Ok(false);
                }

                for (i, (p, x)) in items.iter().zip(&parts).enumerate() {
                    if !self.match_pat(p, x, Some((Container::Tuple(t.clone()), i)), mutable, binds)? {
                        return Ok(false);
                    }
                }

                Ok(true)
            }
            PatKind::Variant { name, args, record, .. } => match v {
                Value::Variant(var) => {
                    if &var.name != name {
                        return Ok(false);
                    }

                    let fields = var.fields.borrow().clone();

                    if let Some((rec, _rest)) = record {
                        let names = var.field_names.clone().unwrap_or_default();

                        for (fname, p) in rec {
                            let Some(i) = names.iter().position(|n| n == fname) else { return Ok(false) };
                            let pl = Some((Container::Variant(var.clone()), i));

                            if !self.match_pat(p, &fields[i], pl, mutable, binds)? {
                                return Ok(false);
                            }
                        }

                        return Ok(true);
                    }

                    if !args.is_empty() && args.len() != fields.len() {
                        return err(
                            &pat.span,
                            format!("`{name}` holds {} values, but the pattern names {}", fields.len(), args.len()),
                        );
                    }

                    for (i, (p, x)) in args.iter().zip(fields.iter()).enumerate() {
                        let pl = Some((Container::Variant(var.clone()), i));

                        if !self.match_pat(p, x, pl, mutable, binds)? {
                            return Ok(false);
                        }
                    }

                    Ok(true)
                }
                Value::Struct(o) if &o.ty.name == name => {
                    let Some((rec, _)) = record else { return Ok(args.is_empty()) };
                    self.match_struct_fields(o, rec, mutable, binds)
                }
                Value::Bool(b) => Ok((name == "True" && *b) || (name == "False" && !*b)),
                _ => Ok(false),
            },
            PatKind::Struct { fields, .. } => match v {
                Value::Struct(o) => self.match_struct_fields(o, fields, mutable, binds),
                Value::Variant(var) if var.field_names.is_some() => {
                    let names = var.field_names.clone().unwrap();
                    let vals = var.fields.borrow().clone();

                    for (fname, p) in fields {
                        let Some(i) = names.iter().position(|n| n == fname) else { return Ok(false) };

                        if !self.match_pat(p, &vals[i], Some((Container::Variant(var.clone()), i)), mutable, binds)? {
                            return Ok(false);
                        }
                    }

                    Ok(true)
                }
                _ => Ok(false),
            },
            PatKind::Slice { before, rest, after } => {
                let Value::List(list) = v else { return Ok(false) };
                let items = list.borrow().clone();
                let n = items.len();
                let fixed = before.len() + after.len();

                if (rest.is_none() && n != fixed) || n < fixed {
                    return Ok(false);
                }

                for (i, p) in before.iter().enumerate() {
                    if !self.match_pat(p, &items[i], Some((Container::List(list.clone()), i)), mutable, binds)? {
                        return Ok(false);
                    }
                }

                for (j, p) in after.iter().enumerate() {
                    let i = n - after.len() + j;

                    if !self.match_pat(p, &items[i], Some((Container::List(list.clone()), i)), mutable, binds)? {
                        return Ok(false);
                    }
                }

                if let Some(Rest { name: Some(name), .. }) = rest {
                    let middle = items[before.len()..n - after.len()].iter().map(Value::copied).collect();
                    binds.push((name.clone(), Slot::own(Value::list(middle))));
                }

                Ok(true)
            }
            PatKind::Or(alts) => {
                for alt in self.sides_of(alts) {
                    let mut trial = Vec::new();

                    if self.match_pat(alt, v, place.clone(), mutable, &mut trial)? {
                        binds.extend(trial);
                        return Ok(true);
                    }
                }

                Ok(false)
            }
            PatKind::As(inner, name) => {
                if self.match_pat(inner, v, place.clone(), mutable, binds)? {
                    binds.push((name.clone(), bound(v, place, mutable)));
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
        }
    }

    /// The same for `let n = &mut x`, `if let` and `match`. `at` is the place of the whole value, which a
    /// name for all of it stands for.
    fn match_whole(
        &mut self,
        pat: &'a Pat,
        v: &Value<'a>,
        at: Option<Slot<'a>>,
        mutable: bool,
        binds: &mut Vec<(String, Slot<'a>)>,
    ) -> R<'a, bool> {
        let Some(at) = at else { return self.match_pat(pat, v, None, mutable, binds) };

        match &pat.kind {
            PatKind::Bind { name, mutable: false } => {
                binds.push((name.clone(), at));
                Ok(true)
            }
            PatKind::As(inner, name) => {
                let fits = self.match_whole(inner, v, Some(at.clone()), mutable, binds)?;

                if fits {
                    binds.push((name.clone(), at));
                }

                Ok(fits)
            }
            PatKind::Or(alts) => {
                for alt in self.sides_of(alts) {
                    let mut trial = Vec::new();

                    if self.match_whole(alt, v, Some(at.clone()), mutable, &mut trial)? {
                        binds.extend(trial);
                        return Ok(true);
                    }
                }

                Ok(false)
            }
            _ => self.match_pat(pat, v, None, mutable, binds),
        }
    }

    /// All sides of a `|`, or the one that it is the turn of.
    fn sides_of(&mut self, alts: &'a [Pat]) -> &'a [Pat] {
        let Some(sides) = &mut self.sides else { return alts };
        let at = sides.next(alts.len());
        &alts[at..=at]
    }

    fn match_struct_fields(
        &mut self,
        o: &Rc<Obj<'a>>,
        rec: &'a [(String, Pat)],
        mutable: bool,
        binds: &mut Vec<(String, Slot<'a>)>,
    ) -> R<'a, bool> {
        let TypeKind::Struct { fields } = &o.ty.kind else { return Ok(false) };
        let vals = o.fields.borrow().clone();

        for (fname, p) in rec {
            let Some(i) = fields.iter().position(|f| f == fname) else {
                return err(&p.span, format!("`{}` has no field `{fname}`", o.ty.name));
            };

            if !self.match_pat(p, &vals[i], Some((Container::Struct(o.clone()), i)), mutable, binds)? {
                return Ok(false);
            }
        }

        Ok(true)
    }

    // ------------------------------------------------------------- expressions

    #[inline(always)]
    pub fn eval(&mut self, e: &'a Expr, env: &Env<'a>) -> R<'a, Value<'a>> {
        self.goes_in(EXPRESSION_COST, &e.span)?;
        let result = self.eval_inside(e, env);
        self.nested_left += EXPRESSION_COST;
        result
    }

    /// Counts how much of the stack is in use, and stops before its end.
    fn goes_in(&mut self, cost: usize, span: &Span) -> R<'a, ()> {
        if self.nested_left < cost {
            return self.too_deep(span);
        }

        self.nested_left -= cost;
        Ok(())
    }

    #[cold]
    fn too_deep(&self, span: &Span) -> R<'a, ()> {
        err(span, stack_is_full(self.calls))
    }

    fn eval_inside(&mut self, e: &'a Expr, env: &Env<'a>) -> R<'a, Value<'a>> {
        let wants_steps = std::mem::take(&mut self.wants_steps);

        match &e.kind {
            ExprKind::Unit => Ok(Value::Unit),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::Int(n, _) => Ok(Value::whole(*n)),
            ExprKind::Float(_, f, _) if self.singles.contains(&e.span) => Ok(Value::Single(*f)),
            ExprKind::Float(f, ..) => Ok(Value::Float(*f)),
            // `byte == '*'`
            ExprKind::Char(c) if self.int_ops.contains_key(&e.span) => Ok(Value::whole(u32::from(*c))),
            ExprKind::Char(c) => Ok(Value::Char(*c)),
            ExprKind::Str(parts) => Ok(Value::str(self.interpolate(parts, env)?)),
            ExprKind::Tagged { tag, .. } => err(
                &e.span,
                format!("the tag `{tag}` needs the standard library, which the interpreter doesn't have yet"),
            ),
            ExprKind::Bytes(b) => Ok(Value::list(b.iter().map(|&x| Value::Int(x as i64)).collect())),
            ExprKind::Name(n) => self.lookup_name(n, &e.span, env),
            ExprKind::Variant(name) => self.variant_value(name, &e.span),
            ExprKind::Field(base, name) => {
                let (v, at, _) = self.field(e, base, name, env, wants_steps)?;
                Ok(if is_const(&at) { v.deep_clone() } else { v })
            }
            ExprKind::Call(f, args) => {
                let (callee, receiver) = match &f.kind {
                    ExprKind::Field(base, name) => {
                        let (callee, _, receiver) = self.field(f, base, name, env, false)?;
                        (callee, receiver)
                    }
                    _ => (self.eval(f, env)?, None),
                };

                if let (true, [what]) = (is_builtin(&callee, "assert"), args.as_slice()) {
                    self.assert(&what.value, env)?;
                    return Ok(Value::Unit);
                }

                if let (true, [place, value]) = (is_builtin(&callee, "replace"), args.as_slice()) {
                    return self.replace(&place.value, &value.value, env);
                }

                if let (Value::Func(f), [arg]) = (&callee, args.as_slice()) {
                    if let (Func::Bound { recv, method }, ExprKind::Str(parts)) = (&**f, &arg.value.kind) {
                        if matches!(&**method, Func::User { def, .. } if def.name == "push") && self.indexes_text(recv)
                        {
                            return self.push_text(recv, parts, env, &e.span);
                        }
                    }
                }

                let takes_items = takes_items(&callee);
                let mut argv = Vec::with_capacity(args.len());
                // Where the `&mut` arguments live.
                let mut places = Vec::new();
                // `Some &mut x` keeps the place of `x`.
                let is_variant = matches!(&callee, Value::Func(f) if matches!(**f, Func::VariantCtor { .. }));

                for (i, a) in args.iter().enumerate() {
                    self.wants_steps = takes_items;

                    let (v, at) = match &a.value.kind {
                        ExprKind::Ref { mutable: true, expr } => self.locate_change(expr, env)?,
                        ExprKind::Name(_) | ExprKind::Field(..) | ExprKind::Index(..) => {
                            let (v, at) = self.locate(&a.value, env)?;
                            (if is_const(&at) { const_argument(v, &callee, args, i) } else { v }, None)
                        }
                        _ => (self.eval(&a.value, env)?, None),
                    };

                    if let (true, Some(at)) = (is_variant, &at) {
                        argv.push((a.label.clone(), Value::Lent(Rc::new(at.clone()))));
                        continue;
                    }

                    places.extend(at.map(|at| (i, at)));
                    let mut v = v.copied();

                    if takes_items {
                        v = self.as_items(v, &a.value.span)?;
                    }

                    argv.push((a.label.clone(), v));
                }

                // `x.pow 2` has its type at `x.pow`.
                let at = if self.int_ops.contains_key(&f.span) { &f.span } else { &e.span };
                self.note_last(at, receiver.iter().chain(places.iter().map(|p| &p.1)));

                let r = match self.apply_step(&callee, argv, at) {
                    Err(Ctrl::Again(next)) => return next.with(receiver, places),
                    // An error marks the whole call, as in a built program.
                    Err(Ctrl::Err(why)) if why.span == f.span => {
                        return Err(Ctrl::Err(RtError { span: e.span.clone(), ..why }));
                    }
                    r => r?,
                };

                let r = if wants_steps { r } else { self.collected(r)? };
                // `NAMES.get 0`
                let r = if is_const(&receiver) { r.deep_clone() } else { r };

                if let Some(Slot::Part(part)) = &receiver {
                    part.write();
                }

                self.give_back(receiver, args.iter().map(|a| a.label.as_deref()), places);
                Ok(r)
            }
            ExprKind::Binary(BinOp::Pipe, a, b) => {
                let Some((it, name, body)) = method_step(b) else {
                    return self.eval_binary(BinOp::Pipe, a, b, env, &e.span);
                };
                self.wants_steps = name.is_some_and(takes_steps);
                let (v, at) = match self.range_before(a, name, env)? {
                    Some(range) => (range, None),
                    None => self.locate_borrow(a, env)?,
                };
                let scope = Scope::new(Some(env.clone()));
                scope.define(it, at.unwrap_or_else(|| Slot::own(v.copied())));
                self.wants_steps = wants_steps;
                self.eval(body, &scope)
            }
            ExprKind::Binary(op, a, b) => self.eval_binary(*op, a, b, env, &e.span),
            ExprKind::Unary(op, a) => {
                let v = self.eval(a, env)?;

                if let (UnOp::Neg | UnOp::Not, Value::Lanes(l)) = (op, &v) {
                    return builtins::lanes::each(l, |x| self.eval_prefix(*op, x, &e.span));
                }

                self.eval_prefix(*op, &v, &e.span)
            }
            ExprKind::Closure { .. } | ExprKind::Function(_) => Ok(self.closure(e, Scope::new(Some(env.clone())))),
            ExprKind::Move(inner) if matches!(inner.kind, ExprKind::Closure { .. } | ExprKind::Function(_)) => {
                let own = self.own_copies(inner, env);
                Ok(self.closure(inner, own))
            }
            ExprKind::Ref { mutable: false, expr } => Ok(self.locate(expr, env)?.0),
            ExprKind::Ref { expr, .. }
            | ExprKind::Dyn(expr)
            | ExprKind::Move(expr)
            | ExprKind::Unsafe(expr)
            | ExprKind::Await(expr) => self.eval(expr, env),
            ExprKind::Index(base, idx) => {
                let (b, at) = self.locate(base, env)?;
                let i = self.places(&b, idx, env)?;
                let item = self.index(&b, &i, &e.span, &idx.span)?;
                Ok(if is_const(&at) { item.deep_clone() } else { item })
            }
            ExprKind::Tuple(items) => {
                let mut out = Vec::with_capacity(items.len());

                for i in items {
                    out.push(self.eval(i, env)?.copied());
                }

                Ok(Value::tuple(out))
            }
            ExprKind::Array(items) => {
                let mut out = Vec::with_capacity(items.len());

                for i in items {
                    out.push(self.eval(i, env)?.copied());
                }

                Ok(Value::list(out))
            }
            ExprKind::Struct { name, fields } => self.eval_struct(name, fields, env, &e.span),
            ExprKind::RecordUpdate { base, fields } => {
                let b = self.eval(base, env)?;
                let Value::Struct(o) = &b else {
                    return err(&e.span, format!("`with` needs a struct, found {}", b.type_name()));
                };
                let TypeKind::Struct { fields: names } = &o.ty.kind else { unreachable!() };
                let ty = &o.ty;
                let mut new = Vec::new();

                for (fname, fe) in fields {
                    let Some(i) = names.iter().position(|n| n == fname) else {
                        return err(&fe.span, format!("`{}` has no field `{fname}`", o.ty.name));
                    };
                    new.push((i, self.eval(fe, env)?.copied()));
                }

                // A new field can change the old record first.
                let now = read_place(base, env);
                let o = if let Some(Value::Struct(now)) = &now { now } else { o };
                let mut vals: Vec<Value> = o.fields.borrow().iter().map(|v| v.copied()).collect();
                new.into_iter().for_each(|(i, v)| vals[i] = v);
                Ok(Value::Struct(Rc::new(Obj { ty: ty.clone(), fields: RefCell::new(vals) })))
            }
            ExprKind::If { cond, then, else_ } => {
                let c = self.eval(cond, env)?;

                match (self.truthy(&c, &cond.span)?, else_) {
                    (true, Some(_)) => self.eval(then, env),
                    (false, Some(e)) => self.eval(e, env),
                    (true, None) => self.eval(then, env).map(|_| Value::Unit),
                    (false, None) => Ok(Value::Unit),
                }
            }
            ExprKind::IfLet { pat, value, then, else_ } => {
                let (v, at) = self.locate_borrow(value, env)?;
                let mut binds = Vec::new();

                if self.match_whole(pat, &v, at, is_mut_ref(value), &mut binds)? {
                    let scope = Scope::new(Some(env.clone()));

                    for (n, s) in binds {
                        scope.define(&n, s);
                    }

                    let given = self.eval(then, &scope)?;
                    Ok(if else_.is_some() { given } else { Value::Unit })
                } else if let Some(e) = else_ {
                    self.eval(e, env)
                } else {
                    Ok(Value::Unit)
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                let (v, at) = self.locate_borrow(scrutinee, env)?;
                self.eval_arms(arms, &v, at, is_mut_ref(scrutinee), env, &e.span)
            }
            ExprKind::Block(stmts) => {
                let scope = Scope::new(Some(env.clone()));
                self.eval_block(stmts, &scope)
            }
            ExprKind::Try { expr, label } => {
                let v = self.eval(expr, env)?;
                self.try_value(v, label.as_ref(), env, &e.span)
            }
            ExprKind::Range { start, end, inclusive } => {
                let (a, mut b) = self.bounds(start, end, env, &e.span)?;
                let largest = self.int_ops.get(&e.span).map(|t| crate::check::int_range(t.name).1);

                // As in a built program, a range holds the first number past its end.
                if *inclusive && Some(b) == largest {
                    return err(&e.span, PAST_ITS_TYPE);
                }

                if *inclusive {
                    let Some(next) = i128::try_from(b).ok().and_then(|b| b.checked_add(1)) else {
                        return err(&e.span, TOO_LARGE);
                    };
                    b = next.into();
                }

                match (i128::try_from(a), i128::try_from(b)) {
                    (Ok(a), Ok(b)) => Ok(Value::range(a, b)),
                    _ => err(&e.span, TOO_LARGE),
                }
            }
            ExprKind::End => err(&e.span, "only a Vector has an end"),
            ExprKind::Exit(code) => {
                let code = self.eval(code, env)?;
                exit(&e.span, exit_code(&code))
            }
            ExprKind::Todo => err(&e.span, "reached an unfinished part of the program (`...` or `???`)"),
        }
    }

    pub fn eval_block(&mut self, stmts: &'a [Stmt], scope: &Env<'a>) -> R<'a, Value<'a>> {
        let mut last = Value::Unit;

        for (i, s) in stmts.iter().enumerate() {
            if i + 1 == stmts.len() {
                if let Stmt::Expr(e) = s {
                    last = self.eval(e, scope)?;
                    continue;
                }
            }

            self.exec(s, scope)?;
        }

        Ok(last)
    }

    fn eval_arms(
        &mut self,
        arms: &'a [Arm],
        v: &Value<'a>,
        at: Option<Slot<'a>>,
        mutable: bool,
        env: &Env<'a>,
        span: &Span,
    ) -> R<'a, Value<'a>> {
        for arm in arms {
            let mut sides = arm.guard.as_ref().map(|_| Sides::default());

            loop {
                let mut binds = Vec::new();
                let outside = std::mem::replace(&mut self.sides, sides.take());
                let fits = self.match_whole(&arm.pat, v, at.clone(), mutable, &mut binds);
                sides = std::mem::replace(&mut self.sides, outside);

                if fits? {
                    let scope = Scope::new(Some(env.clone()));

                    for (n, s) in binds {
                        scope.define(&n, s);
                    }

                    let is_it = match &arm.guard {
                        Some(g) => {
                            let gv = self.eval(g, &scope)?;
                            self.truthy(&gv, &g.span)?
                        }
                        None => true,
                    };

                    if is_it {
                        return self.eval(&arm.body, &scope);
                    }
                }

                if !sides.as_mut().is_some_and(Sides::go_on) {
                    break;
                }
            }
        }

        err(span, format!("no arm matches {} (the checker will report this as `non-exhaustive`)", builtins::debug(v)))
    }

    fn try_value(&mut self, v: Value<'a>, label: Option<&'a TryLabel>, env: &Env<'a>, span: &Span) -> R<'a, Value<'a>> {
        let Value::Variant(var) = &v else {
            return err(span, format!("`try` needs a Result or an Option, found {}", v.type_name()));
        };

        let failure = match var.name.as_str() {
            "Ok" | "Some" => return Ok(var.fields.borrow()[0].read()),
            "Err" => Some(var.fields.borrow()[0].clone()),
            "None" => None,
            _ => return err(span, format!("`try` needs a Result or an Option, found {}", v.type_name())),
        };

        let returned = match (label, failure) {
            (Some(TryLabel::Error(e)), _) => Value::err(self.eval(e, env)?),
            (None, Some(e)) => Value::err(self.convert_error(e, span)),
            (None, None) => Value::none(),
            (Some(TryLabel::Context(c)), failure) => {
                let ctx = self.eval(c, env)?;
                let ctx = builtins::display(&self.displayed(ctx, span)?);

                match failure {
                    Some(e) => {
                        let e = self.displayed(e, span)?;
                        Value::err(Value::str(format!("{ctx}: {}", builtins::display(&e))))
                    }
                    None => Value::err(Value::str(ctx)),
                }
            }
            (Some(TryLabel::Variant { name, payload }), failure) => {
                let payload = match (payload, failure) {
                    (Some(p), _) => vec![self.eval(p, env)?],
                    (None, Some(e)) => vec![e],
                    (None, None) => vec![],
                };

                let ctor = self.variant_value(name, span)?;

                let wrapped = match ctor {
                    Value::Func(_) => self.apply(&ctor, payload.into_iter().map(|p| (None, p)).collect(), span)?,
                    v => v,
                };

                Value::err(wrapped)
            }
        };

        Err(Ctrl::Return(returned))
    }

    /// `try` wraps an error if the function returns an enum with a `from` variant for it.
    fn convert_error(&self, e: Value<'a>, span: &Span) -> Value<'a> {
        let Some((of, variant)) = self.wrapped_errors.get(span) else { return e };

        Value::Variant(Rc::new(VariantVal {
            ty: self.types.get(of).cloned(),
            name: variant.clone(),
            fields: RefCell::new(vec![e]),
            field_names: None,
        }))
    }

    fn eval_prefix(&mut self, op: UnOp, v: &Value<'a>, span: &Span) -> R<'a, Value<'a>> {
        match (op, v) {
            (UnOp::Neg | UnOp::Not, Value::Int(_) | Value::Large(_)) => {
                let n = v.as_whole().expect("a whole number");
                let ty = self.int_ops.get(span).map_or_else(|| builtins::some_int_type(&[n]), |t| t.name);
                let r = if op == UnOp::Neg { builtins::int_neg(n, ty) } else { builtins::int_not(n, ty) };

                match r {
                    Some(n) => Ok(Value::whole(n)),
                    None => err(span, builtins::negation_overflow(ty)),
                }
            }
            (UnOp::Neg, Value::Float(f)) => Ok(Value::Float(-f)),
            (UnOp::Neg, Value::Single(f)) => Ok(Value::Single(-f)),
            (UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            (UnOp::Deref, Value::Ptr(..)) => builtins::read_slot(v, span),
            (UnOp::Deref, _) => Ok(v.clone()),
            (op, v) => {
                err(span, format!("`{}` doesn't apply to a {}", if op == UnOp::Neg { "-" } else { "!" }, v.type_name()))
            }
        }
    }

    fn eval_binary(&mut self, op: BinOp, a: &'a Expr, b: &'a Expr, env: &Env<'a>, span: &Span) -> R<'a, Value<'a>> {
        match op {
            BinOp::Pipe => {
                // `x |> f a` means `f x a`: the value becomes the first
                // argument. `x |> try f` applies, then `try`.
                let (lhs, at) = match &a.kind {
                    ExprKind::Ref { mutable: true, expr } => self.locate_change(expr, env)?,
                    _ => (self.eval(a, env)?, None),
                };

                let mut places: Vec<_> = at.map(|at| (0, at)).into_iter().collect();

                let (step, label) = match &b.kind {
                    ExprKind::Try { expr, label } => (&**expr, Some(label.as_ref())),
                    _ => (b, None),
                };

                let (callee, mut argv) = match &step.kind {
                    ExprKind::Call(f, args) => {
                        let callee = self.eval(f, env)?;
                        let mut argv = Vec::with_capacity(args.len() + 1);

                        for (i, a) in args.iter().enumerate() {
                            let (v, at) = match &a.value.kind {
                                ExprKind::Ref { mutable: true, expr } => self.locate_change(expr, env)?,
                                _ => (self.eval(&a.value, env)?, None),
                            };

                            places.extend(at.map(|at| (i + 1, at)));
                            argv.push((a.label.clone(), v.copied()));
                        }

                        (callee, argv)
                    }
                    _ => (self.eval(step, env)?, Vec::new()),
                };

                argv.insert(0, (None, lhs.copied()));
                self.note_last(span, places.iter().map(|p| &p.1));

                let r = match self.apply(&callee, argv, span) {
                    Err(Ctrl::Again(next)) => return next.with(None, places),
                    r => r?,
                };

                let args = match &step.kind {
                    ExprKind::Call(_, args) => args.as_slice(),
                    _ => &[],
                };

                let labels = std::iter::once(None).chain(args.iter().map(|a| a.label.as_deref()));
                self.give_back(None, labels, places);

                match label {
                    Some(label) => self.try_value(r, label, env, span),
                    None => Ok(r),
                }
            }
            BinOp::And | BinOp::Or => {
                let lhs = self.eval(a, env)?;

                match lhs {
                    Value::Bool(l) => {
                        if (op == BinOp::And && !l) || (op == BinOp::Or && l) {
                            return Ok(Value::Bool(l));
                        }

                        let rhs = self.eval(b, env)?;

                        match rhs {
                            Value::Bool(r) => Ok(Value::Bool(r)),
                            other => err(&b.span, format!("expected a `bool`, found {}", other.type_name())),
                        }
                    }
                    lhs => {
                        // On integers `&&` and `||` are bitwise, both sides evaluated.
                        let rhs = self.eval(b, env)?;
                        builtins::binop(self, op, lhs, rhs, span)
                    }
                }
            }
            _ => {
                let lhs = self.eval(a, env)?;
                let rhs = self.eval(b, env)?;
                builtins::binop(self, op, lhs, rhs, span)
            }
        }
    }

    fn eval_struct(
        &mut self,
        name: &'a [String],
        fields: &'a [(String, Expr)],
        env: &Env<'a>,
        span: &Span,
    ) -> R<'a, Value<'a>> {
        if let Some(vname) = name[0].strip_prefix('.') {
            // A record variant: `.Rect { x: 0.0, … }`.
            let Some((ty, idx)) = self.variant_named(vname, span) else {
                return err(span, format!("no enum has a variant `{vname}`"));
            };
            let TypeKind::Enum { variants } = &ty.kind else { unreachable!() };
            let names = variants[idx].record.clone().unwrap_or_default();
            let mut vals = vec![Value::Unit; names.len()];

            for (f, fe) in fields {
                let Some(i) = names.iter().position(|n| n == f) else {
                    return err(&fe.span, format!("`.{vname}` has no field `{f}`"));
                };
                vals[i] = self.eval(fe, env)?.copied();
            }

            return Ok(Value::Variant(Rc::new(VariantVal {
                ty: Some(ty.clone()),
                name: vname.to_string(),
                fields: RefCell::new(vals),
                field_names: Some(names),
            })));
        }

        let tname = name.last().unwrap();

        let ty = if tname == "Self" {
            match self.self_ty.last() {
                Some(t) => t.clone(),
                None => return err(span, "`Self` is only meaningful inside an `impl`"),
            }
        } else {
            match self.types.get(tname) {
                Some(t) => t.clone(),
                None => return err(span, format!("no struct named `{tname}`")),
            }
        };

        let TypeKind::Struct { fields: names } = &ty.kind else {
            return err(span, format!("`{tname}` isn't a struct"));
        };
        let mut vals: Vec<Option<Value>> = vec![None; names.len()];

        for (f, fe) in fields {
            let Some(i) = names.iter().position(|n| n == f) else {
                return err(&fe.span, format!("`{}` has no field `{f}`", ty.name));
            };
            vals[i] = Some(self.eval(fe, env)?.copied());
        }

        let mut out = Vec::with_capacity(names.len());

        for (i, v) in vals.into_iter().enumerate() {
            match v {
                Some(v) => out.push(v),
                None => return err(span, format!("the field `{}` of `{}` is missing", names[i], ty.name)),
            }
        }

        if ty.has_destructor.get() {
            return err(
                span,
                format!("`{}` has a destructor, which `nozomi run` can't run yet; `nozomi build` can", ty.name),
            );
        }

        Ok(Value::Struct(Rc::new(Obj { ty: ty.clone(), fields: RefCell::new(out) })))
    }

    /// The value of a `fun` or a `function` that sees `env`.
    fn closure(&self, e: &'a Expr, env: Env<'a>) -> Value<'a> {
        Value::Func(Rc::new(match &e.kind {
            ExprKind::Closure { params, unit, body, .. } => {
                Func::Closure { params, unit: *unit, drop: self.dropped_closures.contains(&e.span), body, env }
            }
            ExprKind::Function(arms) => Func::Function { arms, env },
            _ => unreachable!("not a closure"),
        }))
    }

    /// The scope of a `move fun`: copies of what it names. A borrow that it
    /// takes along stays a borrow.
    fn own_copies(&mut self, e: &'a Expr, env: &Env<'a>) -> Env<'a> {
        let names = self.named.entry(e as *const Expr).or_insert_with(|| crate::names::named(e).into()).clone();
        let own = Scope::new(Some(env.clone()));

        for name in names.iter() {
            if let Some(Slot::Own(value)) = env.lookup(name) {
                own.define(name, Slot::own(value.borrow().with_own_fields()));
            }
        }

        own
    }

    /// Evaluate the holes before changing the destination. Numbers can go
    /// straight into its buffer even when a hole reads the list itself.
    fn push_text(&mut self, recv: &Value<'a>, parts: &'a [StrPart], env: &Env<'a>, span: &Span) -> R<'a, Value<'a>> {
        use std::fmt::Write;
        let mut holes = Vec::new();

        for part in parts {
            if let StrPart::Hole { expr, spec } = part {
                let mut v = self.eval(expr, env)?;

                if !spec.as_deref().is_some_and(|s| s.ends_with('?')) {
                    v = self.displayed(v, &expr.span)?;
                }

                if spec.is_some() || !matches!(v, Value::Int(_)) {
                    let ty = self.int_ops.get(&expr.span).map(|t| t.name);
                    v = Value::str(builtins::format_spec(&v, spec.as_deref(), ty, &expr.span)?);
                }

                holes.push(v);
            }
        }

        let Value::Str(text) = self.member(recv, "text", span)? else { unreachable!() };
        let mut holes = holes.into_iter();
        let mut out = text.borrow_mut();

        for part in parts {
            match part {
                StrPart::Text(s) => out.push_str(s),
                StrPart::Hole { .. } => match holes.next().unwrap() {
                    Value::Int(n) => write!(out, "{n}").unwrap(),
                    Value::Str(s) => out.push_str(&s.borrow()),
                    _ => unreachable!(),
                },
            }
        }

        drop(out);
        self.call_member(recv, "finish_push", span)
    }

    fn interpolate(&mut self, parts: &'a [StrPart], env: &Env<'a>) -> R<'a, String> {
        let mut s = String::new();

        for p in parts {
            match p {
                StrPart::Text(t) => s.push_str(t),
                StrPart::Hole { expr, spec } => {
                    let mut v = self.eval(expr, env)?;

                    if !spec.as_deref().is_some_and(|s| s.ends_with('?')) {
                        v = self.displayed(v, &expr.span)?;
                    }

                    let ty = self.int_ops.get(&expr.span).map(|t| t.name);
                    s.push_str(&builtins::format_spec(&v, spec.as_deref(), ty, &expr.span)?);
                }
            }
        }

        Ok(s)
    }

    // ------------------------------------------------------------- names

    fn lookup_name(&mut self, n: &str, span: &Span, env: &Env<'a>) -> R<'a, Value<'a>> {
        if let Some(slot) = env.lookup(n) {
            let v = slot.get();

            // A function defined with `()` is called by naming it.
            if let Value::Func(f) = &v {
                if let Func::User { def, .. } = &**f {
                    if def.unit_param && def.params.is_empty() && def.receiver.is_none() {
                        return self.apply(&v, vec![], span);
                    }
                }
            }

            return Ok(if let Slot::Const(_) = slot { v.deep_clone() } else { v });
        }

        match n {
            "Some" => return Ok(ctor("Some", 1)),
            "Ok" => return Ok(ctor("Ok", 1)),
            "Err" => return Ok(ctor("Err", 1)),
            "None" => return Ok(Value::none()),
            "Self" => {
                return match self.self_ty.last() {
                    Some(t) => Ok(Value::Type(t.clone())),
                    None => err(span, "`Self` is only meaningful inside an `impl`"),
                }
            }
            _ => {}
        }

        if let Some(t) = self.types.get(n) {
            return Ok(Value::Type(t.clone()));
        }

        if builtins::is_prelude_fn(n) {
            return Ok(Value::Func(Rc::new(Func::Builtin { name: n.to_string(), recv: None })));
        }

        if builtins::is_builtin_type(n) {
            return Ok(Value::Type(self.builtin_type(n)));
        }

        if let Some(found) = self.variants.get(n) {
            // A bare variant name: `Job.Queued` reaches here as a field;
            // a bare `Pending` is not Nozomi, but name it helpfully.
            let _ = found;
            return err(span, format!("`{n}` is a variant: write `.{n}`"));
        }

        err(span, format!("`{n}` is not defined"))
    }

    /// Numbers, variants and other values that aren't shared were copied into
    /// the function: put what it made of them where they came from. `places`
    /// has the place of each `&mut` argument, by its number.
    fn give_back<'l>(
        &mut self,
        receiver: Option<Slot<'a>>,
        labels: impl Iterator<Item = Option<&'l str>>,
        places: Vec<(usize, Slot<'a>)>,
    ) {
        let lent = std::mem::take(&mut self.lent);

        if let (Some(at), Some(v)) = (receiver, lent.receiver) {
            if !v.is_shared() {
                at.set(v);
            }
        }

        if places.is_empty() {
            return;
        }

        let mut positional = lent.params.iter().filter(|p| p.0.is_none());
        let mut places = places.into_iter().peekable();

        for (i, label) in labels.enumerate() {
            let left = match label {
                Some(l) => lent.params.iter().find(|p| p.0 == Some(l)),
                None => positional.next(),
            };

            let Some((_, at)) = places.next_if(|p| p.0 == i) else { continue };

            if let Some((_, Some(v))) = left {
                if !v.is_shared() {
                    at.set(v.clone());
                }
            }
        }
    }

    /// The value of `e` and, when it is a place, where that is: so a change
    /// can be written back without evaluating `e` a second time.
    #[inline(always)]
    fn locate(&mut self, e: &'a Expr, env: &Env<'a>) -> R<'a, (Value<'a>, Option<Slot<'a>>)> {
        self.goes_in(EXPRESSION_COST, &e.span)?;
        let result = self.locate_inside(e, env);
        self.nested_left += EXPRESSION_COST;
        result
    }

    fn locate_inside(&mut self, e: &'a Expr, env: &Env<'a>) -> R<'a, (Value<'a>, Option<Slot<'a>>)> {
        let wants_steps = std::mem::take(&mut self.wants_steps);

        match &e.kind {
            ExprKind::Name(n) => {
                if let Some(at) = env.lookup(n) {
                    // A function that is called by naming it isn't a place.
                    let v = at.get();
                    let at = if let Slot::New(_) = at { Slot::own(v.clone()) } else { at };

                    if !matches!(v, Value::Func(_)) {
                        return Ok((v, Some(at)));
                    }
                }

                Ok((self.eval(e, env)?, None))
            }
            ExprKind::Field(base, name) => {
                let (v, at, _) = self.field(e, base, name, env, wants_steps)?;
                Ok((v, at))
            }
            ExprKind::Index(base, idx) if !matches!(idx.kind, ExprKind::Range { .. }) => {
                let (b, of) = self.locate(base, env)?;
                let i = self.eval(idx, env)?;
                self.locate_index(&b, &of, &i, &e.span, &idx.span)
            }
            ExprKind::Ref { expr, .. } | ExprKind::Unsafe(expr) => self.locate(expr, env),
            ExprKind::Unary(UnOp::Deref, inner) => {
                let (v, at) = self.locate(inner, env)?;

                match &v {
                    Value::Ptr(Some(slots), i) => {
                        let at = Slot::Place(Container::Ptr(slots.clone()), *i);
                        Ok((builtins::read_slot(&v, &e.span)?, Some(at)))
                    }
                    Value::Ptr(None, _) => Ok((builtins::read_slot(&v, &e.span)?, None)),
                    _ => Ok((v, at)),
                }
            }
            _ => {
                self.wants_steps = wants_steps;
                Ok((self.eval(e, env)?, None))
            }
        }
    }

    /// `locate` for the receiver of a method that can change `xs[2..5]`.
    fn locate_part(&mut self, e: &'a Expr, env: &Env<'a>) -> R<'a, (Value<'a>, Option<Slot<'a>>)> {
        let ExprKind::Index(base, idx) = &e.kind else { return self.locate(e, env) };
        let (b, of) = self.locate_part(base, env)?;
        let i = self.places(&b, idx, env)?;

        let (Value::List(list), Value::Range(r)) = (&b, &i) else {
            return self.locate_index(&b, &of, &i, &e.span, &idx.span);
        };

        let places = places(**r, list.borrow().len(), &e.span)?;

        let part = match of {
            Some(Slot::Part(outer)) => outer.part(places),
            _ => Part::new(list.clone(), places),
        };

        Ok((Value::List(part.items.clone()), Some(Slot::Part(Rc::new(part)))))
    }

    fn locate_index(
        &mut self,
        b: &Value<'a>,
        of: &Option<Slot<'a>>,
        i: &Value<'a>,
        span: &Span,
        at: &Span,
    ) -> R<'a, (Value<'a>, Option<Slot<'a>>)> {
        let (v, at) = self.locate_item(b, i, span, at)?;
        let at = if is_const(of) { Some(Slot::Const(Rc::new(v.clone()))) } else { at };
        Ok((v, at))
    }

    fn locate_item(
        &mut self,
        b: &Value<'a>,
        i: &Value<'a>,
        span: &Span,
        at: &Span,
    ) -> R<'a, (Value<'a>, Option<Slot<'a>>)> {
        match b {
            // A name can have the range of `xs[places]`.
            Value::List(list) if !matches!(i, Value::Range(_)) => {
                let n = builtins::index_of(i, list.borrow().len(), at)?;
                let v = list.borrow()[n].clone();
                Ok((v, Some(Slot::Place(Container::List(list.clone()), n))))
            }
            Value::Struct(_) if self.has_method(b, "index_place") => {
                let slot = self.index_place(b, i, span)?;
                Ok((slot.get(), Some(slot)))
            }
            _ => Ok((self.index(b, i, span, at)?, None)),
        }
    }

    /// `replace &mut place value`. As in a built program, the indices of the
    /// place come first, then the value, and only then what is in the place.
    fn replace(&mut self, place: &'a Expr, value: &'a Expr, env: &Env<'a>) -> R<'a, Value<'a>> {
        let mut path = Path::default();
        let mut found = self.follow(place, env, &mut path)?;
        let new = self.eval(value, env)?.copied();

        // The value may have changed what leads to the place.
        if !path.has_call {
            path.passed = 0;
            found = self.follow(place, env, &mut path)?;
        }

        match found {
            (_, Some(Slot::Lent(cell))) => {
                let lent = cell.borrow().clone();
                Ok(lent.swap(new).unwrap_or_else(|new| cell.replace(new)))
            }
            (old, Some(at)) => {
                at.set(new);
                Ok(old)
            }
            (lent, None) => lent.swap(new).or_else(|_| err(&place.span, "this can't be changed")),
        }
    }

    /// `locate`, which works out each index of the path only the first time.
    fn follow(&mut self, e: &'a Expr, env: &Env<'a>, path: &mut Path<'a>) -> R<'a, (Value<'a>, Option<Slot<'a>>)> {
        match &e.kind {
            ExprKind::Name(n) => match env.lookup(n).map(|at| (at.get(), at)) {
                Some((v, at)) if !matches!(v, Value::Func(_)) => Ok((v, Some(at))),
                _ => {
                    path.has_call = true;
                    self.locate(e, env)
                }
            },
            ExprKind::Field(..) if self.calls_in_places.contains(&e.span) => {
                path.has_call = true;
                self.locate(e, env)
            }
            ExprKind::Field(base, name) => {
                let (b, at) = self.follow(base, env, path)?;

                if let Some(field) = field_of(&b, name) {
                    return Ok((field.get(), Some(field)));
                }

                path.has_call = true;
                let (v, at, _) = self.member_at(e, b, at, name, false)?;
                Ok((v, at))
            }
            ExprKind::Index(base, idx) if !matches!(idx.kind, ExprKind::Range { .. }) => {
                let (b, _) = self.follow(base, env, path)?;

                if path.passed == path.indices.len() {
                    let i = self.eval(idx, env)?;
                    path.indices.push(i);
                }

                path.passed += 1;
                self.locate_item(&b, &path.indices[path.passed - 1], &e.span, &idx.span)
            }
            ExprKind::Ref { expr, .. } | ExprKind::Unsafe(expr) => self.follow(expr, env, path),
            _ => {
                path.has_call = true;
                self.locate(e, env)
            }
        }
    }

    /// `locate` for `&mut x`, and `eval` for anything else.
    fn locate_borrow(&mut self, e: &'a Expr, env: &Env<'a>) -> R<'a, (Value<'a>, Option<Slot<'a>>)> {
        match &e.kind {
            ExprKind::Ref { mutable: true, expr } => self.locate_change(expr, env),
            _ => Ok((self.eval(e, env)?, None)),
        }
    }

    /// `locate` for something that may change what is there. Of a `const`, that is a copy.
    fn locate_change(&mut self, e: &'a Expr, env: &Env<'a>) -> R<'a, (Value<'a>, Option<Slot<'a>>)> {
        let (v, at) = self.locate(e, env)?;

        if is_const(&at) {
            let copy = v.deep_clone();
            return Ok((copy.clone(), Some(Slot::own(copy))));
        }

        Ok((v, at))
    }

    /// `base.name`: what it gives, where that is when it is a field, and where
    /// `base` is, for a method that is still to be called.
    #[allow(clippy::type_complexity)]
    fn field(
        &mut self,
        e: &'a Expr,
        base: &'a Expr,
        name: &str,
        env: &Env<'a>,
        wants_steps: bool,
    ) -> R<'a, (Value<'a>, Option<Slot<'a>>, Option<Slot<'a>>)> {
        let (b, at) = if crate::check::adds(name) {
            self.entry(base, env, &mut Known::default())?
        } else if crate::check::changes_part(name) && matches!(base.kind, ExprKind::Index(..)) {
            self.locate_part(base, env)?
        } else {
            self.wants_steps = takes_steps(name);

            match self.range_before(base, Some(name), env)? {
                Some(range) => (range, None),
                None => self.locate(base, env)?,
            }
        };

        self.member_at(e, b, at, name, wants_steps)
    }

    /// The same for the value `b`, which is at `at`.
    #[allow(clippy::type_complexity)]
    fn member_at(
        &mut self,
        e: &'a Expr,
        b: Value<'a>,
        at: Option<Slot<'a>>,
        name: &str,
        wants_steps: bool,
    ) -> R<'a, (Value<'a>, Option<Slot<'a>>, Option<Slot<'a>>)> {
        if let Some(field) = field_of(&b, name) {
            let v = field.get();
            let at = if is_const(&at) { Slot::Const(Rc::new(v.clone())) } else { field };
            return Ok((v, Some(at), None));
        }

        let is_read = is_const(&at) && only_reads(&b, name);
        let b = if is_const(&at) && !is_read { b.deep_clone() } else { b };
        self.lent = Lent::default();
        self.note_last(&e.span, at.iter());

        let r = match self.member(&b, name, &e.span) {
            Err(Ctrl::Again(next)) => return next.with(at, Vec::new()).map(|v| (v, None, None)),
            r => r?,
        };

        let r = if wants_steps { r } else { self.collected(r)? };
        let r = if is_read { r.deep_clone() } else { r };

        if let (Some(at), Some(v)) = (&at, std::mem::take(&mut self.lent).receiver) {
            if !v.is_shared() {
                at.set(v);
            }
        }

        if let Some(Slot::Part(part)) = &at {
            part.write();
        }

        Ok((r, None, at))
    }

    fn indexes_text(&self, v: &Value<'a>) -> bool {
        let Value::Struct(o) = v else { return false };
        o.ty.methods.borrow().get("index_text").is_some_and(|d| self.library.iter().any(|r| r.contains(&d.span.start)))
    }

    /// Where the library keeps `b[i]`.
    fn index_place(&mut self, b: &Value<'a>, i: &Value<'a>, span: &Span) -> R<'a, Slot<'a>> {
        let f = self.member(b, "index_place", span)?;
        let p = self.apply(&f, vec![(None, i.copied())], span)?;
        let Value::Ptr(Some(slots), at) = p else {
            return err(span, "this pool has no item with this id");
        };
        Ok(Slot::Place(Container::Ptr(slots), at))
    }

    /// What is in the brackets of `b[2]` or `b[2..]`.
    fn places(&mut self, b: &Value<'a>, idx: &'a Expr, env: &Env<'a>) -> R<'a, Value<'a>> {
        match (b, &idx.kind) {
            (Value::List(list), ExprKind::Range { start, end, .. }) if matches!(end.kind, ExprKind::End) => {
                let length = list.borrow().len() as i128;
                let start = self.eval(start, env)?.as_whole().and_then(|n| i128::try_from(n).ok());
                Ok(Value::range(start.expect("an index is a number"), length))
            }
            _ => self.eval(idx, env),
        }
    }

    /// `b[i]`, to read it.
    fn index(&mut self, b: &Value<'a>, i: &Value<'a>, span: &Span, at: &Span) -> R<'a, Value<'a>> {
        match (b, i) {
            (Value::Struct(_), _) if self.indexes_text(b) => {
                let f = self.member(b, "index_text", span)?;
                let Value::Variant(found) = self.apply(&f, vec![(None, i.copied())], span)? else { unreachable!() };
                let Value::Tuple(bounds) = found.fields.borrow()[0].clone() else { unreachable!() };
                let bounds = bounds.borrow();

                if let [Value::Int(i), Value::Int(len)] = bounds.as_slice() {
                    return err(span, format!("index {i} is out of bounds for length {len}"));
                }

                let [Value::Str(text), Value::Int(start), Value::Int(end)] = bounds.as_slice() else { unreachable!() };
                Ok(Value::Str(Rc::new(Text::Part(text.clone(), *start as usize..*end as usize))))
            }
            (Value::Struct(_), _) if self.has_method(b, "index_place") => Ok(self.index_place(b, i, span)?.get()),
            (Value::List(list), Value::Range(r)) => {
                let list = list.borrow();
                let places = places(**r, list.len(), span)?;
                Ok(Value::list(list[places].iter().map(Value::copied).collect()))
            }
            (Value::Lanes(l), _) => Ok(l.items[builtins::index_of(i, l.items.len(), at)?].clone()),
            (Value::List(list), _) => {
                let n = builtins::index_of(i, list.borrow().len(), at)?;
                Ok(list.borrow()[n].clone())
            }
            (Value::Map(_), _) => {
                err(span, "reading `m[k]` isn't allowed: write `m.get k`, which returns an Option, because the key may be missing")
            }
            (Value::Str(_), _) => err(span, "strings aren't indexed: use `.get`, `.chars` or `.bytes`"),
            (other, _) => err(span, format!("can't index into a {}", other.type_name())),
        }
    }

    /// Is this an `m[k]` that is made if `k` is new?
    fn is_entry(&self, e: &Expr) -> bool {
        matches!(e.kind, ExprKind::Index(..)) && self.map_entries.contains_key(&e.span)
    }

    /// The keys of the entries in `e`, from left to right, as `holder` takes them.
    fn keys_before(
        &mut self,
        e: &'a Expr,
        env: &Env<'a>,
        keys: &mut Vec<Value<'a>>,
        indices: &mut Vec<Value<'a>>,
    ) -> R<'a, ()> {
        if let (ExprKind::Index(base, idx), true) = (&e.kind, self.is_entry(e)) {
            self.keys_before(base, env, keys, indices)?;
            keys.push(self.eval(idx, env)?.deep_clone());
            return Ok(());
        }

        self.indices(e, env, indices)
    }

    /// What `e` in `e[k] = x` is: an empty Map if it is an `m[j]` and `j` is new. `known` has the
    /// keys in it if they are known already.
    fn holder(&mut self, e: &'a Expr, env: &Env<'a>, known: &mut Known<'a>) -> R<'a, Value<'a>> {
        match self.is_entry(e) {
            true => Ok(self.entry(e, env, known)?.0),
            false if known.path.indices.is_empty() => self.eval(e, env),
            false => Ok(self.follow(e, env, &mut known.path)?.0),
        }
    }

    /// The receiver of a method that changes it: `m[k].push x` adds an empty
    /// Vector when `k` is new.
    fn entry(&mut self, e: &'a Expr, env: &Env<'a>, known: &mut Known<'a>) -> R<'a, (Value<'a>, Option<Slot<'a>>)> {
        let (ExprKind::Index(base, idx), Some(ty)) = (&e.kind, self.map_entries.get(&e.span).cloned()) else {
            return self.locate(e, env);
        };
        let b = self.holder(base, env, known)?;
        let i = known.keys.next().map_or_else(|| self.eval(idx, env), Ok)?;

        if matches!(b, Value::Struct(_)) {
            if let Some(v) = self.sorted_get(&b, &i, &e.span)? {
                return Ok((v, None));
            }

            let new = self.empty(&ty, &e.span)?;
            self.sorted_insert(&b, i, new.clone(), &e.span)?;
            return Ok((new, None));
        }

        let (Value::Map(m), Some(key)) = (&b, i.key()) else { return err(&idx.span, "this value can't be a map key") };

        if let Some(v) = m.borrow().get(&key) {
            return Ok((v.clone(), None));
        }

        let new = self.empty(&ty, &e.span)?;
        m.borrow_mut().insert(key, i.deep_clone(), new.clone());
        Ok((new, None))
    }

    /// What a new entry of a map starts as.
    fn empty(&mut self, ty: &str, span: &Span) -> R<'a, Value<'a>> {
        match ty {
            "Vector" => Ok(Value::list(vec![])),
            "Map" => Ok(Value::Map(Rc::new(RefCell::new(MapData::default())))),
            "String" => Ok(Value::str("")),
            library => self.associated(self.types[library].clone(), "new", span),
        }
    }

    /// `m.get k` of a SortedMap. It is shared, so nothing has to be given back.
    fn sorted_get(&mut self, m: &Value<'a>, key: &Value<'a>, span: &Span) -> R<'a, Option<Value<'a>>> {
        let get = self.member(m, "get", span)?;
        Ok(match self.apply(&get, vec![(None, key.copied())], span)? {
            Value::Variant(v) if v.name == "Some" => Some(v.fields.borrow()[0].clone()),
            _ => None,
        })
    }

    fn is_sorted_map(&self, v: &Value<'a>) -> bool {
        let Value::Struct(o) = v else { return false };
        let methods = o.ty.methods.borrow();
        methods.get("changing").is_some_and(|f| self.library.iter().any(|l| l.contains(&f.span.start)))
    }

    /// `m.insert k v` of a SortedMap: `m[k] = v`.
    fn sorted_insert(&mut self, m: &Value<'a>, key: Value<'a>, value: Value<'a>, span: &Span) -> R<'a, ()> {
        let insert = self.member(m, "insert", span)?;
        self.apply(&insert, vec![(None, key.deep_clone()), (None, value)], span).map(drop)
    }

    /// The enum the checker chose for this variant, and its place there.
    fn variant_named(&self, name: &str, span: &Span) -> Option<(Rc<TypeInfo<'a>>, usize)> {
        let chosen = self.variant_enums.get(span).and_then(|chosen| {
            let ty = self.types.get(chosen)?;
            let TypeKind::Enum { variants } = &ty.kind else { return None };
            Some((ty.clone(), variants.iter().position(|v| v.name == name)?))
        });
        chosen.or_else(|| self.variants.get(name)?.first().cloned())
    }

    pub fn variant_value(&mut self, name: &str, span: &Span) -> R<'a, Value<'a>> {
        if let Some((ty, idx)) = self.variant_named(name, span) {
            let TypeKind::Enum { variants } = &ty.kind else { unreachable!() };
            let info = &variants[idx];

            if info.arity == 0 {
                return Ok(Value::Variant(Rc::new(VariantVal {
                    ty: Some(ty.clone()),
                    name: name.to_string(),
                    fields: RefCell::new(vec![]),
                    field_names: None,
                })));
            }

            return Ok(Value::Func(Rc::new(Func::VariantCtor {
                ty: Some(ty.clone()),
                name: name.to_string(),
                arity: info.arity,
            })));
        }

        match name {
            "Some" | "Ok" | "Err" => Ok(ctor(name, 1)),
            "None" => Ok(Value::none()),
            n if crate::check::is_ordering(n) => Ok(Value::variant(n, vec![])),
            _ => err(span, format!("no enum in scope has a variant `{name}`")),
        }
    }

    /// A type with its own `Display` as that text, and any other value as it is.
    /// A comparison that isn't true shows both of its sides.
    fn assert(&mut self, what: &'a Expr, env: &Env<'a>) -> R<'a, ()> {
        let mut sides = String::new();

        let result = match &what.kind {
            ExprKind::Binary(op, a, b) if op.is_comparison() => {
                let (a, b) = (self.eval(a, env)?, self.eval(b, env)?);
                sides = crate::both_sides(&builtins::debug(&a), &builtins::debug(&b));
                builtins::binop(self, *op, a, b, &what.span)?
            }
            _ => self.eval(what, env)?,
        };

        match result {
            Value::Bool(true) => Ok(()),
            _ => err(&what.span, format!("this isn't true{sides}")),
        }
    }

    pub fn displayed(&mut self, v: Value<'a>, span: &Span) -> R<'a, Value<'a>> {
        if self.has_method(&v, "fmt") {
            self.member(&v, "fmt", span)
        } else {
            Ok(v)
        }
    }

    /// What the `iter` of a type gives: a loop over a value goes over that.
    fn items_of(&mut self, v: Value<'a>, span: &Span) -> R<'a, Value<'a>> {
        let mut items = v;

        while self.has_method(&items, "iter") && !self.has_method(&items, "next") {
            items = self.call_member(&items, "iter", span)?;
        }

        Ok(items)
    }

    /// The items of an iterator as the steps of a chain, and any other value as
    /// it is.
    fn as_items(&mut self, v: Value<'a>, span: &Span) -> R<'a, Value<'a>> {
        if !self.has_method(&v, "next") && !self.has_method(&v, "iter") {
            return Ok(v);
        }

        Ok(Value::Steps(Steps::of(&self.items_of(v, span)?, span)?))
    }

    pub fn next_item(&mut self, walk: &mut Value<'a>, span: &Span) -> R<'a, Option<Value<'a>>> {
        let next = self.call_member(walk, "next", span)?;

        if let Some(left) = std::mem::take(&mut self.lent).receiver {
            *walk = left;
        }

        match next {
            Value::Variant(v) if v.name == "Some" => Ok(Some(v.fields.borrow()[0].clone())),
            Value::Variant(v) if v.name == "None" => Ok(None),
            other => err(span, format!("`next` returned {}, expected an Option", other.type_name())),
        }
    }

    fn call_member(&mut self, v: &Value<'a>, name: &str, span: &Span) -> R<'a, Value<'a>> {
        match self.member(v, name, span)? {
            f @ Value::Func(_) => self.apply(&f, vec![], span),
            value => Ok(value),
        }
    }

    /// `v.method other`, for the program's own `eq` and `cmp`.
    pub fn call_with(&mut self, v: &Value<'a>, method: &str, other: &Value<'a>, span: &Span) -> R<'a, Value<'a>> {
        let method = self.member(v, method, span)?;
        self.apply(&method, vec![(None, other.clone())], span)
    }

    /// The items of a window. If the windows own them, each one has its own.
    pub fn window(&mut self, items: &[Value<'a>], span: &Span) -> R<'a, Value<'a>> {
        if !self.copied_windows.contains(span) {
            return Ok(Value::list(items.iter().map(Value::copied).collect()));
        }

        Ok(Value::list(items.iter().map(|x| self.cloned(x, span)).collect::<R<'a, _>>()?))
    }

    /// `.clone`: a deep copy, with the `clone` that the program wrote for what is inside.
    pub fn cloned(&mut self, v: &Value<'a>, span: &Span) -> R<'a, Value<'a>> {
        if !self.clones_by_hand {
            return Ok(v.deep_clone());
        }

        if v.ty().is_some_and(|ty| ty.by_hand.get().clone) {
            return self.call_member(v, "clone", span);
        }

        let mut all = |items: &RefCell<Vec<Value<'a>>>| {
            items.borrow().iter().map(|item| self.cloned(item, span)).collect::<R<'a, Vec<_>>>()
        };

        Ok(match v {
            Value::Tuple(items) => Value::tuple(all(items)?),
            Value::List(items) => Value::list(all(items)?),
            Value::Struct(o) => Value::Struct(Rc::new(Obj { ty: o.ty.clone(), fields: RefCell::new(all(&o.fields)?) })),
            Value::Variant(var) => Value::Variant(Rc::new(VariantVal {
                ty: var.ty.clone(),
                name: var.name.clone(),
                fields: RefCell::new(all(&var.fields)?),
                field_names: var.field_names.clone(),
            })),
            Value::Map(m) => {
                let Value::Map(copy) = v.deep_clone() else { unreachable!() };

                for (i, entry) in m.borrow().entries.iter().enumerate() {
                    let own = (self.cloned(&entry.0, span)?, self.cloned(&entry.1, span)?);
                    copy.borrow_mut().entries[i] = own;
                }

                Value::Map(copy)
            }
            _ => v.deep_clone(),
        })
    }

    fn has_method(&self, v: &Value<'a>, name: &str) -> bool {
        v.ty().is_some_and(|t| t.methods.borrow().contains_key(name))
    }

    /// `v.name`: a field, a method (called now when it takes no arguments),
    /// or an item of a type.
    pub fn member(&mut self, v: &Value<'a>, name: &str, span: &Span) -> R<'a, Value<'a>> {
        // Each method of a lazy chain that isn't a step uses it up.
        if let Value::Steps(steps) = v {
            if steps.is_lazy() && name == "clone" {
                return Ok(Value::Steps(steps.copy()));
            }

            if steps.is_lazy() && name == "collect" {
                return Ok(steps.clone().no_longer_lazy());
            }

            if steps.is_lazy() && !takes_steps(name) {
                let items = Value::list(steps.collect(self)?);
                return self.member(&items, name, span);
            }
        }

        match v {
            Value::Type(t) => return self.associated(t.clone(), name, span),
            Value::Struct(o) => {
                if let TypeKind::Struct { fields } = &o.ty.kind {
                    if let Some(i) = fields.iter().position(|f| f == name) {
                        return Ok(o.fields.borrow()[i].clone());
                    }
                }
            }
            Value::Tuple(t) => {
                if let Ok(i) = name.parse::<usize>() {
                    return match t.borrow().get(i) {
                        Some(x) => Ok(x.clone()),
                        None => err(span, format!("this tuple has no element {i}")),
                    };
                }
            }
            _ => {}
        }

        // User methods.
        let ty = match v {
            Value::Struct(o) => Some(o.ty.clone()),
            Value::Variant(var) if var.ty.is_some() => var.ty.clone(),
            // Methods the standard library adds.
            Value::Variant(var) if matches!(var.name.as_str(), "Some" | "None") => Some(self.builtin_type("Option")),
            Value::Variant(var) if matches!(var.name.as_str(), "Ok" | "Err") => Some(self.builtin_type("Result")),
            Value::List(_) | Value::Steps(_) => Some(self.builtin_type("Vector")),
            Value::Map(_) => Some(self.builtin_type("Map")),
            Value::Str(_) => Some(self.builtin_type("String")),
            _ => None,
        };

        if let Some(ty) = &ty {
            let method = ty.methods.borrow().get(name).copied();

            if let Some(def) = method {
                let f = Rc::new(Func::User {
                    def,
                    env: self.globals.clone(),
                    fallible: fn_is_fallible(def),
                    self_ty: Some(ty.clone()),
                });

                if def.receiver.is_none() {
                    return err(span, format!("`{name}` has no `self`: call it as `{}.{name}`", ty.name));
                }

                let bound = Value::Func(Rc::new(Func::Bound { recv: v.clone(), method: f }));

                if def.params.is_empty() && !def.unit_param {
                    return self.apply(&bound, vec![], span);
                }

                return Ok(bound);
            }
        }

        if name == "lazy" {
            return Steps::lazy(&self.items_of(v.clone(), span)?, span);
        }

        // An iterator has the methods of a Vector of its items.
        // So has a Range, if it doesn't have it itself.
        let is_own = !matches!(name, "clone" | "share" | "cmp" | "iter" | "next");
        let is_range = matches!(v, Value::Range(_)) && !builtins::is_range_method(name);

        if is_own && (is_range || self.has_method(v, "next") || self.has_method(v, "iter")) {
            let items = self.items_of(v.clone(), span)?;
            let mut items = Value::Steps(Steps::of(&items, span)?);

            if !takes_steps(name) {
                items = self.collected(items)?;
            }

            return self.member(&items, name, span);
        }

        builtins::method(self, v, name, span)
    }

    fn associated(&mut self, t: Rc<TypeInfo<'a>>, name: &str, span: &Span) -> R<'a, Value<'a>> {
        let method = t.methods.borrow().get(name).copied();

        if let Some(def) = method.filter(|def| def.receiver.is_none()) {
            let f = Value::Func(Rc::new(Func::User {
                def,
                env: self.globals.clone(),
                fallible: fn_is_fallible(def),
                self_ty: Some(t.clone()),
            }));

            if def.params.is_empty() {
                return self.apply(&f, vec![], span);
            }

            return Ok(f);
        }

        if let TypeKind::Enum { variants } = &t.kind {
            if let Some(info) = variants.iter().find(|v| v.name == name) {
                if info.arity == 0 {
                    return Ok(Value::Variant(Rc::new(VariantVal {
                        ty: Some(t.clone()),
                        name: name.to_string(),
                        fields: RefCell::new(vec![]),
                        field_names: None,
                    })));
                }

                return Ok(Value::Func(Rc::new(Func::VariantCtor {
                    ty: Some(t.clone()),
                    name: name.to_string(),
                    arity: info.arity,
                })));
            }
        }

        if method.is_none() {
            if let Some(found) = builtins::associated(self, &t.name, name, span)? {
                return Ok(found);
            }
        }

        Ok(Value::Func(Rc::new(Func::Method { name: name.to_string(), span: span.clone() })))
    }

    // ------------------------------------------------------------- calls

    /// A Vector of the items that the steps of a chain make, unless it is a lazy one.
    fn collected(&mut self, v: Value<'a>) -> R<'a, Value<'a>> {
        match v {
            Value::Steps(steps) if !steps.is_lazy() => Ok(Value::list(steps.collect(self)?)),
            v => Ok(v),
        }
    }

    pub fn apply(
        &mut self,
        callee: &Value<'a>,
        args: Vec<(Option<String>, Value<'a>)>,
        span: &Span,
    ) -> R<'a, Value<'a>> {
        let r = self.apply_step(callee, args, span)?;
        self.collected(r)
    }

    /// The same, but a step such as `xs.map f` hasn't made its items yet.
    fn apply_step(
        &mut self,
        callee: &Value<'a>,
        args: Vec<(Option<String>, Value<'a>)>,
        span: &Span,
    ) -> R<'a, Value<'a>> {
        let Value::Func(f) = callee else {
            if args.is_empty() {
                return Ok(callee.clone());
            }

            return err(
                span,
                format!(
                    "a {} can't be called; to call a function value in a field, write `(x.f) arg`",
                    callee.type_name()
                ),
            );
        };

        if self.last_calls.contains(span) {
            let receiver = match &**f {
                Func::Bound { recv, method } if self.is_running(method, span) => Some(Some(recv.clone())),
                f if self.is_running(f, span) => Some(None),
                _ => None,
            };

            if let Some(receiver) = receiver.filter(|_| !std::mem::take(&mut self.is_not_last)) {
                let (receiver_at, places, span) = (None, Vec::new(), span.clone());
                return Err(Ctrl::Again(Box::new(Again {
                    receiver,
                    args,
                    receiver_at,
                    places,
                    is_named: false,
                    span,
                })));
            }
        }

        if self.calls == self.world.max_calls {
            return err(span, too_deep(self.calls));
        }

        if self.stack_start.abs_diff(stack_place()) > self.world.max_stack {
            self.too_deep(span)?;
        }

        self.goes_in(CALL_COST, span)?;
        self.calls += 1;

        let mut r = self.apply_inner(f.clone(), args, span);

        if let Err(Ctrl::Err(e)) = &mut r {
            self.add_call(e, f, span);
        }

        if !matches!(&**f, Func::User { .. } | Func::Bound { .. } | Func::Method { .. }) {
            self.lent = Lent::default();
        }

        self.calls -= 1;
        self.nested_left += CALL_COST;
        r
    }

    /// Is the call at `span` in the function that it calls? A default method can also go on
    /// with the method of another type.
    fn is_running(&self, f: &Func<'a>, span: &Span) -> bool {
        let Func::User { def, self_ty, .. } = f else { return false };
        let is_same = |of: &Rc<_>| self.self_ty.last().is_some_and(|running| Rc::ptr_eq(running, of));
        def.body.span.start <= span.start && span.end <= def.body.span.end && self_ty.iter().all(is_same)
    }

    /// A part of a list goes back into it after the call, and a constant gives a copy.
    fn note_last<'s>(&mut self, span: &Span, mut places: impl Iterator<Item = &'s Slot<'a>>)
    where
        'a: 's,
    {
        let has_more = |at: &Slot| matches!(at, Slot::Part(_) | Slot::Const(_) | Slot::New(_));
        self.is_not_last = self.last_calls.contains(span) && places.any(has_more);
    }

    /// Calls a function of the built-in types.
    pub fn builtin(
        &mut self,
        name: &str,
        recv: Option<Value<'a>>,
        args: Vec<(Option<String>, Value<'a>)>,
        span: &Span,
    ) -> R<'a, Value<'a>> {
        self.goes_in(BUILTIN_COST, span)?;
        let result = builtins::call(self, name, recv, args, span);
        self.nested_left += BUILTIN_COST;
        result
    }

    fn add_call(&self, e: &mut RtError, f: &Func<'a>, span: &Span) {
        let user = if let Func::Bound { method, .. } = f { method } else { f };
        let Func::User { def, self_ty, .. } = user else { return };
        let is_library = |at: &Span| self.library.iter().any(|part| part.contains(&at.start));

        let name = match self_ty {
            Some(of) => format!("{}.{}", crate::link::short_name(&of.name), def.name),
            None => crate::link::short_name(&def.name).to_string(),
        };
        e.add_call(Some(name), span, is_library(&def.span), is_library);
    }

    fn apply_inner(
        &mut self,
        f: Rc<Func<'a>>,
        args: Vec<(Option<String>, Value<'a>)>,
        span: &Span,
    ) -> R<'a, Value<'a>> {
        match &*f {
            Func::User { def, env, fallible, self_ty } => {
                self.call_user(def, env, *fallible, self_ty.clone(), None, args, span)
            }
            Func::Bound { recv, method } => match &**method {
                Func::User { def, env, fallible, self_ty } => {
                    self.call_user(def, env, *fallible, self_ty.clone(), Some(recv.clone()), args, span)
                }
                Func::Builtin { name, .. } => self.builtin(name, Some(recv.clone()), args, span),
                _ => err(span, "bad bound method"),
            },
            Func::Closure { params, unit, drop, body, env } => {
                let scope = Scope::new(Some(env.clone()));
                let mut args = args;

                if *unit && params.is_empty() {
                    match args.as_slice() {
                        [] => {}
                        [(None, Value::Unit)] => args.clear(),
                        _ => return err(span, "this closure takes `()`"),
                    }
                }

                if args.len() != params.len() {
                    return err(
                        span,
                        format!("this closure takes {} argument(s), but {} were given", params.len(), args.len()),
                    );
                }

                for (p, (_, v)) in params.iter().zip(args) {
                    let mut binds = Vec::new();

                    if !self.match_pat(p, &v, None, false, &mut binds)? {
                        return err(
                            &p.span,
                            format!("the argument {} doesn't match this pattern", builtins::debug(&v)),
                        );
                    }

                    for (n, s) in binds {
                        scope.define(&n, s);
                    }
                }

                match self.eval(body, &scope) {
                    Ok(_v) | Err(Ctrl::Return(_v)) if *drop => Ok(Value::Unit),
                    Err(Ctrl::Return(v)) => Ok(v),
                    other => other,
                }
            }
            Func::Function { arms, env } => {
                if args.len() != 1 {
                    return err(span, format!("a `function` takes one argument, but {} were given", args.len()));
                }

                let v = args.into_iter().next().unwrap().1;

                match self.eval_arms(arms, &v, None, false, env, span) {
                    Err(Ctrl::Return(v)) => Ok(v),
                    other => other,
                }
            }
            Func::Builtin { name, recv } => self.builtin(name, recv.clone(), args, span),
            Func::VariantCtor { ty, name, arity } => {
                if args.len() != *arity {
                    return err(
                        span,
                        format!(
                            "`.{name}` holds {arity} value{}, but {} were given",
                            if *arity == 1 { "" } else { "s" },
                            args.len()
                        ),
                    );
                }

                Ok(Value::Variant(Rc::new(VariantVal {
                    ty: ty.clone(),
                    name: name.clone(),
                    fields: RefCell::new(args.into_iter().map(|a| a.1).collect()),
                    field_names: None,
                })))
            }
            Func::Method { name, span: named } => {
                let mut args = args;
                let recv = args.remove(0).1.read();
                self.lent = Lent::default();
                let is_last = self.last_calls.contains(span);

                let method = match self.member(&recv, name, if is_last { span } else { named }) {
                    Err(Ctrl::Again(next)) => return Err(Ctrl::Again(next.named())),
                    r => r?,
                };

                let r = if args.is_empty() {
                    method
                } else {
                    // What the checker knows about its numbers is there.
                    let at = if self.int_ops.contains_key(named) { named } else { span };

                    if takes_items(&method) {
                        for (_, v) in &mut args {
                            *v = self.as_items(v.clone(), span)?;
                        }
                    }

                    match self.apply_step(&method, args, if is_last { span } else { at }) {
                        Err(Ctrl::Again(next)) => return Err(Ctrl::Again(next.named())),
                        r => r?,
                    }
                };

                // Its receiver is the first argument here.
                let left = self.lent.receiver.take().unwrap_or(recv);
                self.lent.params.insert(0, (None, Some(left)));
                Ok(r)
            }
            Func::Compose(g, h) => {
                let mid = self.apply(g, args, span)?;
                self.apply(h, vec![(None, mid)], span)
            }
        }
    }

    /// The parameters of a function with what it is called with.
    fn scope_of(
        &mut self,
        def: &'a FnDef,
        env: &Env<'a>,
        given: Again<'a>,
        is_lent: &dyn Fn(&Param) -> bool,
    ) -> R<'a, Env<'a>> {
        let Again { receiver, args, receiver_at, mut places, span, .. } = given;
        let span = &span;
        let scope = Scope::new(Some(env.clone()));

        if let Some(r) = receiver {
            let slot = match def.receiver {
                Some(Receiver::RefMut) => receiver_at.unwrap_or_else(|| Slot::own(r)).lent(),
                // `tasks.sorted` puts its own list in order.
                Some(Receiver::Value) => Slot::own(match &r {
                    Value::List(items) => Value::list(items.borrow().clone()),
                    _ => r.copied(),
                }),
                _ => Slot::own(r.copied()),
            };

            scope.define("self", slot);
        } else if def.receiver.is_some() {
            return err(span, format!("`{}` is a method: call it on a value", def.name));
        }

        let mut positional: Vec<(usize, Value)> = Vec::new();
        let mut labelled: Vec<(String, (usize, Value))> = Vec::new();

        for (i, (l, v)) in args.into_iter().enumerate() {
            match l {
                Some(l) => labelled.push((l, (i, v))),
                None => positional.push((i, v)),
            }
        }

        if def.unit_param && def.params.is_empty() {
            if let [(_, Value::Unit)] = positional.as_slice() {
                positional.clear();
            }
        }

        let wanted = def.params.iter().filter(|p| p.label.is_none()).count();

        if positional.len() != wanted {
            return err(
                span,
                format!(
                    "`{}` takes {wanted} argument{}, but {} {} given (there is no currying)",
                    def.name,
                    if wanted == 1 { "" } else { "s" },
                    positional.len(),
                    if positional.len() == 1 { "was" } else { "were" }
                ),
            );
        }

        let mut pos = positional.into_iter();

        for p in &def.params {
            let (i, v) = match &p.label {
                None => pos.next().unwrap(),
                Some(label) => match labelled.iter().position(|(l, _)| l == label) {
                    Some(i) => labelled.remove(i).1,
                    None => match &p.default {
                        Some(d) => (usize::MAX, self.eval(d, &scope)?),
                        None => return err(span, format!("`{}` needs the labelled argument `~{label}`", def.name)),
                    },
                },
            };

            // `text.split_once c`: the checker lets nothing else through.
            let v = match (&v, &p.ty) {
                (Value::Char(c), Some(t)) if t.is_lent_text() => Value::str(c.to_string()),
                _ => v,
            };

            let place = places.iter().position(|(at, _)| *at == i).map(|at| places.swap_remove(at).1);

            if let (Some(at), PatKind::Bind { name, .. }, true) = (place, &p.pat.kind, is_lent(p)) {
                scope.define(name, at.lent());
                continue;
            }

            let mut binds = Vec::new();

            if !self.match_pat(&p.pat, &v, None, false, &mut binds)? {
                return err(&p.pat.span, format!("the argument {} doesn't match this pattern", builtins::debug(&v)));
            }

            for (n, s) in binds {
                scope.define(&n, if is_lent(p) { s.lent() } else { s });
            }
        }

        if let Some((l, _)) = labelled.first() {
            return err(span, format!("`{}` has no parameter `~{l}`", def.name));
        }

        Ok(scope)
    }

    #[allow(clippy::too_many_arguments)]
    fn call_user(
        &mut self,
        def: &'a FnDef,
        env: &Env<'a>,
        fallible: bool,
        self_ty: Option<Rc<TypeInfo<'a>>>,
        recv: Option<Value<'a>>,
        args: Vec<(Option<String>, Value<'a>)>,
        span: &Span,
    ) -> R<'a, Value<'a>> {
        let lends = |t: &Option<Type>| matches!(t, Some(Type::Ref { mutable: true, .. }));
        let value_params = self.value_params.clone();
        // Without a type, the call says whether it is a `&mut`.
        let is_lent = |p: &Param| lends(&p.ty) || p.ty.is_none() && !value_params.contains(&p.pat.span);
        let first =
            Again { receiver: recv, args, receiver_at: None, places: Vec::new(), is_named: false, span: span.clone() };
        let scope = self.scope_of(def, env, first, &is_lent)?;
        let pushed = self_ty.is_some();

        if let Some(t) = self_ty {
            self.self_ty.push(t);
        }

        let lends_result = match &def.ret {
            Some(Type::Option(t)) => lends(&Some((**t).clone())),
            t => lends(t),
        };

        let mut result = self.eval(&def.body, &scope);

        while let Err(Ctrl::Again(next)) = result {
            result = self.scope_of(def, env, *next, &is_lent).and_then(|scope| self.eval(&def.body, &scope));
        }

        let result = match result {
            Ok(v) | Err(Ctrl::Return(v)) if lends_result && !lendable(&v) => err(
                span,
                format!("`nozomi run` can't return a `&mut` to this value ({}) yet; `nozomi build` can", v.type_name()),
            ),
            Ok(_) if self.dropped_results.contains(&def.body.span) => Ok(Value::Unit),
            Ok(v) => Ok(v),
            Err(Ctrl::Return(v)) => Ok(v),
            Err(Ctrl::Break) | Err(Ctrl::Continue) => err(span, "`break` or `continue` outside a loop"),
            Err(e) => Err(e),
        };

        if pushed {
            self.self_ty.pop();
        }

        self.lent = Lent::default();

        if def.receiver == Some(Receiver::RefMut) || def.params.iter().any(is_lent) {
            // The first binding of a name: the body may shadow it.
            let left = |n: &str| scope.vars.borrow().iter().find(|(m, _)| m == n).map(|(_, s)| s.get());

            let params = def.params.iter().map(|p| match &p.pat.kind {
                PatKind::Bind { name, .. } if is_lent(p) => (p.label.as_deref(), left(name)),
                _ => (p.label.as_deref(), None),
            });
            let params = params.collect();
            let receiver = (def.receiver == Some(Receiver::RefMut)).then(|| left("self")).flatten();
            self.lent = Lent { receiver, params };
        }

        // A fallible function whose body ends in a statement ends
        // with `Ok ()`. (The checker will decide this from the result type;
        // here a body that uses `try` or `fail` counts as fallible.)
        match result {
            Ok(Value::Unit) if fallible => Ok(Value::ok(Value::Unit)),
            other => other,
        }
    }
}

impl<'a> Again<'a> {
    /// With the places of what the call changes, so that the function goes on with those.
    fn with(mut self: Box<Self>, receiver: Option<Slot<'a>>, places: Vec<(usize, Slot<'a>)>) -> R<'a, Value<'a>> {
        (self.receiver_at, self.places) = (receiver, places);

        if self.is_named {
            let (first, others): (Vec<_>, Vec<_>) = self.places.into_iter().partition(|(i, _)| *i == 0);
            self.receiver_at = first.into_iter().next().map(|(_, at)| at);
            self.places = others.into_iter().map(|(i, at)| (i - 1, at)).collect();
        }

        Err(Ctrl::Again(self))
    }
    fn named(mut self: Box<Self>) -> Box<Self> {
        self.is_named = true;
        self
    }
}

fn ctor<'a>(name: &str, arity: usize) -> Value<'a> {
    Value::Func(Rc::new(Func::VariantCtor { ty: None, name: name.to_string(), arity }))
}

/// `xs.zip`, `xs.chain` and `xs.extend`, which take the items of an iterator too.
fn takes_items(f: &Value) -> bool {
    let Value::Func(f) = f else { return false };
    matches!(&**f, Func::Builtin { name, .. } if matches!(name.as_str(), "list.zip" | "list.chain" | "list.extend"))
}

/// The name, the first method and the body of the second half of `x |> .method args`.
fn method_step(step: &Expr) -> Option<(&str, Option<&str>, &Expr)> {
    let ExprKind::Closure { params, body, .. } = &step.kind else { return None };

    if !crate::lower::is_method_step(params) {
        return None;
    }

    let PatKind::Bind { name: it, .. } = &params[0].kind else { return None };
    Some((it, crate::lower::first_method(body, it), body))
}

pub fn is_item(s: &Stmt) -> bool {
    matches!(
        s,
        Stmt::Fns { .. }
            | Stmt::Struct(_)
            | Stmt::Enum(_)
            | Stmt::Impl(_)
            | Stmt::Trait(_)
            | Stmt::Type(_)
            | Stmt::Extern(_)
            | Stmt::Decl { .. }
            | Stmt::Mod { .. }
            | Stmt::Use { .. }
            | Stmt::Val(_)
    )
}

pub fn type_last_name(t: &Type) -> Option<String> {
    match t {
        Type::Path { segments, .. } => segments.last().cloned(),
        Type::Ref { inner, .. } => type_last_name(inner),
        _ => None,
    }
}

/// Can a function return this as a `&mut`, or would it be a copy?
fn lendable(v: &Value) -> bool {
    match v {
        Value::Variant(o) if matches!(o.name.as_str(), "Some" | "None") => {
            o.fields.borrow().iter().all(|v| v.is_shared())
        }
        v => v.is_shared(),
    }
}

/// Where the field `name` of `v` is, if it has one. Only a pattern can name those of a variant.
fn field_of<'a>(v: &Value<'a>, name: &str) -> Option<Slot<'a>> {
    let (of, i) = match v {
        Value::Struct(o) => {
            let TypeKind::Struct { fields } = &o.ty.kind else { return None };
            (Container::Struct(o.clone()), fields.iter().position(|f| f == name)?)
        }
        Value::Tuple(t) => {
            let i = name.parse().ok().filter(|i| *i < t.borrow().len())?;
            (Container::Tuple(t.clone()), i)
        }
        _ => return None,
    };

    Some(Slot::Place(of, i))
}

/// What a name of a pattern stands for: the place itself, when that was reached through `&mut`.
fn bound<'a>(v: &Value<'a>, place: Option<(Container<'a>, usize)>, mutable: bool) -> Slot<'a> {
    match place {
        Some((of, i)) if mutable => Slot::Place(of, i),
        _ => Slot::own(v.copied()),
    }
}

/// The name of a function calls it, so that isn't one.
fn variable<'a>(e: &Expr, env: &Env<'a>) -> Option<Slot<'a>> {
    let ExprKind::Name(n) = &e.kind else { return None };
    env.lookup(n).filter(|at| !matches!(at.get(), Value::Func(_)))
}

/// What a variable or a field of one has now. This calls nothing.
fn read_place<'a>(e: &Expr, env: &Env<'a>) -> Option<Value<'a>> {
    match &e.kind {
        ExprKind::Name(_) => Some(variable(e, env)?.get()),
        ExprKind::Field(base, name) => Some(field_of(&read_place(base, env)?, name)?.get()),
        _ => None,
    }
}

/// Is there an index in this place?
fn has_index(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Index(..) => true,
        ExprKind::Field(b, _) | ExprKind::Ref { expr: b, .. } | ExprKind::Unsafe(b) => has_index(b),
        _ => false,
    }
}

fn is_place(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Name(_) => true,
        ExprKind::Field(b, _) | ExprKind::Index(b, _) | ExprKind::Unary(UnOp::Deref, b) => is_place(b),
        _ => false,
    }
}

/// The range `r` of a Vector with `len` items.
fn places<'a>(r: (i128, i128), len: usize, span: &Span) -> R<'a, Range<usize>> {
    let (lo, hi) = r;
    let place = |n| usize::try_from(n).ok().filter(|n| *n <= len);

    match (place(lo).filter(|_| lo <= hi), place(hi)) {
        (Some(lo), Some(hi)) => Ok(lo..hi),
        _ => err(span, format!("the range {lo}..{hi} is out of bounds for length {len}")),
    }
}

fn is_const(at: &Option<Slot>) -> bool {
    matches!(at, Some(Slot::Const(_)))
}

/// Does this method leave its receiver as it is? What it gives is copied.
fn only_reads(v: &Value, method: &str) -> bool {
    match v {
        Value::Struct(o) => o.ty.methods.borrow().get(method).is_some_and(|def| def.receiver == Some(Receiver::Ref)),
        Value::List(_) | Value::Map(_) | Value::Str(_) => {
            let is_size = matches!(method, "len" | "is_empty");
            is_size
                || matches!(
                    method,
                    "first" | "last" | "get" | "contains" | "contains_key" | "starts_with" | "ends_with"
                )
        }
        _ => false,
    }
}

/// `args[i]`, which comes from a `const`. A parameter that can't be changed is then one
/// too, so a call doesn't copy a big table. Any other gets a copy.
fn const_argument<'a>(v: Value<'a>, callee: &Value<'a>, args: &[Arg], i: usize) -> Value<'a> {
    if is_kept_by_name(callee, args, i) && matches!(v, Value::List(_) | Value::Map(_) | Value::Struct(_)) {
        return Value::Lent(Rc::new(Slot::Const(Rc::new(v))));
    }

    v.deep_clone()
}

/// Is the parameter for `args[i]` just a name, without `mut`?
fn is_kept_by_name(callee: &Value, args: &[Arg], i: usize) -> bool {
    let Value::Func(f) = callee else { return false };
    let f = if let Func::Bound { method, .. } = &**f { method } else { f };
    let Func::User { def, .. } = &**f else { return false };

    let param = match &args[i].label {
        Some(label) => def.params.iter().find(|p| p.label.as_ref() == Some(label)),
        None => {
            let before = args[..i].iter().filter(|a| a.label.is_none()).count();
            def.params.iter().filter(|p| p.label.is_none()).nth(before)
        }
    };

    param.is_some_and(|p| matches!(p.pat.kind, PatKind::Bind { mutable: false, .. }))
}

fn is_named(ty: &Ty, name: &str) -> bool {
    matches!(ty, Ty::Con(n, _) if n == name)
}

/// One argument of the command line as a value of `main`'s parameter.
fn parse_arg<'a>(text: &str, ty: &Ty, name: &str) -> Result<Value<'a>, String> {
    let not = |what: &str| format!("`{text}` is not {what}");

    match ty {
        Ty::Con(n, _) if INTS.contains(&n.as_str()) => {
            let whole = by_int_type!(n.as_str(), T => text.parse::<T>().ok().map(Whole::from));
            whole.map(Value::whole).ok_or_else(|| not("a whole number"))
        }
        Ty::Con(n, of) => match n.as_str() {
            "String" | "str" => Ok(Value::str(text)),
            "f64" => text.parse().map(Value::Float).map_err(|_| not("a number")),
            "f32" => text.parse().map(Value::Single).map_err(|_| not("a number")),
            "bool" => text.parse().map(Value::Bool).map_err(|_| not("`true` or `false`")),
            "char" => text.parse().map(Value::Char).map_err(|_| not("a character")),
            "Option" => parse_arg(text, &of[0], name).map(Value::some),
            _ => Err(format!("the command line can't give `main` its `{name}`")),
        },
        Ty::Tuple(parts) if parts.is_empty() => Ok(Value::str(text)),
        Ty::Var(_) | Ty::Error => Ok(Value::str(text)),
        _ => Err(format!("the command line can't give `main` its `{name}`")),
    }
}

/// Does the body use `try` or `fail` outside nested closures and functions?
pub fn fn_is_fallible(f: &FnDef) -> bool {
    expr_fallible(&f.body)
}

fn expr_fallible(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Try { .. } => true,
        ExprKind::Closure { .. } | ExprKind::Function(_) => false,
        ExprKind::Field(a, _)
        | ExprKind::Unary(_, a)
        | ExprKind::Move(a)
        | ExprKind::Dyn(a)
        | ExprKind::Unsafe(a)
        | ExprKind::Await(a) => expr_fallible(a),
        ExprKind::Ref { expr, .. } => expr_fallible(expr),
        ExprKind::Call(f, args) => expr_fallible(f) || args.iter().any(|a| expr_fallible(&a.value)),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => expr_fallible(a) || expr_fallible(b),
        ExprKind::Range { start, end, .. } => expr_fallible(start) || expr_fallible(end),
        ExprKind::Tuple(items) | ExprKind::Array(items) => items.iter().any(expr_fallible),
        ExprKind::Struct { fields, .. } | ExprKind::RecordUpdate { fields, .. } => {
            fields.iter().any(|(_, e)| expr_fallible(e))
        }
        ExprKind::If { cond, then, else_ } => {
            expr_fallible(cond) || expr_fallible(then) || else_.as_ref().is_some_and(|e| expr_fallible(e))
        }
        ExprKind::IfLet { value, then, else_, .. } => {
            expr_fallible(value) || expr_fallible(then) || else_.as_ref().is_some_and(|e| expr_fallible(e))
        }
        ExprKind::Match { scrutinee, arms } => expr_fallible(scrutinee) || arms.iter().any(|a| expr_fallible(&a.body)),
        ExprKind::Block(stmts) => stmts.iter().any(stmt_fallible),
        ExprKind::Str(parts) => parts.iter().any(|p| matches!(p, StrPart::Hole { expr, .. } if expr_fallible(expr))),
        _ => false,
    }
}

fn stmt_fallible(s: &Stmt) -> bool {
    match s {
        Stmt::Fail { .. } => true,
        Stmt::Let { value, else_, .. } => expr_fallible(value) || else_.as_ref().is_some_and(expr_fallible),
        Stmt::Assign { target, value, .. } => expr_fallible(target) || expr_fallible(value),
        Stmt::For { iter, body, .. } => expr_fallible(iter) || expr_fallible(body),
        Stmt::While { cond, body, .. } => expr_fallible(cond) || expr_fallible(body),
        Stmt::Return { value, guard, .. } => {
            value.as_ref().is_some_and(expr_fallible) || guard.as_ref().is_some_and(expr_fallible)
        }
        Stmt::Expr(e) => expr_fallible(e),
        _ => false,
    }
}

/// What `follow` found on its way to a place.
#[derive(Default)]
struct Path<'a> {
    indices: Vec<Value<'a>>,
    /// How many of them it has passed this time.
    passed: usize,
    /// Going there again would call something a second time.
    has_call: bool,
}

/// What is worked out already of `m[i][j]`: the keys, and the indices on the way to `m`.
#[derive(Default)]
struct Known<'a> {
    keys: IntoIter<Value<'a>>,
    path: Path<'a>,
}

fn is_mut_ref(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Ref { mutable: true, .. })
}

fn is_builtin(callee: &Value, builtin: &str) -> bool {
    matches!(callee, Value::Func(f) if matches!(&**f, Func::Builtin { name, .. } if name == builtin))
}
