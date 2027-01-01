//! What lowering finds beside the functions themselves. Each function has notes of its own, which
//! don't depend on the functions before it. At the end of a round they become one.

use super::again::Asked;
use super::borrows::borrow_count;
use super::*;

/// The start of an error that the program gets once, however often it needs what is missing.
pub(super) const CANT_COMPILE: &str = "Nozomi can't compile ";

#[derive(Debug, Default)]
pub(super) struct Types {
    known: HashSet<Ty>,
    all: Vec<(Ty, bool)>,
}

impl Types {
    /// Is it a new one?
    pub fn add(&mut self, t: &Ty, is_exact: bool) -> bool {
        if self.known.contains(t) {
            return false;
        }

        self.known.insert(t.clone());
        self.all.push((t.clone(), is_exact));
        true
    }

    pub fn iter(&self) -> impl Iterator<Item = &(Ty, bool)> {
        self.all.iter()
    }
}

#[derive(Debug, Default)]
pub(super) struct Notes {
    /// Has it found something that the next round has to know?
    pub is_new: bool,
    /// See `Lowerer::is_used`.
    pub is_used: bool,
    /// Does it have something without a right type?
    pub is_wrong: bool,
    /// The functions it asks for, and whether it still needs them. It only tried the others.
    pub asked: Vec<(Rc<Asked>, bool)>,
    /// The function values it calls, and whether those change something.
    pub stored: Vec<(Ty, bool)>,
    /// The types it has, and whether they were in the brackets of a Rust one.
    pub types: Types,
    pub errors: Vec<CheckError>,
    pub warnings: Vec<CheckError>,
    /// See `borrows`: the place of a name, its type, and whether that comes from a `T` that is a
    /// borrow itself.
    pub borrows: Vec<(usize, Type, bool)>,
    /// The parameters without a type that get a value from some of the calls.
    pub value_params: HashSet<usize>,
    /// See `Program::typed_borrows`.
    pub typed_borrows: HashSet<Span>,
    /// See `Program::named_values`.
    pub named_values: HashMap<usize, usize>,
    /// See `Program::own_names`.
    pub own_names: HashSet<Span>,
    /// See `Program::piped_indexes`.
    pub piped_indexes: HashMap<Span, Span>,
    /// Where each `mut` is, with its pattern and name, and which of those something changes.
    pub mutable: HashMap<usize, (Span, String)>,
    pub changed_names: HashSet<usize>,
    /// Where a name of a pattern with alternatives is, and where another one of them has it.
    pub same_names: Vec<(usize, usize)>,
    /// Checked access to an item by key, supplied by the library.
    pub index_places: HashMap<Ty, String>,
    /// The types that become a `dyn`, and which.
    pub dyns: Vec<(Ty, Ty)>,
    /// The Maps that a `HashMap` turns into, and the `insert` of each.
    pub filled: HashMap<Ty, String>,
    /// The types with a Rust derive that Rust sees values of.
    pub twins: HashSet<Ty>,
    /// The types in the brackets of a Rust type that the checker left open, if the program needs them.
    pub open_types: HashSet<u32>,
}

impl Notes {
    pub fn add(&mut self, more: Notes) {
        for e in more.errors {
            let is_known = |x: &CheckError| x.message == e.message;

            if !e.message.starts_with(CANT_COMPILE) || !self.errors.iter().any(is_known) {
                self.errors.push(e);
            }
        }

        self.warnings.extend(more.warnings);
        self.borrows.extend(more.borrows);
        self.value_params.extend(more.value_params);
        self.typed_borrows.extend(more.typed_borrows);
        self.named_values.extend(more.named_values);
        self.own_names.extend(more.own_names);
        self.piped_indexes.extend(more.piped_indexes);
        self.mutable.extend(more.mutable);
        self.changed_names.extend(more.changed_names);
        self.same_names.extend(more.same_names);
        self.index_places.extend(more.index_places);
        self.filled.extend(more.filled);
        self.twins.extend(more.twins);
        self.open_types.extend(more.open_types);
    }

    /// See `Program::borrows`.
    pub fn borrows(&mut self) -> HashMap<usize, Type> {
        let mut all = HashMap::new();
        let mut of_params = HashSet::new();

        for (at, new, is_of_param) in std::mem::take(&mut self.borrows) {
            // A `&mut` is only the type if every call gives one.
            if matches!(new, Type::Ref { mutable: true, .. }) && self.value_params.contains(&at) {
                continue;
            }

            if is_of_param {
                if !all.contains_key(&at) {
                    all.insert(at, new);
                    of_params.insert(at);
                }
            } else if of_params.remove(&at) {
                // The first caller gave a borrow, and this one shows what is always borrowed.
                all.insert(at, new);
            } else {
                // A function is lowered once for the types it has alone, and those say nothing
                // about the borrows that its callers give: `count text.words`.
                let known = all.entry(at).or_insert_with(|| new.clone());

                if borrow_count(known) < borrow_count(&new) {
                    *known = new;
                }
            }
        }

        all
    }
}
