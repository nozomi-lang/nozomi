//! How the steps of a chain go on: `xs.map f`, `xs.filter f`, `xs.zip ys`. Each of them asks the
//! walk before it for an item only when somebody asks it for one.

use super::run::{Machine, Out};
use super::value::{another_type, Value};
use super::walk::{goes, Gives, Look, Walk};

type Next = Result<Option<Value>, Out>;

impl Look {
    /// The item, and what the function says about it.
    pub fn value(&self, m: &mut Machine, item: Value) -> Result<(Value, Value), Out> {
        if self.is_copied {
            let found = self.fun.call(m, [item.copy()])?;
            return Ok((item, found));
        }

        m.while_lent(item, |m, borrow| self.fun.call(m, [borrow]))
    }
    #[inline]
    pub fn test(&self, m: &mut Machine, item: Value) -> Result<(Value, bool), Out> {
        if self.is_copied {
            let passes = self.fun.test(m, [item.copy()])?;
            return Ok((item, passes));
        }

        m.while_lent(item, |m, borrow| self.fun.test(m, [borrow]))
    }
    /// The same for two items.
    pub fn both(&self, m: &mut Machine, a: Value, b: Value) -> Result<(Value, Value, Value), Out> {
        if self.is_copied {
            let found = self.fun.call(m, [a.copy(), b.copy()])?;
            return Ok((a, b, found));
        }

        let (a, (b, found)) =
            m.while_lent(a, |m, lent_a| m.while_lent(b, |m, lent_b| self.fun.call(m, [lent_a, lent_b])))?;
        Ok((a, b, found))
    }

    fn copy(&self) -> Look {
        Look { fun: self.fun.copy(), is_copied: self.is_copied }
    }
}

impl Walk {
    pub fn next_step(&mut self, m: &mut Machine) -> Next {
        match self {
            Walk::Map(of, fun) => match of.next(m)? {
                Some(item) => fun.call(m, [item]).map(Some),
                None => Ok(None),
            },
            Walk::Filter(of, look) => {
                while let Some(item) = of.next(m)? {
                    let (item, passes) = look.test(m, item)?;

                    if passes {
                        return Ok(Some(item));
                    }
                }

                Ok(None)
            }
            Walk::FilterMap { of, fun, is_bare } => {
                while let Some(item) = of.next(m)? {
                    let found = fun.call(m, [item])?.into_option(*is_bare);

                    if found.is_some() {
                        return Ok(found);
                    }
                }

                Ok(None)
            }
            Walk::FlatMap { of, fun, gives, inner } => loop {
                if let Some(items) = inner {
                    let item = items.next(m)?;

                    if item.is_some() {
                        return Ok(item);
                    }

                    *inner = None;
                }

                let Some(item) = of.next(m)? else { return Ok(None) };
                let items = fun.call(m, [item])?;
                *inner = Some(match gives {
                    Gives::Itself => Walk::of(items),
                    Gives::Copy => m.walk_through(items, true),
                    Gives::Borrow => m.walk_through(items, false),
                });
            },
            Walk::Enumerate(of, n) => {
                let Some(item) = of.next(m)? else { return Ok(None) };
                *n += 1;
                Ok(Some(Value::many(vec![Value::Int(*n - 1), item])))
            }
            Walk::Reversed(of) => of.next_back(m),
            Walk::ReversedLater(of) => {
                let mut items = Vec::new();

                while let Some(item) = of.next(m)? {
                    items.push(item);
                }

                *self = Walk::Reversed(Box::new(Walk::Own(items.into_iter())));
                self.next_step(m)
            }
            Walk::Take(of, left) => {
                if *left == 0 {
                    return Ok(None);
                }

                *left -= 1;
                of.next(m)
            }
            Walk::Skip(of, count) => {
                let count = std::mem::take(count);
                if of.skip(m, count)? == 0 {
                    of.next(m)
                } else {
                    Ok(None)
                }
            }
            Walk::StepBy { of, step, is_first } => {
                let is_there = std::mem::take(is_first) || of.skip(m, *step - 1)? == 0;
                if is_there {
                    of.next(m)
                } else {
                    Ok(None)
                }
            }
            Walk::Zip(both, ends) => {
                let Some(a) = both[0].next(m)? else { return Ok(None) };
                let Some(b) = both[1].next(m)? else { return Ok(None) };
                Ok(Some(Value::pair(a, b, *ends)))
            }
            Walk::Next { of, next, is_bare } => Ok(next.call(m, [of.0.copy()])?.into_option(*is_bare)),
            Walk::TakeWhile { of, test, is_done } => {
                if *is_done {
                    return Ok(None);
                }

                let Some(item) = of.next(m)? else { return Ok(None) };
                let (item, passes) = test.test(m, item)?;

                if passes {
                    return Ok(Some(item));
                }

                // What is left ends before the item that didn't pass.
                *is_done = true;
                **of = Walk::Own(Vec::new().into_iter());
                m.end()?;
                Ok(None)
            }
            Walk::SkipWhile { of, test, is_skipping } => {
                while *is_skipping {
                    let Some(item) = of.next(m)? else { return Ok(None) };
                    let (item, passes) = test.test(m, item)?;

                    if !passes {
                        *is_skipping = false;
                        return Ok(Some(item));
                    }
                }

                of.next(m)
            }
            Walk::Inspect(of, look) => match of.next(m)? {
                Some(item) => look.value(m, item).map(|(item, _)| Some(item)),
                None => Ok(None),
            },
            Walk::Scan { of, fun, state } => {
                let Some(item) = of.next(m)? else { return Ok(None) };
                let pair = fun.call(m, [std::mem::take(state), item])?.into_many();
                let Ok([new, made]) = <[Value; 2]>::try_from(pair) else { another_type() };
                *state = new;
                Ok(Some(made))
            }
            Walk::Chain(first, second) => {
                if let Some(of) = first {
                    let item = of.next(m)?;

                    if item.is_some() {
                        return Ok(item);
                    }

                    *first = None;
                }

                second.next(m)
            }
            _ => self.next_group(m),
        }
    }

