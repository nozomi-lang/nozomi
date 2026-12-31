//! What someone may have meant with a name that nothing has: the nearest one of all that the
//! file can write there. Only the linker knows which these are.

use super::*;
use crate::builtins::BUILT_IN_TYPES;
use crate::check::{nearest, STD_TRAITS};

impl Linker {
    /// Notes where a type that nothing has is written first, and which one it can stand for.
    pub(super) fn note_unknown_type(&mut self, names: &[&str], generics: &[String], span: &Span) {
        let name = names.join(".");

        if is_built_in(&name) || self.unknown_types.contains_key(&name) {
            return;
        }

        let types = if names.len() == 1 { self.types_here() } else { vec![] };
        let params = generics.iter().chain(&self.type_params).filter(|_| names.len() == 1).map(String::as_str);
        let near = nearest(&name, params.chain(types.iter().map(String::as_str))).map(String::from);
        self.unknown_types.insert(name, UnknownType { at: span.clone(), near });
    }

    /// The types that need no path in this file.
    fn types_here(&self) -> Vec<String> {
        let module = &self.modules[self.at];
        let own = module.declared.iter().filter(|(name, item)| is_type(item) && !self.is_trait(&module.full(name)));
        let used = self.uses.iter().filter(|(_, target)| match target {
            Target::Item(full, item) => is_type(item) && !self.is_trait(full),
            Target::Module(m) => self.main_type(*m).is_some(),
            Target::RustModule(_) => false,
        });
        let of_library = library_names().map(|(name, _)| name).filter(|name| {
            let is_in = |nzi: &str| nzi.lines().any(|line| declares(line, name));
            let module = STD_NAMES.iter().find(|n| n.0 == *name).map_or(*name, |n| n.1);
            let is_there = STD.iter().any(|s| s.0 == module && s.1) || self.uses.contains_key(module);
            is_there && library_types(module).is_some_and(is_in)
        });
        let from_stars = self.stars.iter().flat_map(|star| self.types_of(&star.from));

        own.map(|(name, _)| name.clone())
            .chain(used.map(|(name, _)| name.clone()))
            .chain(BUILT_IN_TYPES.iter().chain(&of_library.collect::<Vec<_>>()).map(|name| name.to_string()))
            .chain(from_stars)
            .collect()
    }

    /// The types that a `use Crate.Order.*` brings.
    fn types_of(&self, from: &Place) -> Vec<String> {
        let Place::Module(m) = from else { return vec![] };
        let module = &self.modules[*m];
        let own = module
            .declared
            .iter()
            .filter(|(name, item)| is_type(item) && self.is_visible(*m, name) && !self.is_trait(&module.full(name)));
        own.map(|(name, _)| name.clone()).collect()
    }

    fn is_trait(&self, full: &str) -> bool {
        let is_in = |m: &Module| m.traits.iter().any(|name| m.full(name) == full);
        STD_TRAITS.contains(&full) || self.modules.iter().any(is_in)
    }
}

fn is_type(item: &Item) -> bool {
    matches!(item, Item::Struct | Item::Type)
}

/// Is this the `struct Set<T>` of a `.nzi` file?
fn declares(line: &str, name: &str) -> bool {
    let words = line.strip_prefix("struct ").or_else(|| line.strip_prefix("enum "));
    words.is_some_and(|words| words.split([' ', '<']).next() == Some(name))
}
