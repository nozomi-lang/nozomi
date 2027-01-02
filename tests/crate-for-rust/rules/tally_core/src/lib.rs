//! A list of entries, and rules that say which ones can be there.

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub amount: i64,
}

pub trait Rule {
    /// Why an entry can't be there, if `sum` is that of the others.
    fn refuses(&self, entry: &Entry, sum: i64) -> Option<String>;

    /// An entry is there now.
    fn added(&mut self, _entry: &Entry) {}

    fn label(&self) -> &str {
        "a rule"
    }
}

/// What other threads can ask, with a type that the `impl` says.
pub trait Report: Send + Sync {
    type Line: std::fmt::Display;

    fn line(&self, entry: &Entry) -> Self::Line;
}

pub fn lines(report: impl Report + 'static, entries: Vec<Entry>) -> Vec<String> {
    let work = move || entries.iter().map(|entry| report.line(entry).to_string()).collect();
    std::thread::spawn(work).join().unwrap()
}

#[derive(Default)]
pub struct Ledger {
    rules: Vec<Box<dyn Rule>>,
    entries: Vec<Entry>,
}

impl Ledger {
    pub fn new() -> Ledger {
        Ledger::default()
    }

    pub fn add_rule(&mut self, rule: impl Rule + 'static) {
        self.rules.push(Box::new(rule));
    }

    pub fn add(&mut self, name: &str, amount: i64) -> Result<(), String> {
        let entry = Entry { name: name.into(), amount };
        let sum = self.entries.iter().map(|e| e.amount).sum();

        for rule in &self.rules {
            if let Some(why) = rule.refuses(&entry, sum) {
                return Err(format!("{}: {why}", rule.label()));
            }
        }

        self.rules.iter_mut().for_each(|rule| rule.added(&entry));
        self.entries.push(entry);
        Ok(())
    }
}