    /// The steps that give several items at a time.
    fn next_group(&mut self, m: &mut Machine) -> Next {
        match self {
            Walk::Chunks { of, size } => {
                let mut chunk = Vec::new();

                while let Some(items) = of {
                    match items.next(m)? {
                        Some(item) => chunk.push(item),
                        None => *of = None,
                    }

                    if chunk.len() == *size {
                        break;
                    }
                }

                Ok((!chunk.is_empty()).then(|| Value::many(chunk)))
            }
            Walk::Windows { of, size, window, form, at } => {
                let is_first = window.is_empty();

                for _ in 0..if is_first { *size } else { 1 } {
                    let Some(item) = of.next(m)? else { return Ok(None) };
                    window.push(item);
                }

                if !is_first {
                    window.remove(0);
                }

                if !m.code.has_own[*form as usize] {
                    return Ok(Some(Value::many(window.iter().map(Value::copy).collect())));
                }

                let (list, copy) = m.while_lent(Value::many(std::mem::take(window)), |m, list| {
                    let mut items = Vec::with_capacity(*size);

                    for i in 0..*size {
                        let item = m.part(&list, i as u32, *form);
                        items.push(m.clone_of(&item, *form, *at)?);
                    }

                    Ok(Value::many(items))
                })?;
                *window = list.into_many();
                Ok(Some(copy))
            }
            Walk::ChunkBy { of, next, same } => {
                let first = match (next.take(), &mut *of) {
                    (Some(item), _) => item,
                    (None, Some(of)) => match of.next(m)? {
                        Some(item) => item,
                        None => return Ok(None),
                    },
                    (None, None) => return Ok(None),
                };
                let mut group = vec![first];

                while let Some(items) = of {
                    let Some(item) = items.next(m)? else {
                        *of = None;
                        break;
                    };
                    let last = group.pop().unwrap_or_default();
                    let (last, item, is_same) = same.both(m, last, item)?;
                    group.push(last);

                    if !is_same.bool() {
                        *next = Some(item);
                        break;
                    }

                    group.push(item);
                }

                Ok(Some(Value::many(group)))
            }
            Walk::ChunksOf { list, at, size } => {
                let (start, end) = (*at, m.length(list).min(at.saturating_add(*size)));

                if start == end {
                    return Ok(None);
                }

                *at = end;
                Ok(Some(m.lent_part(list, start, end)))
            }
            Walk::WindowsOf { list, at, size } => {
                let end = at.saturating_add(*size);

                if end > m.length(list) {
                    return Ok(None);
                }

                *at += 1;
                Ok(Some(m.lent_part(list, *at - 1, end)))
            }
            Walk::ChunkByOf { list, at, same, form } => {
                let (start, length) = (*at, m.length(list));
                let mut end = start + 1;

                while end < length {
                    let both = [end - 1, end].map(|i| m.part(list, i as u32, *form));

                    if !same.test(m, both)? {
                        break;
                    }

                    end += 1;
                }

                if start >= length {
                    return Ok(None);
                }

                *at = end;
                Ok(Some(m.lent_part(list, start, end)))
            }
            _ => another_type(),
        }
    }

