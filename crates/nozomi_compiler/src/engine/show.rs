//! Values as text: what `print` and `#{…}` write, and the formats after a `:`.

use super::place::length;
use super::room;
use super::run::{Machine, Out};
use super::steps::{At, Do, Step, Width};
use super::times::nanos;
use super::types::{Form, FormId, Named};
use super::value::{another_type, Value, SOME};
use crate::link::Collection;
use std::fmt::Write;

/// `#{value:spec}`, as `lower::parse_spec` reads it.
pub struct Spec {
    pub kind: Option<char>,
    pub precision: Option<usize>,
    pub align: char,
    pub width: usize,
}

/// A part of a text with holes.
pub enum Piece {
    Text(Box<str>),
    /// A borrow of the value, and its form.
    Hole(Step, FormId, Option<Box<Spec>>),
    /// The values without a name in the hole before end here, and these are their slots.
    End(Box<[u32]>),
}

impl Machine<'_> {
    /// As `print` shows it.
    pub fn display(&self, v: &Value, form: FormId, out: &mut String) {
        match (&self.code.forms[form as usize], v) {
            (Form::Lent(of), v) => self.behind(v, |v| self.display(v, *of, out)),
            (Form::Text, v) => self.with_text(v, |text| out.push_str(text)),
            (Form::Char, Value::Char(c)) => out.push(*c),
            _ => self.debug(v, form, out),
        }
    }

    /// As it is shown inside something else, and for `{:?}`.
    pub fn debug(&self, v: &Value, form: FormId, out: &mut String) {
        let forms = &self.code.forms;

        match (&forms[form as usize], v) {
            (Form::Lent(of), Value::Lent(_)) => self.behind(v, |v| self.debug(v, *of, out)),
            (Form::Lent(of), v) => self.debug(v, *of, out),
            (_, Value::Node(node)) => _ = room::inside(|| self.debug(&node.borrow(), form, out)),
            (Form::Unit, _) => out.push_str("()"),
            (Form::Fun, _) => out.push_str("<function>"),
            (Form::Dyn(of), Value::Variant(v)) => self.behind(&v.first, |x| self.debug(x, of[v.tag as usize], out)),
            (Form::Pointer, _) => out.push_str("*mut"),
            (Form::Bool, v) => out.push_str(if v.bool() { "true" } else { "false" }),
            (Form::Int(width), v) => show_int(*width, v, out),
            (Form::Float, v) => show_float(v.float(), out),
            (Form::Single, Value::Single(x)) => show_single(*x, out),
            (Form::Char, Value::Char(c)) => _ = write!(out, "{c:?}"),
            (Form::Text, v) => self.with_text(v, |text| _ = write!(out, "{text:?}")),
            (Form::List(of), v) => {
                out.push('[');

                for i in 0..length(v) {
                    comma(i, out);

                    match v {
                        Value::Many(items) => self.debug(&items[i], *of, out),
                        // The bytes of a text.
                        Value::Text(text) => _ = write!(out, "{}", text.as_bytes()[i]),
                        _ => another_type(),
                    }
                }

                out.push(']');
            }
            (Form::Tuple(of), Value::Many(items)) => {
                out.push('(');

                for (i, (item, of)) in items.iter().zip(of).enumerate() {
                    comma(i, out);
                    self.debug(item, *of, out);
                }

                out.push(')');
            }
            (Form::Range(of), Value::Many(ends)) => {
                self.debug(&ends[0], *of, out);
                out.push_str("..");
                self.debug(&ends[1], *of, out);
            }
            (Form::Map(key, value), Value::Map(map)) => {
                out.push('{');

                for (i, place) in map.places().enumerate() {
                    comma(i, out);
                    self.debug(map.key(place), *key, out);
                    out.push_str(": ");
                    self.debug(map.value(place), *value, out);
                }

                out.push('}');
            }
            (Form::Struct(Named { is_duration: true, .. }), time) => out.push_str(&duration(nanos(time))),
            (Form::Struct(Named { collection: Some(what), fields, .. }), Value::Many(parts)) => {
                self.show_collection(*what, fields, parts, out);
            }
            (Form::Struct(of), Value::Many(items)) => self.record(&of.name, &of.fields, items.iter(), out),
            (Form::Atomic(of), v) => {
                out.push_str("Atomic");
                self.payload(v, *of, out);
            }
            (Form::Bare(_), Value::Empty) => out.push_str("None"),
            (Form::Bare(of), v) => {
                out.push_str("Some");
                self.payload(v, *of, out);
            }
            (Form::Enum(cases, _), v) => {
                let case = &cases[v.tag() as usize];

                match v {
                    Value::Variant(of) if case.is_record => {
                        let fields = std::iter::once(&of.first).chain(&of.others);
                        self.record(&case.name, &case.fields, fields, out);
                    }
                    Value::Variant(of) => {
                        out.push_str(&case.name);

                        for (v, (_, form)) in std::iter::once(&of.first).chain(&of.others).zip(&case.fields) {
                            self.payload(v, *form, out);
                        }
                    }
                    _ => out.push_str(&case.name),
                }
            }
            _ => another_type(),
        }
    }

    /// A collection of the library is shown as what is in it, as `shown_collection` in `rust.rs`
    /// does it.
    fn show_collection(&self, what: Collection, fields: &[(String, FormId)], parts: &[Value], out: &mut String) {
        let field = |name: &str| match fields.iter().position(|field| field.0 == name) {
            Some(i) => (&parts[i], fields[i].1),
            None => another_type(),
        };
        // The items of a Vector in it, and their form.
        let list = |name: &str| match field(name) {
            (Value::Many(items), form) => match self.code.forms[form as usize] {
                Form::List(of) => (&items[..], of),
                _ => another_type(),
            },
            _ => another_type(),
        };
        let all = |items: &mut dyn Iterator<Item = (&Value, FormId)>, ends: [char; 2], out: &mut String| {
            out.push(ends[0]);

            for (i, (item, form)) in items.enumerate() {
                comma(i, out);
                self.debug(item, form, out);
            }

            out.push(ends[1]);
        };

        match what {
            Collection::Set => {
                let (Value::Map(items), form) = field("items") else { another_type() };
                let Form::Map(key, _) = self.code.forms[form as usize] else { another_type() };
                all(&mut items.places().map(|place| (items.key(place), key)), ['{', '}'], out);
            }
            Collection::SortedMap => {
                let (root, form) = field("root");
                out.push('{');
                self.debug(root, form, out);
                out.push('}');
            }
            Collection::SortedNode => {
                let ((keys, key), (values, value), (nodes, node)) = (list("keys"), list("values"), list("nodes"));
                let mut parts = Vec::new();

                for i in 0..keys.len().max(nodes.len()) {
                    parts.extend(nodes.get(i).map(|x| self.shown(x, node)));
                    let entry = keys.get(i).zip(values.get(i));
                    parts.extend(entry.map(|(k, v)| format!("{}: {}", self.shown(k, key), self.shown(v, value))));
                }

                out.push_str(&parts.join(", "));
            }
            Collection::Deque => {
                let ((front, form), (back, _)) = (list("front"), list("back"));
                all(&mut front.iter().rev().chain(back).map(|item| (item, form)), ['[', ']'], out);
            }
            Collection::Heap => {
                let (items, form) = field("items");
                self.debug(items, form, out);
            }
            Collection::List => {
                let (nodes, node) = list("nodes");
                let Form::Struct(of) = &self.code.forms[node as usize] else { another_type() };
                // Its item, and the places before and after it.
                let item = of.fields[0].1;
                let mut at = field("first_place").0.int();
                // The place after the last one is no place.
                let next = || {
                    let Value::Many(node) = nodes.get(usize::try_from(at).ok()?)? else { another_type() };
                    at = node[2].int();
                    Some(self.in_some(&node[0], item))
                };
                all(&mut std::iter::from_fn(next), ['[', ']'], out);
            }
        }
    }
    /// What is in a `Some`, and its form.
    fn in_some<'v>(&self, v: &'v Value, form: FormId) -> (&'v Value, FormId) {
        match (&self.code.forms[form as usize], v) {
            (Form::Bare(of), v) => (v, *of),
            (Form::Enum(cases, _), Value::Variant(some)) => (&some.first, cases[SOME as usize].fields[0].1),
            _ => another_type(),
        }
    }
    fn shown(&self, v: &Value, form: FormId) -> String {
        let mut out = String::new();
        self.debug(v, form, &mut out);
        out
    }

    fn record<'v>(
        &self,
        name: &str,
        fields: &[(String, FormId)],
        values: impl Iterator<Item = &'v Value>,
        out: &mut String,
    ) {
        out.push_str(name);
        out.push_str(" { ");

        for (i, (v, (name, form))) in values.zip(fields).enumerate() {
            comma(i, out);
            out.push_str(name);
            out.push_str(": ");
            self.debug(v, *form, out);
        }

        out.push_str(" }");
    }

    /// What a variant holds stands after its name, in parentheses if it has more than one part or
    /// is a number below zero.
    pub fn payload(&self, v: &Value, form: FormId, out: &mut String) {
        let start = out.len();
        self.debug(v, form, out);
        let is_open = self.needs_parentheses(v, form);
        out.insert_str(start, if is_open { " (" } else { " " });

        if is_open {
            out.push(')');
        }
    }
    fn needs_parentheses(&self, v: &Value, form: FormId) -> bool {
        match (&self.code.forms[form as usize], v) {
            (Form::Lent(of), Value::Lent(_)) => self.behind(v, |v| self.needs_parentheses(v, *of)),
            (Form::Lent(of), v) => self.needs_parentheses(v, *of),
            (Form::Dyn(of), Value::Variant(v)) => {
                self.behind(&v.first, |x| self.needs_parentheses(x, of[v.tag as usize]))
            }
            (_, Value::Node(node)) => self.needs_parentheses(&node.borrow(), form),
            (Form::Int(Width::U128), _) => false,
            (Form::Int(width), v) => !width.is_unsigned() && v.wide() < 0,
            (Form::Float | Form::Single, v) => v.float() < 0.0,
            (Form::Bare(_), v) => !v.is_none(),
            (Form::Atomic(_), _) => true,
            (Form::Enum(cases, _), Value::Variant(of)) => !cases[of.tag as usize].is_record,
            _ => false,
        }
    }

    /// Writes the parts of a text one after the other.
    pub fn write(&mut self, pieces: &[Piece], out: &mut String) -> Result<(), Out> {
        for piece in pieces {
            match piece {
                Piece::Text(text) => out.push_str(text),
                Piece::Hole(step, form, spec) => {
                    let v = step.value(self)?;

                    match spec {
                        None => self.display(&v, *form, out),
                        Some(spec) => self.write_spec(&v, *form, spec, out),
                    }
                }
                Piece::End(slots) => {
                    self.end()?;
                    slots.iter().try_for_each(|slot| self.end_slot(*slot))?;
                }
            }
        }

        Ok(())
    }

    fn write_spec(&self, v: &Value, form: FormId, spec: &Spec, out: &mut String) {
        let start = out.len();

        match (spec.kind, spec.precision) {
            (Some('?'), _) => self.debug(v, form, out),
            (Some(kind), _) => self.behind(v, |v| show_hex(v, self.width_of(form), kind == 'X', out)),
            (None, Some(p)) => self.behind(v, |v| _ = write!(out, "{:.p$}", self.as_float(v, form))),
            (None, None) => self.display(v, form, out),
        }

        let gap = spec.width.saturating_sub(out[start..].chars().count());

        if gap == 0 {
            return;
        }

        let (before, after) = match spec.align {
            '0' => {
                let sign = usize::from(out[start..].starts_with('-'));
                return out.insert_str(start + sign, &"0".repeat(gap));
            }
            '<' => (0, gap),
            '>' => (gap, 0),
            _ => (gap / 2, gap - gap / 2),
        };
        out.insert_str(start, &" ".repeat(before));
        out.extend(std::iter::repeat_n(' ', after));
    }
    /// A whole number can have a precision, too.
    fn as_float(&self, v: &Value, form: FormId) -> f64 {
        match v {
            Value::Int(n) => self.width_of(form).whole(*n) as f64,
            v => v.float(),
        }
    }
    fn width_of(&self, form: FormId) -> Width {
        match self.code.forms[form as usize] {
            Form::Int(width) => width,
            Form::Lent(of) => self.width_of(of),
            _ => another_type(),
        }
    }

    /// Gives `f` a text, or the one that a borrow leads to.
    #[inline]
    pub fn with_text<R>(&self, v: &Value, f: impl FnOnce(&str) -> R) -> R {
        match v {
            Value::Text(text) => f(text),
            borrow => self.with_part(borrow, |v, part| match (v, part) {
                (Value::Text(text), None) => f(text),
                (Value::Text(text), Some((start, end))) => f(&text[start..end]),
                _ => another_type(),
            }),
        }
    }
}

