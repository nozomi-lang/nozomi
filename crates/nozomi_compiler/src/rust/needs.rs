//! What a piece of a debug build needs from the crate with the types. If that is the same as
//! the last time, its machine code can stay, even if another type changed.
//!
//! A piece only knows what its code names, what the code of that names, and so on. So a name
//! stands for all that is written with it: a type and its `impl`s, a generic function, or the
//! head of a function in another piece. What has no name, and the runtime, counts for all.

use nozomi_syntax::table::{HashMap, HashSet, New};
use std::hash::{DefaultHasher, Hash, Hasher};

pub(super) struct Items<'a> {
    /// The numbers of those that have this name.
    named: HashMap<&'a str, Vec<usize>>,
    /// The first name of each.
    names: Vec<Option<&'a str>>,
    /// The items that each item names, and a hash of its text and its crate.
    needs: Vec<Vec<usize>>,
    hashes: Vec<u64>,
    /// For all pieces.
    common: Vec<&'a str>,
    /// Of these texts, and of all items that they need.
    hash_of_common: u64,
}

impl<'a> Items<'a> {
    /// Each text has a name for its crate before it.
    pub fn new(texts: Vec<(&str, &'a str)>, mut common: Vec<&'a str>) -> Items<'a> {
        let mut named: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut first_names = Vec::new();

        for (i, (_, text)) in texts.iter().enumerate() {
            let names = names(text);
            first_names.push(names.first().copied());

            if names.is_empty() {
                common.push(text);
            }

            names.into_iter().for_each(|name| named.entry(name).or_default().push(i));
        }

        // The gaps between items: most are empty, and there are more with each new item.
        common.retain(|text| !text.is_empty());
        let hashes = texts.iter().map(hash).collect();
        let mut items = Items { named, names: first_names, needs: Vec::new(), hashes, common, hash_of_common: 0 };
        items.needs = texts.iter().map(|(_, text)| items.named_in(text).collect()).collect();
        let mut of_common: Vec<u64> = items.for_all().into_iter().map(|i| items.hashes[i]).collect();
        of_common.sort();
        items.hash_of_common = hash(&(&items.common, of_common));
        items
    }

    /// The items that all pieces need.
    pub fn for_all(&self) -> HashSet<usize> {
        self.common.iter().flat_map(|text| self.needed_by(text)).collect()
    }

    /// A number that is another one if something changed that a piece with this code needs.
    pub fn hash_for(&self, code: &str) -> u64 {
        let mut found: Vec<u64> = self.needed_by(code).into_iter().map(|i| self.hashes[i]).collect();
        found.sort();
        // Several crates may declare the same function.
        found.dedup();
        hash(&(self.hash_of_common, found))
    }

    pub fn name(&self, i: usize) -> Option<&'a str> {
        self.names[i]
    }

    /// The first `count` items that this one needs: those that it names, and those behind the
    /// others that it names.
    pub fn behind(&self, i: usize, count: usize) -> impl Iterator<Item = usize> {
        let (mut found, mut left) = (HashSet::new(), self.needs[i].clone());

        while let Some(needed) = left.pop() {
            if needed != i && found.insert(needed) && needed >= count {
                left.extend(&self.needs[needed]);
            }
        }

        found.into_iter().filter(move |needed| *needed < count)
    }

    fn needed_by(&self, code: &str) -> HashSet<usize> {
        let mut found = HashSet::new();
        let mut left: Vec<usize> = self.named_in(code).collect();

        while let Some(i) = left.pop() {
            if found.insert(i) {
                left.extend(&self.needs[i]);
            }
        }

        found
    }

    /// The names of items in this code.
    pub fn names_in<'c>(&'c self, code: &'c str) -> impl Iterator<Item = &'c str> {
        words(code).filter(|word| self.named.contains_key(word))
    }

    fn named_in(&self, code: &str) -> impl Iterator<Item = usize> + '_ {
        let all: HashSet<usize> = words(code).filter_map(|word| self.named.get(word)).flatten().copied().collect();
        all.into_iter()
    }
}

fn hash(x: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    x.hash(&mut hasher);
    hasher.finish()
}

