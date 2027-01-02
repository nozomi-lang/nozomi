//! A round finds something new about a few functions. The next one lowers only those again, and the
//! ones that ask for them: for all others, the function and its notes are the same as before.
//!
//! So what lowering reads about another function has to be in `Notes::asked` or `Notes::stored`, and
//! what it says about the program in the notes too. A debug build lowers each function all the same,
//! and stops if something else comes out.

use super::*;

/// With `false`, each round lowers every function, and the ownership check looks at all of them to
/// find what they lend.
pub(crate) const TAKES_AGAIN: bool = true;

/// Programs need up to four rounds, and a long chain of functions one for each. After so many, a
/// check starts from nothing and lowers every function in each round: should the notes lack
/// something, it has an end all the same.
pub(super) const MOST_ROUNDS: usize = 30;

/// A function that another one asks for, and what was known about it then.
pub(super) struct Asked {
    pub key: Key,
    pub modes: Vec<Mode>,
    pub name: String,
}

/// Without the name: one that was only tried has another one each time, and the function shows those
/// that it needs.
impl std::fmt::Debug for Asked {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:?} {:?}", self.key, self.modes)
    }
}

pub(super) struct Lowered<'a> {
    pub job: Rc<Job<'a>>,
    pub function: Function,
    pub notes: Notes,
}

/// The same beside its function, which is in the program.
pub(super) type Noted<'a> = (Rc<Job<'a>>, Notes);

impl<'a> Lowerer<'a> {
    /// For the next round, if the program is only looked at for mistakes. A build makes everything
    /// anew.
    pub(super) fn keep(&mut self, all: impl IntoIterator<Item = Lowered<'a>>) {
        if self.takes_again {
            all.into_iter().for_each(|f| self.last.entry(f.job.def).or_default().push(f));
        }
    }

    pub(super) fn keep_all(&mut self, program: Program, notes: Vec<Noted<'a>>) {
        let functions = program.fns.into_items().into_iter().rev();
        self.keep(functions.zip(notes).map(|(function, (job, notes))| {
            let function = Function { functions: HashMap::new(), ..function };
            Lowered { job, function, notes }
        }));
    }

    pub(super) fn anew(&mut self, job: Rc<Job<'a>>) -> Lowered<'a> {
        let others = std::mem::take(&mut self.notes);
        let is_changed = std::mem::take(&mut self.changed);
        let function = self.function(&job);
        let mut notes = std::mem::replace(&mut self.notes, others);
        (notes.is_used, notes.is_new) = (self.is_used, self.changed);
        self.changed |= is_changed;
        Lowered { job, function, notes }
    }

    /// What the last round made of it, if nothing that it depends on has changed.
    pub(super) fn again(&mut self, job: &Rc<Job<'a>>) -> Option<Lowered<'a>> {
        let all = self.last.get(&(job.def as *const _))?;
        let at = all.iter().position(|last| self.is_as_before(job, last))?;

        // The instances of a generic function share its places, and what is known about those.
        if all.iter().any(|last| last.notes.is_new) {
            return None;
        }

        let last = self.last.get_mut(&(job.def as *const _))?.swap_remove(at);
        last.notes.types.iter().for_each(|(t, is_exact)| self.note_type(t, *is_exact));

        for (asked, is_needed) in &last.notes.asked {
            if *is_needed && !self.names.contains_key(&asked.key) {
                let job = self.last[&asked.key.0].iter().find(|l| l.job.key == asked.key).expect("it was asked for");
                self.jobs.push(job.job.clone());
                self.functions.take(&asked.name);
                self.names.insert(asked.key.clone(), asked.name.clone());
                self.asked_by.insert(asked.key.clone(), last.job.key.clone());
            }
        }

        if cfg!(debug_assertions) {
            let jobs = self.jobs.len();
            let anew = self.anew(job.clone());
            let is_same = anew.shown() == last.shown() && self.jobs.len() == jobs;
            assert!(is_same, "`{}` read something that isn't in its `Notes` (see `lower/again.rs`)", job.name);
        }

        Some(last)
    }

    fn is_as_before(&self, job: &Rc<Job<'a>>, last: &Lowered<'a>) -> bool {
        let notes = &last.notes;
        let has_name = |asked: &Asked| {
            let name = self.names.get(&asked.key);
            name.map_or(!self.functions.has(&asked.name), |name| *name == asked.name)
        };

        notes.is_used == self.is_used
            && (Rc::ptr_eq(job, &last.job) || **job == *last.job)
            && notes.stored.iter().all(|(t, is_changing)| self.changing_stored.contains(t) == *is_changing)
            && notes.asked.iter().all(|(a, is_needed)| self.modes[&a.key] == a.modes && (!is_needed || has_name(a)))
    }

    /// Does a call of this function value change something?
    pub(super) fn is_changing_stored(&mut self, t: &Ty) -> bool {
        let is_changing = self.changing_stored.contains(t);
        self.notes.stored.push((t.clone(), is_changing));
        is_changing
    }
}

impl Lowered<'_> {
    /// All of it, to compare.
    fn shown(&self) -> String {
        format!("{:?} {:?}", self.function, self.notes)
    }
}

impl PartialEq for Entry<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Entry::Var(a), Entry::Var(b)) => a == b,
            (Entry::Fn(a), Entry::Fn(b)) => a == b,
            (Entry::Const(a), Entry::Const(b)) => std::ptr::eq(a.value, b.value),
            _ => false,
        }
    }
}

impl PartialEq for LocalFn<'_> {
    fn eq(&self, other: &Self) -> bool {
        let same = |((name, def), (other, of)): (&(String, &FnDef), &(String, &FnDef))| {
            name == other && std::ptr::eq(*def, *of)
        };
        std::ptr::eq(self.def, other.def)
            && self.captures == other.captures
            && self.constants == other.constants
            && self.fns.len() == other.fns.len()
            && self.fns.iter().zip(&other.fns).all(same)
    }
}

impl PartialEq for Job<'_> {
    fn eq(&self, other: &Self) -> bool {
        // The rest follows from these.
        self.key == other.key
            && self.name == other.name
            && self.params == other.params
            && self.ret == other.ret
            && self.local == other.local
    }
}
