//! Which step does what a function of the library does.

use super::super::library as does;
use super::super::place::Place;
use super::super::show;
use super::super::steps::{Assert, Do, Native, Step, Width};
use super::{block, Made, Maker};
use crate::core::{is_changed_part, Expr, Kind as Is, Ty};

fn native(run: Native, given: impl Into<Box<[Step]>>) -> Do {
    Do {
        run,
        given: given.into(),
        at: 0,
        form: 0,
        width: Width::I64,
        from: Width::I64,
        is_bare: false,
        is_quiet: false,
    }
}

/// What `rest` is in `[first, rest.., last]`.
pub(super) fn rest_of(list: Step, before: usize, after: usize) -> Step {
    Step::Do(Box::new(native(does::rest, [list, Step::Int(before as i64), Step::Int(after as i64)])))
}
/// The end of a range with its last number in it.
pub(super) fn after(last: Step, width: Width, at: u32) -> Step {
    Step::Do(Box::new(Do { at, width, ..native(does::after, [last]) }))
}

/// What a function of the library has to know about the types of its call.
enum Needs {
    Nothing,
    /// The form of what is behind its first argument, or of its items.
    Form,
    /// The same for the items of a Vector, or of anything that gives items.
    Item,
}

impl<'p> Maker<'p> {
    /// A function of `std/core`: those of a Vector and a String have no body here, because both
    /// are made in another way.
    pub(super) fn core(&mut self, name: &str, given: &'p [Expr], e: &'p Expr) -> Made<Option<Step>> {
        let (run, needs): (Native, Needs) = match name {
            "vector_new" => (does::vector_new, Needs::Nothing),
            "vector_with_capacity" => (does::vector_with_capacity, Needs::Nothing),
            "vector_len" | "string_len" => (does::len, Needs::Nothing),
            "vector_is_empty" | "string_is_empty" => (does::is_empty, Needs::Nothing),
            "vector_push" => (does::vector_push, Needs::Nothing),
            "vector_pop" => (does::vector_pop, Needs::Nothing),
            "vector_last_mut" => (does::vector_last_mut, Needs::Nothing),
            "vector_reverse" => (does::vector_reverse, Needs::Nothing),
            "vector_extend" => (does::vector_extend, Needs::Nothing),
            "vector_contains" => (does::vector_contains, Needs::Item),
            "vector_filled" => {
                let form = self.form(&given[1].ty)?;
                return Ok(Some(self.library_step(Do { form, ..native(does::vector_filled, []) }, given, e)?));
            }
            // How much room there is doesn't matter here.
            "vector_fit" | "vector_reserve" => (does::drop, Needs::Nothing),

            // The bytes of a text are the text itself.
            "string_bytes" => return self.step(&given[0]).map(Some),
            "string_with_capacity" => (does::string_with_capacity, Needs::Nothing),
            "string_of_char" => (does::string_of_char, Needs::Nothing),
            "string_clear" => (does::string_clear, Needs::Nothing),
            "string_pop" => (does::string_pop, Needs::Nothing),
            "string_insert" => (does::string_insert, Needs::Nothing),
            "string_remove" => (does::string_remove, Needs::Nothing),
            "string_push" => (does::string_push, Needs::Nothing),
            "string_push_str" => (does::string_push_str, Needs::Nothing),
            "string_trim" => (does::string_trim, Needs::Nothing),
            "string_trim_start" => (does::string_trim_start, Needs::Nothing),
            "string_trim_end" => (does::string_trim_end, Needs::Nothing),
            "string_words" => (does::string_words, Needs::Nothing),
            "string_lines" => (does::string_lines, Needs::Nothing),
            "string_split" => (does::string_split, Needs::Nothing),
            "string_chars" => (does::string_chars, Needs::Nothing),
            "string_starts_with" => (does::string_starts_with, Needs::Nothing),
            "string_ends_with" => (does::string_ends_with, Needs::Nothing),
            "string_contains" => (does::string_contains, Needs::Nothing),
            "string_find" => (does::string_find, Needs::Nothing),
            "string_search_from" => (does::string_search_from, Needs::Nothing),
            "string_get" => (does::string_get, Needs::Nothing),
            "string_replace" => (does::string_replace, Needs::Nothing),
            "string_repeat" => (does::string_repeat, Needs::Nothing),
            name if name.starts_with("vector_") || name.starts_with("string_") => {
                return Err(format!("`{}`", name.replacen('_', ".", 1)))
            }
            _ => return Ok(None),
        };
        self.with_types(native(run, []), needs, given, e).map(Some)
    }

