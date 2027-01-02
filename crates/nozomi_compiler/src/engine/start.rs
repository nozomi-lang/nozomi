//! Which engine runs a program, and the start and the end of a run.

use super::library::read_int;
use super::make;
use super::run::{Machine, Out};
use super::steps::{At, Code, Width};
use super::types::FormId;
use super::value::Value;
use crate::arguments::{self, Flag, Stop, Texts};
use crate::ast::Span;
use crate::core::Program;
use crate::link::Sources;
use crate::usage::{help, usage, Parameter};
use crate::world::{is_printed, Output, RtError, Stream, World};

/// What `NOZOMI_ENGINE` says, which is only for the tests of the compiler.
#[derive(Clone, Copy, PartialEq)]
pub enum Choice {
    /// The new engine runs what it can.
    Usual,
    New,
    Old,
}

pub fn chosen() -> Choice {
    match std::env::var("NOZOMI_ENGINE").as_deref() {
        Ok("new") => Choice::New,
        Ok("old") => Choice::Old,
        _ => Choice::Usual,
    }
}

/// A program that the engine can run.
pub struct Ready {
    code: Code,
    /// `main`, or each test.
    starts: Vec<Start>,
    /// Of `main`.
    arguments: Vec<Argument>,
    /// What the docs of `main` say.
    about: String,
    gives_code: bool,
}

/// A function that a program can start with.
pub struct Start {
    pub function: u32,
    pub at: At,
    pub error: Option<Failure>,
}

/// The error that it can give.
pub struct Failure {
    pub form: FormId,
    /// The function that gives its text, if it has a `Display` of its own.
    pub text: Option<u32>,
}

/// A parameter of `main`.
pub struct Argument {
    pub name: String,
    pub docs: String,
    pub is_flag: bool,
    pub kind: Kind,
    /// The function that gives its value if it is missing.
    pub default: Option<u32>,
}

/// What an argument is read as.
pub enum Kind {
    Text,
    Whole(Width),
    Float,
    Single,
    Bool,
    Char,
    Option(Box<Kind>),
    /// All that are left.
    Rest(Box<Kind>),
}

impl Ready {
    /// Or what it is missing for that. It starts with one of these functions.
    pub fn new(program: &Program, starts: &[String], sources: &Sources, library: &[Span]) -> Result<Ready, String> {
        // Only `main` gets arguments and gives a code. A test does neither.
        let is_main = starts.contains(&program.main);
        let args = if is_main { &*program.args } else { &[] };
        // A file with functions alone runs nothing.
        let starts = if is_main && program.main.is_empty() { &[] } else { starts };
        let (code, starts, arguments) = make::make(program, starts, args, sources, library)?;
        let gives_code = is_main && program.gives_code;
        Ok(Ready { code, starts, arguments, about: program.about.clone(), gives_code })
    }

    /// Would it use all cores if it was built?
    pub fn is_parallel(&self) -> bool {
        self.code.is_parallel
    }

    /// Gives the code that the program ends with.
    pub fn run(&self, world: World) -> (Result<i32, RtError>, Output) {
        let Some(start) = self.starts.first() else { return (Ok(0), world.out) };
        let (result, out) = self.run_from(start, world);
        (result.or_else(|error| error.exit_code().map(i32::from).ok_or(error)), out)
    }

    /// Runs the test with this number, and gives what it prints.
    pub fn run_test(&self, number: usize, world: World) -> (Result<i32, RtError>, String) {
        let (result, out) = self.run_from(&self.starts[number], world);
        let said = if let Output::Capture(said) = out { said } else { String::new() };
        (result.map_err(RtError::in_test), said)
    }

    /// Works out the constant that the start with this number gives, or says why it can't be made.
    pub fn work_out(&self, number: usize) -> Result<(), RtError> {
        // On a web page, only the page knows the time.
        let (clock, unix_millis) = (|| 0, || 0);
        let said = Output::Capture(String::new());
        let world = World { has_system: false, clock, unix_millis, ..World::new(vec![], said) };
        self.run_from(&self.starts[number], world).0.map(|_| ())
    }

    fn run_from(&self, start: &Start, world: World) -> (Result<i32, RtError>, Output) {
        super::ends::forget_all();
        let mut m = Machine::new(&self.code, world);
        let result = self.run_in(&mut m, start).map_err(|out| {
            debug_assert!(out == Out::Stop, "`main` has no loop around it");
            let mut error = m.stopped.take().expect("whoever stops says why");
            error.leave_out_main();
            *error
        });
        let is_done = m.is_flushed();
        let code = result.as_ref().map_or_else(|error| error.exit_code().map(i32::from), |code| Some(*code));
        let result = if !is_done && code == Some(0) { Ok(1) } else { result };
        (result, m.world.out)
    }

    fn run_in(&self, m: &mut Machine, start: &Start) -> Result<i32, Out> {
        // A constant can lead to one before it.
        m.base = self.code.fixed.len();
        m.stack.resize_with(m.base + self.code.fixed_slots, Value::default);

        for (at, step) in self.code.fixed.iter().enumerate() {
            m.stack[at] = step.value(m)?;
        }

        m.stack.truncate(m.base);
        m.stack.resize_with(m.base + self.code.kept_slots, Value::default);
        let given = m.world.args.clone();

        match self.read(&m.world.program, given) {
            Err(stop) if stop.is_help => {
                m.printed.extend_from_slice((stop.text + "\n").as_bytes());
                return Ok(0);
            }
            Err(stop) => {
                m.write_err(&(stop.text + "\n"));
                return Ok(2);
            }
            Ok(values) => {
                for (value, argument) in values.into_iter().zip(&self.arguments) {
                    let value = match (value, argument.default) {
                        (Some(value), _) => value,
                        (None, Some(default)) => m.call(default, start.at)?,
                        (None, None) => Value::Empty,
                    };
                    m.stack.push(value);
                }
            }
        }

        let result = m.call(start.function, start.at)?;

        let result = match &start.error {
            None => result,
            Some(error) => match result.into_result() {
                Ok(result) => result,
                Err(why) => {
                    let why = match error.text {
                        Some(text) => m.text_of(why, error.form, text)?,
                        None => {
                            let mut text = String::new();
                            m.display(&why, error.form, &mut text);
                            m.was_room(start.at)?;
                            text
                        }
                    };
                    m.is_flushed();
                    m.write_err(&format!("error: {why}\n"));
                    return Ok(1);
                }
            },
        };
        Ok(if self.gives_code { result.int() as i32 } else { 0 })
    }

