//! Two types of one name: one reads itself, and of the other one a `&mut`.

pub trait Reads {
    fn next_word(&mut self) -> Option<String>;
}

pub mod whole {
    use super::Reads;

    pub struct Reader(pub Vec<String>);
    impl Reads for Reader {
        fn next_word(&mut self) -> Option<String> {
            self.0.pop()
        }
    }
}

pub mod by_lending {
    use super::Reads;

    pub struct Reader {
        words: Vec<String>,
    }
    impl Reader {
        pub fn of(text: &str) -> Reader {
            Reader { words: text.split(' ').rev().map(str::to_string).collect() }
        }
        pub fn left(&self) -> usize {
            self.words.len()
        }
    }
    impl Reads for &mut Reader {
        fn next_word(&mut self) -> Option<String> {
            self.words.pop()
        }
    }
}

/// The next two words.
pub fn two<R: Reads>(mut from: R) -> String {
    let words = [from.next_word(), from.next_word()];
    words.into_iter().flatten().collect::<Vec<_>>().join("+")
}