    fn with_types(&mut self, of: Do, needs: Needs, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let form = match needs {
            Needs::Nothing => 0,
            Needs::Form => self.form(given[0].ty.strip())?,
            Needs::Item => self.form(item_of(&given[0].ty)?)?,
        };
        let is_bare = match &e.ty {
            Ty::Option(_) => self.is_bare(&e.ty),
            // Or the one that it gets.
            _ => given.first().is_some_and(|x| self.is_bare(x.ty.strip())),
        };
        self.library_step(Do { form, is_bare, ..of }, given, e)
    }
    fn library_step(&mut self, of: Do, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let (given, at) = (self.steps(given)?, self.at(&e.span));
        Ok(Step::Do(Box::new(Do { given, at, ..of })))
    }

    pub(super) fn std(&mut self, name: &str, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        if let Some((group, _)) = name.split_once('.') {
            match group {
                "int" | "float" | "char" | "range" => return self.number_step(name, given, e),
                "items" | "steps" => return self.items_step(name, given, e),
                _ => {}
            }
        }

        let (run, needs): (Native, Needs) = match name {
            "print" => (show::print, Needs::Form),
            "eprint" => (show::eprint, Needs::Form),
            "clone" => {
                let form = self.form(given[0].ty.strip_one())?;
                return self.library_step(Do { form, ..native(does::clone, []) }, given, e);
            }
            "drop" => (does::drop, Needs::Nothing),
            "replace" => (does::replace, Needs::Nothing),
            "cmp" => (does::cmp, Needs::Form),
            "refuse" => (does::refuse, Needs::Nothing),
            // Only a built program with `--debug` looks at it.
            "debug_check" => return Ok(Step::Empty),
            "assert" => return self.assert(&given[0]),
            "default" => return self.default_of(&e.ty),
            "index.inside" => return self.step(&given[0]),
            "index.first" => return self.step(&given[1]),
            "error.new" => (does::error_new, Needs::Nothing),

            crate::constants::LENT | crate::constants::VALUE => {
                let at = Place::Fixed(self.constant(&given[0])?);
                return Ok(if self.is_small(&given[0].ty) { Step::Copy(at) } else { Step::Lend(at) });
            }
            crate::constants::COPIED => {
                let Is::Ref(item) = &given[0].kind else { return Err(format!("`{name}`")) };
                return Ok(Step::Copy(self.place(item)?));
            }

            "option.is_some" => (does::option_is_some, Needs::Nothing),
            "option.is_none" => (does::option_is_none, Needs::Nothing),
            "option.unwrap" => (does::option_unwrap, Needs::Nothing),
            "option.expect" => (does::option_expect, Needs::Nothing),
            "option.unwrap_or" => (does::option_unwrap_or, Needs::Nothing),
            "option.lent" => (does::option_lent, Needs::Nothing),
            "result.is_ok" => (does::result_is_ok, Needs::Nothing),
            "result.is_err" => (does::result_is_err, Needs::Nothing),
            "result.expect" => (does::result_expect, Needs::Nothing),
            "result.unwrap_or" => (does::result_unwrap_or, Needs::Nothing),
            "result.unwrap" => {
                let Ty::Result(_, error) = &given[0].ty else { return Err(format!("`{name}`")) };
                let form = self.form(error)?;
                return self.library_step(Do { form, ..native(does::result_unwrap, []) }, given, e);
            }

            "vector.insert" => (does::vector_insert, Needs::Nothing),
            "vector.remove" => (does::vector_remove, Needs::Nothing),
            "vector.swap" | "part.swap" => (does::vector_swap, Needs::Nothing),
            "vector.split_off" => (does::vector_split_off, Needs::Nothing),
            "vector.last_held" => (does::vector_last_held, Needs::Nothing),
            "vector.sort" | "vector.sort_numbers" => (does::vector_sort, Needs::Item),
            "vector.cut" | "vector.cut_from" => (does::vector_cut, Needs::Nothing),
            "vector.slice" | "vector.slice_from" => (does::vector_slice, Needs::Nothing),
            "vector.part" | "vector.part_from" => (does::vector_part, Needs::Nothing),
            "part.reverse" => (does::vector_reverse, Needs::Nothing),
            "part.fill" => (does::part_fill, Needs::Item),

            "string.part" => (does::string_part, Needs::Nothing),
            "string.write" if *given[0].ty.strip() == Ty::Str => {
                let Is::Ref(text) = &given[1].kind else { return Err(format!("`{name}`")) };
                let given = [self.step(&given[0])?, self.step(text)?];
                return Ok(Step::Do(Box::new(native(does::string_write, given))));
            }
            "string.lower" => (does::string_lower, Needs::Nothing),
            "string.upper" => (does::string_upper, Needs::Nothing),
            "string.from_utf8" => (does::string_from_utf8, Needs::Nothing),
            "string.each_char" => (does::string_each_char, Needs::Nothing),
            "string.each_word" => (does::string_each_word, Needs::Nothing),
            "string.each_line" => (does::string_each_line, Needs::Nothing),
            "string.each_line_with" => (does::string_each_line_with, Needs::Nothing),
            "string.each_part" => (does::string_each_part, Needs::Nothing),
            "string.parse" | "string.parse_quiet" | "string.parse_base" | "string.parse_base_quiet" => {
                let Ty::Result(ty, _) = &e.ty else { return Err(format!("`{name}`")) };
                let (run, width): (Native, Width) = match &**ty {
                    Ty::Int(_) if name.starts_with("string.parse_base") => (does::string_parse_base, self.width(ty)?),
                    Ty::Int(_) => (does::string_parse_int, self.width(ty)?),
                    Ty::Float("f32") => (does::string_parse_single, Width::I64),
                    Ty::Float(_) => (does::string_parse_float, Width::I64),
                    ty => return Err(format!("a `{ty}` from a text")),
                };
                let is_quiet = name.ends_with("_quiet");
                return self.library_step(Do { width, is_quiet, ..native(run, []) }, given, e);
            }
            _ => return Err(format!("`{name}`")),
        };
        self.with_types(native(run, []), needs, given, e)
    }

