//! Which engine runs a program, and the start and the end of a run.

use super::library::read_int;
use super::make;
use super::run::{Machine, Out};
use super::steps::{Code, Width};
use super::types::FormId;
use super::value::Value;
use crate::arguments::{self, Flag, Stop, Texts};
use crate::ast::Span;
use crate::core::Program;
use crate::eval::{Output, RtError, Stream, World};
use crate::link::Sources;
use crate::usage::{help, usage, Parameter};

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
    arguments: Vec<Argument>,
    /// What the docs of `main` say.
    about: String,
    gives_code: bool,
    error: Option<Failure>,
}

/// The error that `main` can give.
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
    /// Or what it is missing for that.
    pub fn new(program: &Program, sources: &Sources, library: &[Span]) -> Result<Ready, String> {
        let (code, arguments, error) = make::make(program, sources, library)?;
        Ok(Ready { code, arguments, about: program.about.clone(), gives_code: program.gives_code, error })
    }

    /// Gives the code that the program ends with.
    pub fn run(&self, world: World) -> (Result<i32, RtError>, Output) {
        let mut m = Machine::new(&self.code, world);
        let result = self.run_in(&mut m).or_else(|out| {
            debug_assert!(out == Out::Stop, "`main` has no loop around it");
            let mut error = m.stopped.take().expect("whoever stops says why");
            error.leave_out_main();
            error.exit_code().map(i32::from).ok_or(*error)
        });
        m.flush();
        (result, m.world.out)
    }

    fn run_in(&self, m: &mut Machine) -> Result<i32, Out> {
        // A constant can lead to one before it.
        m.base = self.code.fixed.len();
        m.stack.resize_with(m.base + self.code.fixed_slots, Value::default);

        for (at, step) in self.code.fixed.iter().enumerate() {
            m.stack[at] = step.value(m)?;
        }

        m.stack.truncate(m.base);
        let given = std::mem::take(&mut m.world.args);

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
                        (None, Some(default)) => m.call(default, 0)?,
                        (None, None) => Value::Empty,
                    };
                    m.stack.push(value);
                }
            }
        }

        let result = m.call(self.code.main, 0)?;

        let result = match &self.error {
            None => result,
            Some(error) => match result.into_result() {
                Ok(result) => result,
                Err(why) => {
                    let why = match error.text {
                        Some(text) => m.text_of(why, error.form, text)?,
                        None => {
                            let mut text = String::new();
                            m.display(&why, error.form, &mut text);
                            text
                        }
                    };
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
        let given = arguments::read::<true>(program, &texts, &flags, given)?;
        let mut others = given.positional.iter();
        let read = |kind: &Kind, text: &str| {
            kind.read(text).map_err(|what| Stop::from(format!("`{text}` is not {what}\n{usage}")))
        };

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
    /// Or what the text is not.
    fn read(&self, text: &str) -> Result<Value, &'static str> {
        match self {
            Kind::Text | Kind::Rest(_) => Ok(Value::text(text)),
            Kind::Whole(width) => read_int(text, *width).map(Value::Int).ok_or("a whole number"),
            Kind::Float => text.parse().map(Value::Float).map_err(|_| "a number"),
            Kind::Single => text.parse().map(Value::Single).map_err(|_| "a number"),
            Kind::Bool => text.parse().map(Value::Bool).map_err(|_| "`true` or `false`"),
            Kind::Char => text.parse().map(Value::Char).map_err(|_| "a character"),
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
        if self.printed.len() > 8192 || !matches!(self.world.out, Output::Stdout) {
            self.flush();
        }
    }

    pub fn flush(&mut self) {
        use std::io::Write;

        if self.printed.is_empty() {
            return;
        }

        match &mut self.world.out {
            Output::Stdout => {
                let mut stdout = std::io::stdout().lock();
                _ = stdout.write_all(&self.printed);
                _ = stdout.flush();
            }
            Output::Capture(text) => text.push_str(&String::from_utf8_lossy(&self.printed)),
            Output::Live(write) => write(Stream::Out, &String::from_utf8_lossy(&self.printed)),
        }

        self.printed.clear();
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