fn comma(i: usize, out: &mut String) {
    if i > 0 {
        out.push_str(", ");
    }
}

fn show_int(width: Width, v: &Value, out: &mut String) {
    _ = match width {
        Width::U128 => write!(out, "{}", v.wide() as u128),
        Width::I128 => write!(out, "{}", v.wide()),
        width if width.is_unsigned() => write!(out, "{}", v.int() as u64),
        _ => write!(out, "{}", v.int()),
    };
}
/// A built program does this with `runtime/decimals.rs`.
fn show_float(x: f64, out: &mut String) {
    _ = if x.fract() == 0.0 && x.abs() < 1e15 { write!(out, "{x:.1}") } else { write!(out, "{x}") };
}
fn show_single(x: f32, out: &mut String) {
    _ = if x.fract() == 0.0 && x.abs() < 1e15 { write!(out, "{x:.1}") } else { write!(out, "{x}") };
}
pub fn float(x: f64) -> String {
    let mut text = String::new();
    show_float(x, &mut text);
    text
}
pub fn single(x: f32) -> String {
    let mut text = String::new();
    show_single(x, &mut text);
    text
}
/// The digits of a number as the computer stores it in its type.
fn show_hex(v: &Value, width: Width, is_upper: bool, out: &mut String) {
    let bits = v.wide() as u128 & (u128::MAX >> (128 - width.bits()));
    _ = if is_upper { write!(out, "{bits:X}") } else { write!(out, "{bits:x}") };
}