    /// The number of a constant, which is worked out before the program starts.
    pub(super) fn constant(&mut self, value: &'p Expr) -> Made<u32> {
        self.form(&value.ty)?;
        let slots = std::mem::take(&mut self.slots);
        let step = self.step(value)?;
        self.fixed_slots = self.fixed_slots.max(std::mem::replace(&mut self.slots, slots));
        Ok(self.fix(step))
    }

    /// What works with numbers and characters.
    fn number_step(&mut self, name: &str, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let of = match given.first().map(|x| x.ty.strip()) {
            Some(Ty::Range(t)) => t,
            Some(ty) => ty,
            None => &Ty::Unit,
        };
        let gives = match &e.ty {
            Ty::Option(t) | Ty::Result(t, _) => t,
            ty => ty,
        };
        let from = if let Ty::Int(_) = of { self.width(of)? } else { Width::I64 };
        let width = if let Ty::Int(_) = gives { self.width(gives)? } else { Width::I64 };

        let run: Native = match name {
            // Nothing can go wrong, or change.
            "int.from" if matches!(of, Ty::Int(_)) && width.holds(from) => return self.step(&given[0]),
            "float.from" if *of == e.ty => return self.step(&given[0]),
            "int.from" => does::int_from,
            "int.truncate_from" => does::int_truncate_from,
            "int.try_from" | "int.try_from_quiet" => does::int_try_from,
            "float.from" if e.ty == Ty::Float("f32") => does::single_from,
            "float.from" => does::float_from,
            "char.from" => does::char_from,
            "char.try_from" | "char.try_from_quiet" => does::char_try_from,

            "int.abs" => does::int_abs,
            "int.min" => does::int_min,
            "int.max" => does::int_max,
            "int.clamp" => does::int_clamp,
            "int.pow" => does::int_pow,
            "int.isqrt" => does::int_isqrt,
            "int.div_ceil" => does::int_div_ceil,
            "int.checked_add" => does::int_checked_add,
            "int.checked_sub" => does::int_checked_sub,
            "int.checked_mul" => does::int_checked_mul,
            "int.saturating_add" => does::int_saturating_add,
            "int.saturating_sub" => does::int_saturating_sub,
            "int.saturating_mul" => does::int_saturating_mul,
            "int.count_ones" => does::int_count_ones,
            "int.leading_zeros" => does::int_leading_zeros,
            "int.trailing_zeros" => does::int_trailing_zeros,
            "int.is_power_of_two" => does::int_is_power_of_two,
            "int.next_power_of_two" => does::int_next_power_of_two,
            "int.rotate_left" => does::int_rotate_left,
            "int.rotate_right" => does::int_rotate_right,
            "int.to_le_bytes" => does::int_to_le_bytes,
            "int.to_be_bytes" => does::int_to_be_bytes,
            "int.from_le_bytes" => does::int_from_le_bytes,
            "int.from_be_bytes" => does::int_from_be_bytes,

            "float.sqrt" => does::float_sqrt,
            "float.abs" => does::float_abs,
            "float.floor" => does::float_floor,
            "float.ceil" => does::float_ceil,
            "float.round" => does::float_round,
            "float.trunc" => does::float_trunc,
            "float.fract" => does::float_fract,
            "float.sin" => does::float_sin,
            "float.cos" => does::float_cos,
            "float.tan" => does::float_tan,
            "float.asin" => does::float_asin,
            "float.acos" => does::float_acos,
            "float.atan" => does::float_atan,
            "float.exp" => does::float_exp,
            "float.ln" => does::float_ln,
            "float.log2" => does::float_log2,
            "float.log10" => does::float_log10,
            "float.atan2" => does::float_atan2,
            "float.pow" => does::float_pow,
            "float.min" => does::float_min,
            "float.max" => does::float_max,
            "float.clamp" => does::float_clamp,
            "float.mul_add" => does::float_mul_add,
            "float.is_nan" => does::float_is_nan,
            "float.is_infinite" => does::float_is_infinite,
            "float.is_finite" => does::float_is_finite,
            "float.ieee_eq" => does::float_ieee_eq,
            "float.total_cmp" => does::float_total_cmp,

            "char.is_digit" => does::char_is_digit,
            "char.is_alphabetic" => does::char_is_alphabetic,
            "char.is_alphanumeric" => does::char_is_alphanumeric,
            "char.is_whitespace" => does::char_is_whitespace,
            "char.is_uppercase" => does::char_is_uppercase,
            "char.is_lowercase" => does::char_is_lowercase,
            "char.is_punctuation" => does::char_is_punctuation,
            "char.to_digit" => does::char_to_digit,
            "char.lower" => does::char_lower,
            "char.upper" => does::char_upper,
            "char.as_text" => does::char_as_text,

            "range.start" => does::range_start,
            "range.end" => does::range_end,
            "range.len" => does::range_len,
            _ => return Err(format!("`{name}`")),
        };
        let is_bare = self.is_bare(&e.ty);
        let is_quiet = name.ends_with("_quiet");
        self.library_step(Do { width, from, is_bare, is_quiet, ..native(run, []) }, given, e)
    }