/// The names, keywords and numbers in some code. It reads all of a program's code several times,
/// so it looks at bytes where it can.
pub(super) fn words(text: &str) -> impl Iterator<Item = &str> {
    let length_at = |at: usize| match text.as_bytes()[at] {
        b'_' | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' => (true, 1),
        0..128 => (false, 1),
        _ => {
            let c = text[at..].chars().next().expect("the start of a character");
            (c.is_alphanumeric(), c.len_utf8())
        }
    };
    let mut at = 0;

    std::iter::from_fn(move || {
        let mut skip = |is_word: bool| {
            while at < text.len() && length_at(at).0 == is_word {
                at += length_at(at).1;
            }

            at
        };
        let (start, end) = (skip(false), skip(true));
        (start < end).then(|| &text[start..end])
    })
}

/// What an item declares. Something inside an `impl` can only be found through its type.
pub(super) fn names(item: &str) -> Vec<&str> {
    let is_inside = |line: &str| line.starts_with([' ', '}']) && !line.starts_with(HEAD);
    let is_impl = |line: &str| line.starts_with("impl") || line.starts_with("unsafe impl");
    // It can have any text in it, also that of a comment.
    let is_attribute = |line: &str| line.starts_with("#[");
    let mut names = Vec::new();

    for line in item.lines().filter(|line| !is_inside(line) && !is_impl(line) && !is_attribute(line)) {
        let mut before = "";

        for word in words(line) {
            if ["struct", "enum", "trait", "type", "fn", "mod"].contains(&before) {
                names.push(word);
                break;
            }

            before = word;
        }
    }

    names
}

/// How the head of a function in another piece starts, in its `extern` block.
pub(super) const HEAD: &str = "    pub safe fn ";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attribute_declares_nothing() {
        let page = "#[forbid(unsafe_code)]\nmod rust_Page {\n    #[derive(Clone)]\n\n#[doc = \" A type for it.\"]\n    pub struct Page {";
        assert_eq!(names(page), ["rust_Page"]);
    }

    #[test]
    fn words_are_what_is_between_other_characters() {
        for text in ["", " ", "a", "fn f_1(x: &'a T) -> u8 { \"é—ü²_\" }", "—a— b,,c\n", "日本 語!", "x\u{301}y"]
        {
            let split = text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|word| !word.is_empty());
            assert_eq!(words(text).collect::<Vec<_>>(), split.collect::<Vec<_>>(), "{text}");
        }
    }

    #[test]
    fn a_piece_needs_what_its_names_need() {
        let hash = |inner: &str, other: &str, runtime: &str| {
            let inner = format!("pub struct Inner {{\n    pub f_n: {inner},\n}}\nimpl Show for Inner {{}}\n");
            let texts =
                [&inner, "pub struct Outer {\n    pub f_i: Inner,\n}\n", other, "    pub safe fn make() -> Outer;"];
            let items = Items::new(texts.map(|text| ("", text)).to_vec(), vec![runtime, &other[..0]]);
            ["fn a() { make(); }", "fn b(x: u8) {}"].map(|code| items.hash_for(code))
        };
        let [a, b] = hash("u8", "pub enum Other {}\n", "fn start() {}");
        assert_eq!(hash("u8", "pub enum Other { A }\n", "fn start() {}"), [a, b]);
        let [new_a, new_b] = hash("u16", "pub enum Other {}\n", "fn start() {}");
        assert!(new_a != a && new_b == b);
        let [new_a, new_b] = hash("u8", "pub enum Other {}\n", "fn start() { }");
        assert!(new_a != a && new_b != b);
        let items = Items::new(vec![("", "pub struct New;")], vec!["", "fn start() {}", ""]);
        assert_eq!(items.hash_for("fn b(x: u8) {}"), b);
        // Another type can be cloned too.
        let clone = "pub struct New;\nimpl Clone for New { #[inline] fn clone(&self) -> Self { New } }\n";
        let [with, without] = [vec![("", "pub struct New;"), ("", clone)], vec![("", "pub struct New;")]]
            .map(|texts| Items::new(texts, vec!["fn start() {}"]).hash_for("fn c(x: &u8) { x.clone(); }"));
        assert_eq!(with, without);
        // Without a name it counts for all.
        let [new_a, new_b] = hash("u8", "impl Show for u8 {}\n", "fn start() {}");
        assert!(new_a != a && new_b != b);
    }
}
