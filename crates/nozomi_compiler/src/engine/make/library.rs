//! Which step does what a function of the library does.

use super::super::ends::Ends;
use super::super::library as does;
use super::super::place::Place;
use super::super::show;
use super::super::steps::{Assert, Check, Do, Native, Step, Width};
use super::super::value::{ERR, NONE, OK, SOME};
use super::constants::is_of_constant;
use super::{behind, block, is_place, Made, Maker};
use crate::core::{is_changed_part, Expr, Kind as Is, Ty};

pub(super) fn native(run: Native, given: impl Into<Box<[Step]>>) -> Do {
    Do {
        run,
        given: given.into(),
        at: 0,
        form: 0,
        width: Width::I64,
        from: Width::I64,
        is_bare: false,
        is_quiet: false,
        made: 0,
        is_copied: false,
        ends: Ends::Quietly,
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
        // A function of the program has a number at its end, as `string_0895852`.
        if crate::lower::source_name(name).is_some() {
            return Ok(None);
        }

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
            "vector_rise" => (does::vector_rise, Needs::Item),
            "vector_sink" => (does::vector_sink, Needs::Item),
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
    /// What is in a `u8??` is an Option too, so only the type of `given` says how it looks.
    fn out_of_option(&mut self, run: Native, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let is_bare = self.is_bare(given[0].ty.strip());
        self.library_step(Do { is_bare, ..native(run, []) }, given, e)
    }
    pub(super) fn library_step(&mut self, of: Do, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let given = given.iter().map(|x| self.argument_of_library(x)).collect::<Made<_>>()?;
        Ok(Step::Do(Box::new(Do { given, at: self.at(&e.span), ..of })))
    }

    /// Raw memory, pointers into it, and locks.
    fn memory_step(&mut self, name: &str, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let item = match (given.first().map(|x| &x.ty), &e.ty) {
            (Some(Ty::Ptr(t, _)), _) | (_, Ty::Ptr(t, _)) => Some(&**t),
            _ => None,
        };
        let form = if let Some(item) = item { self.form(item)? } else { 0 };
        let is_copied = item.is_some_and(|item| self.stays(item) || self.is_copied(item));

        let run: Native = match name {
            "alloc" => does::alloc,
            "alloc_filled" => does::alloc_filled,
            "resize" => does::resize,
            "free" => does::free,
            "ptr.null" | "ptr.null_mut" => does::ptr_null,
            "ptr.is_null" => does::ptr_is_null,
            "ptr.add" => does::ptr_add,
            "ptr.read" => does::ptr_read,
            "ptr.write" => does::ptr_write,
            "ptr.drop_in_place" => does::ptr_drop_in_place,
            "ptr.copy_from" => does::ptr_copy_from,
            // The bytes of a text have no place of their own here.
            "ptr.from_ref" if item == Some(&Ty::Int("u8")) => return Err("a pointer to a byte".into()),
            // A borrow of something small is the value itself.
            "ptr.place" if item.is_some_and(|item| self.is_small(item)) => does::ptr_look,
            "ptr.from_ref" if item.is_some_and(|item| self.is_small(item)) => {
                let place = own_place(&given[0]).ok_or("a pointer to this")?;
                return Ok(Step::Lend(self.place(place)?));
            }
            "ptr.place" | "ptr.place_mut" | "ptr.from_ref" | "ptr.from_mut" | "ptr.as_const" => does::ptr_same,
            "lock.new" => does::lock_new,
            "lock.take" => does::lock_take,
            "lock.give_back" => does::lock_give_back,
            "lock.free" => does::lock_free,
            _ => return Err(format!("`{name}`")),
        };
        self.library_step(Do { form, is_copied, ..native(run, []) }, given, e)
    }

    /// The last argument is the memory ordering, which says nothing where there is one thread.
    fn atomic_step(&mut self, name: &str, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let run: Native = match name {
            "atomic.store" => does::atomic_store,
            "atomic.swap" => does::atomic_swap,
            "atomic.fetch_add" => does::atomic_fetch_add,
            "atomic.fetch_sub" => does::atomic_fetch_sub,
            _ => return Err(format!("`{name}`")),
        };
        let width = if let Ty::Int(_) = given[1].ty { self.width(&given[1].ty)? } else { Width::I64 };
        self.library_step(Do { width, ..native(run, []) }, &given[..2], e)
    }

    pub(super) fn std(&mut self, name: &str, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        if let Some((group, _)) = name.split_once('.') {
            match group {
                "range" if name == "range.to_vector" => {}
                "int" | "float" | "char" | "range" => return self.number_step(name, given, e),
                "items" | "steps" => return self.items_step(name, given, e),
                "lazy" => return self.kept_chain(given, e),
                "lanes" => return self.lanes_step(name, given, e),
                // Without `async` nobody waits.
                "waiters" if name == "waiters.new" => return Ok(Step::Int(0)),
                "waiters" if name != "waiters.wait" => return Ok(Step::Empty),
                "ptr" | "lock" => return self.memory_step(name, given, e),
                _ => {}
            }
        }

        let makes_text = name == "eprint" || name == "print" && *given[0].ty.strip() != Ty::Str;

        if makes_text && self.sees_drops {
            let text = Step::Format(Box::new(self.text_of(&given[0])?));
            let run = if name == "print" { show::print } else { show::eprint };
            let form = self.form(&Ty::Str)?;
            return Ok(Step::Do(Box::new(Do { form, at: self.at(&e.span), ..native(run, [text]) })));
        }
        if let Some(how) = name.strip_prefix("vector.par_") {
            self.is_parallel = true;
            return self.std(&format!("vector.{how}"), given, e);
        }

        let (run, needs): (Native, Needs) = match name {
            "print" => (show::print, Needs::Form),
            "eprint" => (show::eprint, Needs::Form),
            "clone" => {
                let form = self.form(given[0].ty.strip_one())?;

                // A copy of the steps has copies of the items in them.
                if matches!(given[0].ty.strip_one(), Ty::Lazy(_)) && self.a_type_has_its_own_clone() {
                    return Err("a copy of a chain".into());
                }

                return self.library_step(Do { form, ..native(does::clone, []) }, given, e);
            }
            "drop" => (does::drop, Needs::Nothing),
            "replace" => (does::replace, Needs::Nothing),
            "cmp" => (does::cmp, Needs::Form),
            "refuse" => (does::refuse, Needs::Nothing),
            "debug_check" => (does::debug_check, Needs::Nothing),
            "assert" => return self.assert(&given[0]),
            "alloc" | "alloc_filled" | "resize" | "free" => return self.memory_step(name, given, e),
            "default" => return self.default_of(&e.ty),
            "range.to_vector" => {
                let range = Do { from: self.width(item_of(&given[0].ty)?)?, ..native(does::items_range, []) };
                let range = self.library_step(range, given, e)?;
                return Ok(Step::Do(Box::new(native(does::items_collect, [range]))));
            }
            // It only says to the compiler that few come here.
            "rare" => return Ok(Step::Empty),
            "io.read_all" => (does::read_all, Needs::Nothing),
            "io.read_line" => (does::read_line, Needs::Nothing),
            "io.write_bytes" => (does::write_bytes, Needs::Nothing),
            "time.now" => (does::now, Needs::Nothing),
            "time.unix_millis" => (does::unix_millis, Needs::Nothing),
            "entropy" => (does::entropy, Needs::Nothing),
            "nearest" => (does::nearest, Needs::Nothing),
            "trailing_zeros" => (does::trailing_zeros, Needs::Nothing),
            "eight_bytes" => (does::eight_bytes, Needs::Nothing),
            "cores" => (does::cores, Needs::Nothing),
            "index.inside" => return self.step(&given[0]),
            "index.first" => return self.step(&given[1]),
            "error.new" => (does::error_new, Needs::Nothing),

            "atomic.new" => return self.step(&given[0]),
            "atomic.load" => return Ok(Step::Copy(self.place_behind(&given[0])?)),
            name if name.starts_with("atomic.") => return self.atomic_step(name, given, e),

            crate::constants::LENT | crate::constants::VALUE => {
                let at = Place::Fixed(self.constant(&given[0])?);
                return Ok(if self.is_small(&given[0].ty) { Step::Copy(at) } else { Step::Lend(at) });
            }
            crate::constants::KEPT => {
                let constant = self.kept(e)?.expect("just seen");
                return Ok(if self.is_small(&e.ty) { constant } else { Step::Copy(behind(constant)) });
            }
            "vector.remove" if is_of_constant(e) => return Ok(Step::Copy(self.place(e)?)),
            crate::constants::COPIED => {
                let Is::Ref(item) = &given[0].kind else { return Err(format!("`{name}`")) };
                return Ok(Step::Copy(self.place(item)?));
            }

            "function.store" => return self.step(&given[0]),
            "option.map" | "option.unwrap_or_else" => {
                let option = self.step(&given[0])?;
                return self.scope(|maker| maker.option_with(name, option, given, e));
            }
            "result.map" | "result.map_err" | "result.unwrap_or_else" => {
                let result = self.step(&given[0])?;
                return self.scope(|maker| maker.result_with(name, result, given, e));
            }

            "option.is_some" => (does::option_is_some, Needs::Nothing),
            "option.is_none" => (does::option_is_none, Needs::Nothing),
            "option.unwrap" => return self.out_of_option(does::option_unwrap, given, e),
            "option.expect" => return self.out_of_option(does::option_expect, given, e),
            "option.unwrap_or" => return self.out_of_option(does::option_unwrap_or, given, e),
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
            name if name.starts_with("vector.sort_") => return self.items_step(name, given, e),
            "vector.cut" | "vector.cut_from" => match self.list_of_constant(&given[0])? {
                Some(list) => {
                    let given = [list, self.argument_of_library(&given[1])?];
                    let at = self.at(&e.span);
                    return Ok(Step::Do(Box::new(Do { at, ..native(does::vector_slice, given) })));
                }
                None => (does::vector_cut, Needs::Nothing),
            },
            "vector.slice" | "vector.slice_from" => (does::vector_slice, Needs::Nothing),
            "vector.part" | "vector.part_from" => (does::vector_part, Needs::Nothing),
            "part.reverse" => (does::vector_reverse, Needs::Nothing),
            "part.fill" => (does::part_fill, Needs::Item),

            "string.part" => (does::string_part, Needs::Nothing),
            "string.part_of" => (does::string_part_of, Needs::Nothing),
            "string.write" => {
                let Is::Ref(text) = &given[1].kind else { return Err(format!("`{name}`")) };
                let of = given[0].ty.strip();
                let steps = [self.step(&given[0])?, self.step(text)?];

                if *of == Ty::Str {
                    return Ok(Step::Do(Box::new(native(does::string_write, steps))));
                }

                // The library has a list of texts that are all in one.
                let [list, text] = steps;
                let field = Step::Int(self.field(of, "text")?.into());
                return Ok(Step::Do(Box::new(native(does::string_write_into, [list, text, field]))));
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
            "env.args" => (does::env_args, Needs::Nothing),
            "io.error" => (does::io_error, Needs::Nothing),
            name => match does::asks_system(name) {
                Some(run) => (run, Needs::Nothing),
                None => return Err(format!("`{name}`")),
            },
        };
        self.with_types(native(run, []), needs, given, e)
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

        if let Some(run) = of_wide(name).filter(|_| from.is_wide() || width.is_wide()) {
            let is_bare = self.is_bare(&e.ty);
            return self.library_step(Do { width, from, is_bare, ..native(run, []) }, given, e);
        }

        let run: Native = match name {
            "int.from" if width.is_wide() && from.is_unsigned() => return Ok(Step::Widen(self.boxed(&given[0])?)),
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
        let gives = match given.last().map(|x| x.ty.strip()) {
            Some(Ty::Fn(_, gives)) => Some(&**gives),
            // The values of pairs are their own keys.
            _ if name == "items.top_values" => match item_of(&given[0].ty)? {
                Ty::Tuple(pair) => pair.get(1),
                _ => None,
            },
            _ => None,
        };

        if name == "steps.next" {
            let is_bare = gives.is_some_and(|ty| self.is_bare(ty));
            return self.library_step(Do { is_bare, ..native(does::steps_next, []) }, given, e);
        }
        if let ("steps.reversed", Some(ends)) = (name, inclusive_range(&given[0])) {
            let from = self.width(&ends[0].ty)?;
            let given = [self.step(ends[0])?, self.step(ends[1])?];
            return Ok(Step::Do(Box::new(Do { from, ..native(does::steps_reversed_to, given) })));
        }

        if let "steps.entries" | "steps.keys" | "steps.values" = name {
            return self.entries(name, given, e);
        }

        let item = item_of(&given[0].ty)?;
        let is_small = self.is_small(item);

        let run: Native = match (name, item.strip()) {
            ("items.owned" | "steps.of_lazy", _) => {
                let items = self.copies_of_constant(&given[0])?;
                return items.map_or_else(|| self.step(&given[0]), Ok);
            }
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
            ("items.get", _) => does::items_get,
            ("items.contains", _) => does::items_contains,

            ("items.any", _) => does::items_any,
            ("items.all", _) => does::items_all,
            ("items.find" | "items.find_copied", _) => does::items_find,
            ("items.position" | "items.position_copied", _) => does::items_position,
            ("items.partition" | "items.partition_copied", _) => does::items_partition,
            ("items.fold", _) => does::items_fold,
            ("items.reduce", _) => does::items_reduce,
            ("items.max_by" | "items.max_by_copied", _) => does::items_max_by,
            ("items.min_by" | "items.min_by_copied", _) => does::items_min_by,
            ("items.top_values", _) => does::items_top_values,
            ("items.top_by" | "items.top_by_copied", _) => does::items_top_by,
            ("items.max_by_lent", _) => does::items_max_by_lent,
            ("items.min_by_lent", _) => does::items_min_by_lent,
            ("items.top_by_lent", _) => does::items_top_by_lent,
            ("items.max_with" | "items.max_with_copied", _) => does::items_max_with,
            ("items.min_with" | "items.min_with_copied", _) => does::items_min_with,
            ("vector.sort_by" | "vector.sort_by_lent", _) => does::vector_sort_by,
            ("vector.sort_with", _) => does::vector_sort_with,

            ("steps.map", _) => does::steps_map,
            ("steps.filter" | "steps.filter_copied", _) => does::steps_filter,
            ("steps.filter_map", _) => does::steps_filter_map,
            ("steps.flat_map", _) => does::steps_flat_map,
            ("steps.flat_map_copied", _) => does::steps_flat_map_copied,
            // A borrow of something small is a copy of it.
            ("steps.flat_map_lent", _) if self.is_small(item_of(&e.ty)?.strip_one()) => does::steps_flat_map_copied,
            ("steps.flat_map_lent", _) => does::steps_flat_map_lent,
            ("steps.take_while" | "steps.take_while_copied", _) => does::steps_take_while,
            ("steps.skip_while" | "steps.skip_while_copied", _) => does::steps_skip_while,
            ("steps.inspect" | "steps.inspect_copied", _) => does::steps_inspect,
            ("steps.scan", _) => does::steps_scan,
            ("steps.enumerate", _) => does::steps_enumerate,
            ("steps.reversed", _) => does::steps_reversed,
            ("steps.reversed_later", _) => does::steps_reversed_later,
            ("steps.take", _) => does::steps_take,
            ("steps.skip", _) => does::steps_skip,
            ("steps.step_by", _) => does::steps_step_by,
            ("steps.zip" | "steps.zip_in_turn", _) => does::steps_zip,
            ("steps.chain", _) => does::steps_chain,
            ("steps.chunks", _) => does::steps_chunks,
            ("steps.windows", _) => does::steps_windows,
            ("steps.chunk_by", _) => does::steps_chunk_by,
            ("steps.chunks_of", _) => does::steps_chunks_of,
            ("steps.windows_of", _) => does::steps_windows_of,
            ("steps.chunk_by_of", _) => does::steps_chunk_by_of,
            ("steps.last", _) => does::steps_last,
            _ => return Err(format!("`{name}`")),
        };
        let form = self.form(item)?;
        let made = gives.map_or(Ok(0), |ty| self.form(ty.strip()))?;
        let whole = if let Ty::Int(_) = item.strip() { self.width(item.strip())? } else { Width::I64 };
        let option = match name {
            "items.all_some" => item,
            "steps.filter_map" => gives.unwrap_or(&e.ty),
            _ => &e.ty,
        };
        let is_bare = self.is_bare(option);
        let is_copied = is_small || name.ends_with("_copied");
        let ends = match name {
            "steps.zip" | "steps.zip_in_turn" => self.ends_of(item_of(&e.ty)?),
            "items.unzip" | "items.partition" => self.ends_of(&e.ty),
            _ => Ends::Quietly,
        };
        let of = Do { form, made, width: whole, from: whole, is_bare, is_copied, ends, ..native(run, []) };
        // All others are a start value, a function or a number.
        let sources = if let "steps.zip" | "steps.zip_in_turn" | "steps.chain" = name { 2 } else { 1 };
        let given = given.iter().enumerate().map(|(i, x)| match self.copies_of_constant(x)? {
            Some(items) if i < sources => Ok(items),
            _ => self.argument_of_library(x),
        });
        let given = given.collect::<Made<_>>()?;
        Ok(Step::Do(Box::new(Do { given, at: self.at(&e.span), ..of })))
    }

    /// What gives a copy of each item, if this is a constant.
    fn copies_of_constant(&mut self, e: &'p Expr) -> Made<Option<Step>> {
        let list = self.list_of_constant(e)?;
        Ok(list.map(|list| Step::Do(Box::new(native(does::items_copied, [list])))))
    }

    /// The functions in it outlive the place where they are written.
    fn kept_chain(&mut self, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        self.form(&e.ty)?;
        let around = std::mem::replace(&mut self.is_kept, true);
        let chain = self.library_step(native(does::lazy_kept, []), given, e);
        self.is_kept = around;
        chain
    }

    /// `option.map f`, and the like
    fn option_with(&mut self, name: &str, option: Step, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let of = &given[0].ty;
        self.form(&e.ty)?;
        let mut steps = Vec::new();
        let spot = self.keep(option, &mut steps);
        let (value, check) = match self.is_bare(of) {
            true => (Step::Take(spot.place()), Check::Some),
            false => (Step::Take(spot.further(0).place()), Check::Tag(SOME)),
        };
        let test = Step::Is(Box::new((spot.place(), check)));

        let sides = if name == "option.map" {
            let (before, call) = self.call_once(&given[1], Some(value))?;
            steps.extend(before);

            match self.is_bare(&e.ty) {
                true => [test, call, Step::Empty],
                false => [test, Step::Variant(SOME, [call].into()), Step::Tag(NONE)],
            }
        } else {
            let (before, call) = self.call_once(&given[1], None)?;
            steps.extend(before);
            [test, value, call]
        };

        steps.push(Step::If(Box::new(sides)));
        Ok(block(steps))
    }
    fn result_with(&mut self, name: &str, result: Step, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        self.form(&e.ty)?;
        let mut steps = Vec::new();
        let spot = self.keep(result, &mut steps);
        let test = Step::Is(Box::new((spot.place(), Check::Tag(OK))));
        let (before, call) = self.call_once(&given[1], Some(Step::Take(spot.further(0).place())))?;
        steps.extend(before);

        let sides = match name {
            "result.map" => [test, Step::Variant(OK, [call].into()), Step::Take(spot.place())],
            "result.map_err" => [test, Step::Take(spot.place()), Step::Variant(ERR, [call].into())],
            _ => [test, Step::Take(spot.further(0).place()), call],
        };
        steps.push(Step::If(Box::new(sides)));
        Ok(block(steps))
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
            Ty::Map(..) => Step::Do(Box::new(native(does::map_new, []))),
            Ty::Option(_) if self.is_bare(ty) => Step::Empty,
            Ty::Option(_) => Step::Tag(NONE),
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

/// What does this for a number of 128 bits, where others need something else.
fn of_wide(name: &str) -> Option<Native> {
    Some(match name {
        "int.abs" => does::wide_abs,
        "int.min" => does::wide_min,
        "int.max" => does::wide_max,
        "int.clamp" => does::wide_clamp,
        "int.pow" => does::wide_pow,
        "int.isqrt" => does::wide_isqrt,
        "int.checked_add" => does::wide_checked_add,
        "int.checked_sub" => does::wide_checked_sub,
        "int.checked_mul" => does::wide_checked_mul,
        "int.saturating_add" => does::wide_saturating_add,
        "int.saturating_sub" => does::wide_saturating_sub,
        "int.saturating_mul" => does::wide_saturating_mul,
        "int.count_ones" => does::wide_count_ones,
        "int.leading_zeros" => does::wide_leading_zeros,
        "int.trailing_zeros" => does::wide_trailing_zeros,
        "int.rotate_left" => does::wide_rotate_left,
        "int.rotate_right" => does::wide_rotate_right,
        "int.to_le_bytes" => does::wide_to_le_bytes,
        "int.to_be_bytes" => does::wide_to_be_bytes,
        "int.from_le_bytes" => does::wide_from_le_bytes,
        "int.from_be_bytes" => does::wide_from_be_bytes,
        "range.start" => does::wide_range_start,
        "range.end" => does::wide_range_end,
        "range.len" => does::wide_range_len,
        _ => return None,
    })
}

/// The type of what a Vector, a range or a chain gives.
/// The place that this borrow of something small was made from, if it is written right here.
fn own_place(borrow: &Expr) -> Option<&Expr> {
    match &borrow.kind {
        Is::Ref(x) => match &x.kind {
            Is::Deref(inner) if matches!(inner.ty, Ty::Ref(_)) => own_place(inner),
            _ => Some(&**x).filter(|x| is_place(x)),
        },
        _ => None,
    }
}

fn item_of(ty: &Ty) -> Made<&Ty> {
    match ty {
        Ty::Ref(t) | Ty::RefMut(t) => item_of(t),
        Ty::Vector(t) | Ty::Range(t) | Ty::Lazy(t) => Ok(t),
        ty => Err(format!("the items of a `{ty}`")),
    }
}

/// Both ends of `(a..=b)`, if it is written right here.
fn inclusive_range(items: &Expr) -> Option<[&Expr; 2]> {
    let Is::Std("items.range", range) = &items.kind else { return None };

    match &range[0].kind {
        Is::Range(from, to, true) => Some([from, to]),
        _ => None,
    }
}
