//! Parsers over any input, as in `winnow`: a function is one, a text is one, and a tuple of them is
//! a choice.

/// What a parser reads from.
pub trait Input: Copy {
    type Part;

    /// What is before `at`, and `self` goes on from there.
    fn cut(&mut self, at: usize) -> Self::Part;
    fn starts_with(&self, text: &str) -> bool;
    fn digits(&self) -> usize;
}

impl<'a> Input for &'a str {
    type Part = &'a str;

    fn cut(&mut self, at: usize) -> &'a str {
        let (part, rest) = self.split_at(at);
        *self = rest;
        part
    }
    fn starts_with(&self, text: &str) -> bool {
        str::starts_with(self, text)
    }
    fn digits(&self) -> usize {
        self.bytes().take_while(u8::is_ascii_digit).count()
    }
}

impl<'a> Input for &'a [u8] {
    type Part = &'a [u8];

    fn cut(&mut self, at: usize) -> &'a [u8] {
        let (part, rest) = self.split_at(at);
        *self = rest;
        part
    }
    fn starts_with(&self, text: &str) -> bool {
        <[u8]>::starts_with(self, text.as_bytes())
    }
    fn digits(&self) -> usize {
        self.iter().take_while(|b| b.is_ascii_digit()).count()
    }
}

pub trait Parse<I, O> {
    fn read(&mut self, input: &mut I) -> Option<O>;
}

impl<I, O, F: FnMut(&mut I) -> Option<O>> Parse<I, O> for F {
    fn read(&mut self, input: &mut I) -> Option<O> {
        self(input)
    }
}

impl<I: Input> Parse<I, I::Part> for &str {
    fn read(&mut self, input: &mut I) -> Option<I::Part> {
        input.starts_with(self).then(|| input.cut(self.len()))
    }
}

impl<I, O> Parse<I, O> for Box<dyn Parse<I, O> + '_> {
    fn read(&mut self, input: &mut I) -> Option<O> {
        (**self).read(input)
    }
}

/// The first one that is there.
pub trait Choice<I, O> {
    fn choose(&mut self, input: &mut I) -> Option<O>;
}

impl<I: Input, O, A: Parse<I, O>, B: Parse<I, O>> Choice<I, O> for (A, B) {
    fn choose(&mut self, input: &mut I) -> Option<O> {
        let start = *input;
        self.0.read(input).or_else(|| {
            *input = start;
            self.1.read(input)
        })
    }
}

pub trait Gather<T>: Default {
    fn add(&mut self, item: T);
}

impl<T> Gather<T> for Vec<T> {
    fn add(&mut self, item: T) {
        self.push(item);
    }
}

pub fn digits<I: Input>(input: &mut I) -> Option<I::Part> {
    let count = input.digits();
    (count > 0).then(|| input.cut(count))
}

pub fn first_of<I: Input, O>(mut choice: impl Choice<I, O>) -> impl Parse<I, O> {
    move |input: &mut I| choice.choose(input)
}

/// As many as there are, with `between` between them.
pub fn listed<I, O, S, C, P, Q>(mut item: P, mut between: Q) -> impl Parse<I, C>
where
    I: Input,
    C: Gather<O>,
    P: Parse<I, O>,
    Q: Parse<I, S>,
{
    move |input: &mut I| {
        let mut all = C::default();
        all.add(item.read(input)?);

        loop {
            let before = *input;
            let Some(next) = between.read(input).and_then(|_| item.read(input)) else {
                *input = before;
                return Some(all);
            };
            all.add(next);
        }
    }
}

/// Its type has all of its type parameters in it.
pub struct Twice<P, I, O> {
    item: P,
    of: std::marker::PhantomData<(I, O)>,
}

pub fn twice<I: Input, O, P: Parse<I, O>>(item: P) -> Twice<P, I, O> {
    Twice { item, of: std::marker::PhantomData }
}

impl<P: Parse<I, O>, I, O> Twice<P, I, O> {
    pub fn run(&mut self, input: &mut I) -> Option<(O, O)> {
        Some((self.item.read(input)?, self.item.read(input)?))
    }
}