    /// Goes past so many items, and gives how many are missing for that.
    pub fn skip(&mut self, m: &mut Machine, count: usize) -> Result<usize, Out> {
        // Then nobody asks the steps before for anything, as in Rust.
        if count == 0 {
            return Ok(0);
        }

        match self {
            // Nobody sees the ones between.
            Walk::Items { at, end, .. } => {
                let gone = count.min((*end - *at) as usize);
                *at += gone as u32;
                Ok(count - gone)
            }
            Walk::Count { at, end, is_unsigned } => {
                let gone = count.min(numbers_left(*at, *end, *is_unsigned));
                *at = at.wrapping_add(gone as i64);
                Ok(count - gone)
            }
            Walk::CountWide(numbers) => Ok(numbers.skip(count)),
            Walk::Reversed(of) => of.skip_back(m, count),
            Walk::Chain(first, second) => {
                let missing = match first {
                    Some(first) => first.skip(m, count)?,
                    None => count,
                };

                if missing == 0 {
                    return Ok(0);
                }

                *first = None;
                second.skip(m, missing)
            }
            Walk::Enumerate(of, n) => {
                let missing = of.skip(m, count)?;
                *n = n.wrapping_add((count - missing) as i64);
                Ok(missing)
            }
            Walk::Take(of, left) => {
                let wanted = count.min(*left);
                let missing = of.skip(m, wanted)?;
                *left -= wanted;
                Ok(count - wanted + missing)
            }
            Walk::Skip(of, first) => match of.skip(m, std::mem::take(first))? {
                0 => of.skip(m, count),
                _ => Ok(count),
            },
            _ => {
                for gone in 0..count {
                    if self.next(m)?.is_none() {
                        return Ok(count - gone);
                    }
                }

                Ok(0)
            }
        }
    }
    /// The same from the end.
    fn skip_back(&mut self, m: &mut Machine, count: usize) -> Result<usize, Out> {
        match self {
            Walk::Items { at, end, .. } => {
                let gone = count.min((*end - *at) as usize);
                *end -= gone as u32;
                Ok(count - gone)
            }
            Walk::Count { at, end, is_unsigned } => {
                let gone = count.min(numbers_left(*at, *end, *is_unsigned));
                *end = end.wrapping_sub(gone as i64);
                Ok(count - gone)
            }
            Walk::CountWide(numbers) => Ok(numbers.skip_back(count)),
            _ => {
                for gone in 0..count {
                    if self.next_back(m)?.is_none() {
                        return Ok(count - gone);
                    }
                }

                Ok(0)
            }
        }
    }