    /// What goes through the items of something.
    fn items_step(&mut self, name: &str, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let item = item_of(&given[0].ty)?;

        let run: Native = match (name, item.strip()) {
            ("items.owned", _) => return self.step(&given[0]),
            ("items.copied", _) => does::items_copied,
            ("items.borrowed", _) => does::items_borrowed,
            ("items.range", _) => does::items_range,
            ("items.collect", _) => does::items_collect,
            ("items.count", _) => does::items_count,
            ("items.sum" | "items.sum_fits", Ty::Float("f32")) => does::singles_sum,
            ("items.sum" | "items.sum_fits", Ty::Float(_)) => does::floats_sum,
            ("items.sum" | "items.sum_fits", Ty::Int(_)) => does::items_sum,
            ("items.product", Ty::Float("f32")) => does::singles_product,
            ("items.product", Ty::Float(_)) => does::floats_product,
            ("items.product", Ty::Int(_)) => does::items_product,
            ("items.max", _) => does::items_max,
            ("items.min", _) => does::items_min,
            ("items.join", _) => does::items_join,
            ("items.all_ok", _) => does::items_all_ok,
            ("items.all_some", _) => does::items_all_some,
            ("items.unzip", _) => does::items_unzip,
            ("items.is_empty", _) => does::items_is_empty,
            ("items.first", _) => does::items_first,
            ("items.last", _) => does::items_last,
            ("steps.last", _) => does::steps_last,
            ("items.get", _) => does::items_get,
            ("items.contains", _) => does::items_contains,
            _ => return Err(format!("`{name}`")),
        };
        let form = self.form(item)?;
        let whole = if let Ty::Int(_) = item.strip() { self.width(item.strip())? } else { Width::I64 };
        let is_bare = self.is_bare(if name == "items.all_some" { item } else { &e.ty });
        self.library_step(Do { form, width: whole, from: whole, is_bare, ..native(run, []) }, given, e)
    }