/// `"#{a} and #{b}"`
pub fn format(m: &mut Machine, of: &Format) -> Result<String, Out> {
    let mut out = String::with_capacity(of.room);
    m.write(&of.pieces, &mut out)?;
    m.was_room(of.at)?;
    Ok(out)
}

pub struct Format {
    pub pieces: Box<[Piece]>,
    pub room: usize,
    pub at: At,
}

/// `print value`
pub fn print(m: &mut Machine, of: &Do) -> Result<Value, Out> {
    let v = of.given[0].value(m)?;

    if matches!(m.code.forms[of.form as usize], Form::Text) || matches!(v, Value::Text(_)) {
        let mut printed = std::mem::take(&mut m.printed);
        m.with_text(&v, |text| printed.extend_from_slice(text.as_bytes()));
        printed.push(b'\n');
        m.printed = printed;
    } else {
        let mut text = String::new();
        m.display(&v, of.form, &mut text);
        m.was_room(of.at)?;
        text.push('\n');
        m.printed.extend_from_slice(text.as_bytes());
    }

    m.pass_on();
    Ok(Value::Empty)
}
pub fn eprint(m: &mut Machine, of: &Do) -> Result<Value, Out> {
    let v = of.given[0].value(m)?;
    let mut text = String::new();
    m.display(&v, of.form, &mut text);
    m.was_room(of.at)?;
    text.push('\n');
    m.write_err(&text);
    Ok(Value::Empty)
}

/// The text of the `Display` of a Duration, as in `runtime.rs`.
pub fn duration(nanos: u64) -> String {
    let units = [(1_000_000_000, "s"), (1_000_000, "ms"), (1000, "us"), (1, "ns")];
    let (size, unit) = units.into_iter().find(|unit| nanos >= unit.0).unwrap_or((1, "ns"));

    match nanos % size {
        0 => format!("{}{unit}", nanos / size),
        _ => format!("{:.2}{unit}", nanos as f64 / size as f64),
    }
}