    /// The same walk, from where it is. Only one that changes nothing can be copied.
    pub fn copy(&self) -> Walk {
        let boxed = |of: &Walk| Box::new(of.copy());

        match self {
            Walk::Count { at, end, is_unsigned } => Walk::Count { at: *at, end: *end, is_unsigned: *is_unsigned },
            Walk::CountWide(numbers) => Walk::CountWide(numbers.clone()),
            Walk::Items { list, at, end, is_copied } => {
                Walk::Items { list: list.copy(), at: *at, end: *end, is_copied: *is_copied }
            }
            Walk::Entries { map, at, end, wants, part } => {
                Walk::Entries { map: map.copy(), at: *at, end: *end, wants: *wants, part: *part }
            }
            Walk::OwnEntries(entries, part) => Walk::OwnEntries(copies(entries.as_slice()).into_iter(), *part),
            Walk::Part(of, part) => Walk::Part(boxed(of), *part),
            Walk::Own(items) => Walk::Own(copies(items.as_slice()).into_iter()),
            Walk::Chars { text, at, end } => Walk::Chars { text: text.copy(), at: *at, end: *end },
            Walk::Words { text, at } => Walk::Words { text: text.copy(), at: *at },
            Walk::Lines { text, at } => Walk::Lines { text: text.copy(), at: *at },
            Walk::LinesWith { text, word, at } => Walk::LinesWith { text: text.copy(), word: word.copy(), at: *at },
            Walk::Parts { text, separator, at, from } => {
                Walk::Parts { text: text.copy(), separator: separator.copy(), at: *at, from: *from }
            }
            Walk::Map(of, fun) => Walk::Map(boxed(of), fun.copy()),
            Walk::Filter(of, look) => Walk::Filter(boxed(of), look.copy()),
            Walk::FilterMap { of, fun, is_bare } => {
                Walk::FilterMap { of: boxed(of), fun: fun.copy(), is_bare: *is_bare }
            }
            Walk::FlatMap { of, fun, gives, inner } => {
                let inner = inner.as_ref().map(|inner| boxed(inner));
                Walk::FlatMap { of: boxed(of), fun: fun.copy(), gives: *gives, inner }
            }
            Walk::Enumerate(of, n) => Walk::Enumerate(boxed(of), *n),
            Walk::Reversed(of) => Walk::Reversed(boxed(of)),
            Walk::ReversedLater(of) => Walk::ReversedLater(boxed(of)),
            Walk::Take(of, n) => Walk::Take(boxed(of), *n),
            Walk::Skip(of, n) => Walk::Skip(boxed(of), *n),
            Walk::StepBy { of, step, is_first } => Walk::StepBy { of: boxed(of), step: *step, is_first: *is_first },
            Walk::Zip(both, ends) => Walk::Zip(Box::new([both[0].copy(), both[1].copy()]), *ends),
            Walk::TakeWhile { of, test, is_done } => {
                Walk::TakeWhile { of: boxed(of), test: test.copy(), is_done: *is_done }
            }
            Walk::SkipWhile { of, test, is_skipping } => {
                Walk::SkipWhile { of: boxed(of), test: test.copy(), is_skipping: *is_skipping }
            }
            Walk::Inspect(of, look) => Walk::Inspect(boxed(of), look.copy()),
            Walk::Scan { of, fun, state } => Walk::Scan { of: boxed(of), fun: fun.copy(), state: state.copy() },
            Walk::Chain(first, second) => Walk::Chain(first.as_ref().map(|first| boxed(first)), boxed(second)),
            Walk::Chunks { of, size } => Walk::Chunks { of: of.as_ref().map(|of| boxed(of)), size: *size },
            Walk::Windows { of, size, window, form, at } => {
                Walk::Windows { of: boxed(of), size: *size, window: copies(window), form: *form, at: *at }
            }
            Walk::ChunkBy { of, next, same } => Walk::ChunkBy {
                of: of.as_ref().map(|of| boxed(of)),
                next: next.as_ref().map(Value::copy),
                same: same.copy(),
            },
            Walk::ChunksOf { list, at, size } => Walk::ChunksOf { list: list.copy(), at: *at, size: *size },
            Walk::WindowsOf { list, at, size } => Walk::WindowsOf { list: list.copy(), at: *at, size: *size },
            Walk::ChunkByOf { list, at, same, form } => {
                Walk::ChunkByOf { list: list.copy(), at: *at, same: same.copy(), form: *form }
            }
            // What a `next` gives can only be had once.
            Walk::Next { .. } => another_type(),
        }
    }
}

fn numbers_left(at: i64, end: i64, is_unsigned: bool) -> usize {
    if goes(at, end, is_unsigned) {
        end.wrapping_sub(at) as usize
    } else {
        0
    }
}
fn copies(values: &[Value]) -> Vec<Value> {
    values.iter().map(Value::copy).collect()
}
