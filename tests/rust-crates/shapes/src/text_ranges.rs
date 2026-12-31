//! Ranges of texts, as the keys of a database.

use std::borrow::Borrow;
use std::ops::RangeBounds;

pub struct Names {
    pub all: Vec<String>,
}

impl Names {
    pub fn new(all: &[&str]) -> Names {
        Names { all: all.iter().map(|name| name.to_string()).collect() }
    }

    /// As in `fjall` and `sled`.
    pub fn range<K: AsRef<[u8]>, R: RangeBounds<K>>(&self, range: R) -> Vec<String> {
        let start = range.start_bound().map(|k| k.as_ref().to_vec());
        let end = range.end_bound().map(|k| k.as_ref().to_vec());
        let is_in = |name: &&String| (start.clone(), end.clone()).contains(&name.as_bytes().to_vec());
        self.all.iter().filter(is_in).cloned().collect()
    }

    /// As in `redb`.
    pub fn lent<'a, K: Borrow<&'a str>>(&self, range: impl RangeBounds<K>) -> usize {
        let start = range.start_bound().map(|k| *k.borrow());
        let end = range.end_bound().map(|k| *k.borrow());
        self.all.iter().filter(|name| (start, end).contains(&name.as_str())).count()
    }

    pub fn owned(&self, range: impl RangeBounds<String>) -> usize {
        self.all.iter().filter(|name| range.contains(name)).count()
    }
}