    /// The values that the command line gives, and `None` where it has none.
    fn read(&self, program: &str, given: Vec<String>) -> Result<Vec<Option<Value>>, Stop> {
        if self.arguments.is_empty() {
            return Ok(Vec::new());
        }

        let is_switch = |a: &Argument| a.is_flag && matches!(a.kind, Kind::Bool);
        let parameters: Vec<Parameter> = (self.arguments.iter())
            .map(|a| Parameter {
                name: &a.name,
                docs: &a.docs,
                is_flag: a.is_flag,
                may_be_missing: a.default.is_some() || matches!(a.kind, Kind::Option(_)),
                is_switch: is_switch(a),
            })
            .collect();
        let texts = Texts { about: &self.about, usage: &usage(&parameters), help: &help(&parameters) };
        let usage = texts.usage(program);
        let flags = self.arguments.iter().filter(|a| a.is_flag);
        let flags: Vec<Flag> = flags.map(|a| Flag { name: &a.name, is_switch: is_switch(a) }).collect();
        let given = arguments::read(program, &texts, &flags, given)?;
        let mut others = given.positional.iter();
        let read = |kind: &Kind, text: &str| kind.read(text).map_err(|why| Stop::from(format!("{why}\n{usage}")));

        let mut values = Vec::new();

        for argument in &self.arguments {
            values.push(match &argument.kind {
                kind if argument.is_flag => match given.flags.iter().rev().find(|f| f.0 == argument.name) {
                    Some((_, None)) => Some(Value::Bool(true)),
                    Some((_, Some(text))) => Some(read(kind, text)?),
                    None if argument.default.is_some() || matches!(kind, Kind::Option(_)) => None,
                    None => return Err(Stop::from(usage)),
                },
                Kind::Rest(kind) => {
                    let all = others.by_ref().map(|text| read(kind, text));
                    Some(Value::many(all.collect::<Result<_, _>>()?))
                }
                kind => match others.next() {
                    Some(text) => Some(read(kind, text)?),
                    None => return Err(Stop::from(usage)),
                },
            });
        }

        Ok(values)
    }
}

impl Kind {
    /// Or why the text is none.
    fn read(&self, text: &str) -> Result<Value, String> {
        let not = |what: &str| format!("`{text}` is not {what}");

        match self {
            Kind::Text | Kind::Rest(_) => Ok(Value::text(text)),
            Kind::Whole(width) => read_int(text, *width)
                .ok_or_else(|| crate::unfit(text, 10, width.name()).unwrap_or_else(|| not("a whole number"))),
            Kind::Float => text.parse().map(Value::Float).map_err(|_| not("a number")),
            Kind::Single => text.parse().map(Value::Single).map_err(|_| not("a number")),
            Kind::Bool => text.parse().map(Value::Bool).map_err(|_| not("`true` or `false`")),
            Kind::Char => text.parse().map(Value::Char).map_err(|_| not("a character")),
            // An Option of each of these is bare.
            Kind::Option(kind) => kind.read(text),
        }
    }
}

impl Machine<'_> {
    /// What this function gives for a borrow of the error.
    fn text_of(&mut self, error: Value, form: FormId, function: u32) -> Result<String, Out> {
        let slot = self.stack.len() as u32;
        self.stack.push(error);

        let borrow = match self.code.is_small[form as usize] {
            true => self.stack[slot as usize].copy(),
            false => self.lend_slot(slot),
        };
        self.stack.push(borrow);
        let text = self.call(function, 0)?;
        Ok(self.with_text(&text, str::to_string))
    }

    /// Gives the output away what was printed, if it is enough or if somebody waits for it.
    #[inline]
    pub fn pass_on(&mut self) {
        if self.printed.len() > self.world.kept_bytes || !matches!(self.world.out, Output::Stdout) {
            self.flush();
        }
    }

    /// If nobody takes what was printed, the program ends, as a built one does.
    pub fn flush(&mut self) {
        if !self.is_flushed() {
            std::process::exit(1);
        }
    }

    /// At the end of a program, its own code or error counts more than output that nobody took.
    fn is_flushed(&mut self) -> bool {
        if self.printed.is_empty() {
            return true;
        }

        let mut is_done = true;

        match &mut self.world.out {
            Output::Stdout => is_done = is_printed(&self.printed),
            Output::Capture(text) => text.push_str(&String::from_utf8_lossy(&self.printed)),
            Output::Live(write) => write(Stream::Out, &String::from_utf8_lossy(&self.printed)),
        }

        self.printed.clear();
        is_done
    }

    pub fn write_err(&mut self, text: &str) {
        self.flush();

        match &mut self.world.out {
            Output::Stdout => eprint!("{text}"),
            Output::Capture(all) => all.push_str(text),
            Output::Live(write) => write(Stream::Errors, text),
        }
    }
}
