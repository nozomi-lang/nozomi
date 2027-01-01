use crate::{Race, Random};
use compact_str::{CompactString, format_compact};
use memchr::memmem;

pub fn races() -> Vec<Race> {
    vec![
        ("find_long", "memchr", || find_long(finder)),
        ("find_short", "memchr", || find_short(finder)),
        ("sort_texts", "sort_unstable", || sort_texts(|names| names.sort_unstable())),
        ("short_texts", "compact_str", || short_texts::<CompactString>()),
    ]
}

/// memchr prepares a search once, for many texts.
fn finder(part: &'static str) -> impl Fn(&str) -> Option<usize> {
    let finder = memmem::Finder::new(part);
    move |text| finder.find(text.as_bytes())
}

/// The text of `wordcount`.
pub fn words(size: usize) -> String {
    let words = ["the", "river", "runs", "past", "a", "small", "wooden", "house", "and", "never", "stops", "café"];
    let mut state = 7u32;
    let mut text = String::new();
    for i in 0..size {
        state = state.wrapping_mul(1103515245).wrapping_add(12345);
        text.push_str(words[((state >> 16) % 12) as usize]);
        if state % 5 == 0 {
            text.push_str(&format_compact!("{}", i % 1000));
        }
        text.push(' ');
    }
    text
}
#[unsafe(no_mangle)]
extern "C" fn rivals_words(size: usize, len: &mut usize) -> *const u8 {
    let text = words(size).leak();
    *len = text.len();
    text.as_ptr()
}

fn find_long<F: Fn(&str) -> Option<usize>>(find: impl Fn(&'static str) -> F) {
    let (full, panicked) = (find("disk full"), find("panicked"));
    let mut text = "2026-12-24 10:15:03 request served in 12 ms, 200 OK\n".repeat(80_000);
    text.push_str("2026-12-24 10:15:04 disk full\n");
    let mut sum = 0;
    for _ in 0..100 {
        sum += full(&text).unwrap_or(0);
        if panicked(&text).is_some() {
            sum += 1;
        }
    }
    println!("{sum}");
}

fn find_short<F: Fn(&str) -> Option<usize>>(find: impl Fn(&'static str) -> F) {
    let (error, ms) = (find("error"), find(" ms"));
    let line = |i: u32| {
        if i % 3 == 0 { format!("{i} error: disk full") } else { format!("{i} request served in {} ms", i % 97) }
    };
    let lines: Vec<String> = (0..100_000).map(line).collect();
    let mut sum = 0;
    for _ in 0..20 {
        for line in &lines {
            if error(line).is_some() {
                sum += 1;
            }
            sum += ms(line).unwrap_or(0);
        }
    }
    println!("{sum}");
}

pub fn sort_texts(sort: impl Fn(&mut Vec<String>)) {
    let mut random = Random(42);
    let mut names: Vec<String> = (0..300_000).map(|_| format!("name {}", (random.next() >> 20) % 1_000_000)).collect();
    sort(&mut names);
    println!("{} {}", names[0], names[150_000]);
}

trait Text: Default + Clone + PartialEq {
    fn push(&mut self, c: char);
    fn push_str(&mut self, text: &str);
    fn len(&self) -> usize;
}
macro_rules! text {
    ($t:ty) => {
        impl Text for $t {
            fn push(&mut self, c: char) {
                self.push(c)
            }
            fn push_str(&mut self, text: &str) {
                self.push_str(text)
            }
            fn len(&self) -> usize {
                self.len()
            }
        }
    };
}
text!(CompactString);

fn short_texts<T: Text>() {
    let letters = ["ab", "cde", "fghi", "jklmn"];
    let mut state = 7u32;
    let mut texts = Vec::new();
    for _ in 0..1_500_000 {
        state = state.wrapping_mul(1103515245).wrapping_add(12345);
        let mut text = T::default();
        text.push_str(letters[((state >> 16) % 4) as usize]);
        text.push('-');
        text.push_str(letters[((state >> 20) % 4) as usize]);
        texts.push(text);
    }
    let copies = texts.clone();
    let (mut same, mut bytes) = (0, 0);
    for i in 1..copies.len() {
        if copies[i] == texts[i - 1] {
            same += 1;
        }
        bytes += copies[i].len();
    }
    println!("{same} {bytes}");
}