    /// `T.default`
    fn default_of(&mut self, ty: &Ty) -> Made<Step> {
        Ok(match ty {
            Ty::Unit => Step::Empty,
            Ty::Bool => Step::Bool(false),
            Ty::Char => Step::Char('\0'),
            Ty::Int(_) => {
                self.width(ty)?;
                Step::Int(0)
            }
            Ty::Float(_) => self.real(ty, 0.0)?,
            Ty::Str => Step::Text("".into()),
            Ty::Vector(_) => Step::Many([].into()),
            Ty::Option(_) if self.is_bare(ty) => Step::Empty,
            Ty::Option(_) => Step::Tag(super::super::value::NONE),
            Ty::Tuple(parts) => Step::Many(parts.iter().map(|ty| self.default_of(ty)).collect::<Made<_>>()?),
            ty => return Err(format!("`{ty}.default`")),
        })
    }

    /// Both sides of a comparison are worked out once, and an error shows them.
    fn assert(&mut self, what: &'p Expr) -> Made<Step> {
        let mut steps = Vec::new();

        let (test, sides) = match &what.kind {
            Is::Compare(op, a, b) => {
                let sides = [(self.slot(), self.form(&a.ty)?), (self.slot(), self.form(&b.ty)?)];

                for (side, x) in sides.iter().zip([a, b]) {
                    steps.push(Step::Let(side.0, Box::new(self.step(x)?)));
                }

                let [a_kept, b_kept] = sides.map(|side| Step::Copy(Place::Local(side.0)));
                (self.comparison_of(*op, (a_kept, &a.ty), (b_kept, &b.ty), &what.span)?, Some(sides))
            }
            _ => (self.step(what)?, None),
        };
        steps.push(Step::Assert(Box::new(Assert { test, sides, at: self.at(&what.span) })));
        Ok(block(steps))
    }

    /// `&xs[2..5]`, if it is that.
    pub(super) fn part(&mut self, e: &'p Expr) -> Made<Option<Step>> {
        if crate::core::is_part(e) {
            return self.step(e).map(Some);
        }

        self.part_to_change(e)
    }
    /// `&mut xs[2..5]`
    pub(super) fn part_to_change(&mut self, e: &'p Expr) -> Made<Option<Step>> {
        if !is_changed_part(e) {
            return Ok(None);
        }

        let Is::Index(list, places) = &e.kind else { return Ok(None) };
        let list = match self.part_to_change(list)? {
            Some(part) => part,
            None => Step::Lend(self.place(list)?),
        };
        let places = match &places.kind {
            Is::Std("places.from", start) => self.step(&start[0])?,
            _ => self.step(places)?,
        };
        let at = self.at(&e.span);
        Ok(Some(Step::Do(Box::new(Do { at, ..native(does::vector_part, [list, places]) }))))
    }
}

/// The type of what a Vector, a range or a chain gives.
fn item_of(ty: &Ty) -> Made<&Ty> {
    match ty {
        Ty::Ref(t) | Ty::RefMut(t) | Ty::Lazy(t) => item_of(t),
        Ty::Vector(t) | Ty::Range(t) => Ok(t),
        ty => Err(format!("the items of a `{ty}`")),
    }
}
