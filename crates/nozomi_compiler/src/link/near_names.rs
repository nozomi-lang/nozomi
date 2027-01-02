//! What someone may have meant with a name that nothing has: the nearest one of all that the
//! file can write there. Only the linker knows which these are.

use super::*;
use crate::check::{nearest, STD_TRAITS};
use crate::prelude::{BUILT_IN_TYPES, PRELUDE};

impl Linker {
    /// Notes where a type that nothing has is written first, and which one it can stand for.
    pub(super) fn note_unknown_type(&mut self, names: &[&str], generics: &[String], span: &Span) {
        let name = names.join(".");

        if is_built_in(&name) || self.unknown_types.contains_key(&name) {
            return;
        }

        let near = match names {
            [first, rest @ ..] if !rest.is_empty() => {
                let modules = self.modules_here();
                let near = nearest(first, modules.iter().map(String::as_str));
                near.map(|near| [&[near], rest].concat().join("."))
            }
            _ => {
                let types = self.types_here();
                let params = generics.iter().chain(&self.type_params).map(String::as_str);
                nearest(&name, params.chain(types.iter().map(String::as_str))).map(String::from)
            }
        };
        self.unknown_types.insert(name, UnknownType { at: span.clone(), near });
    }

    /// Notes what a name in the code can stand for, if nothing outside the function has it. The
    /// checker knows the names inside. It comes only after the crates are built, so before the first
    /// time this is the error.
    pub(super) fn note_unknown_name(&mut self, names: &[&str], span: &Span) {
        let name = names[0];

        // The library has no mistakes, and most of its names here are of variants.
        if self.modules[self.at].std() || self.is_local(name) || self.near_names.contains_key(name) {
            return;
        }

        let mut all = self.values_here();

        // `Ordr.new` or `Jsn.parse`
        if names.len() > 1 {
            all.extend(self.types_here());
            all.extend(self.modules_here());
        }

        let is_open = |l: &Self| name == "Self" || l.is_left_out(name);
        let is_wrong = self.left_out_crates && !is_open(self) && !all.iter().any(|known| known == name);

        if is_wrong {
            let mut inside: Vec<String> = self.locals.iter().flatten().cloned().collect();
            inside.sort();
            all.splice(0..0, inside);
            all.extend(self.left_out.iter().filter(|(m, _)| *m == self.at).map(|(_, name)| name.clone()));
        }

        let Some(near) = nearest(name, all.iter().map(String::as_str)).map(String::from) else { return };

        if is_wrong {
            let at = span.start..span.start + name.len();
            let before = self.errors.len();
            let help = format!("did you mean `{near}`?");
            self.error("unknown-name", &at, format!("`{name}` is not defined"), Some(help));

            if let Some(e) = self.errors.get_mut(before) {
                e.fix = Fix::replace(Applies::Maybe, at, near.clone());
            }
        }

        self.near_names.insert(name.to_string(), near);
    }

    /// The name at `i` of a `use` line has none of the names that can be there. The `help` is for one
    /// that is near to none of them.
    pub(super) fn misspelt_use(
        &mut self,
        (path, i): (&[String], usize),
        known: Vec<String>,
        message: String,
        help: String,
        span: &Span,
    ) {
        let Some(near) = nearest(&path[i], known.iter().map(String::as_str)) else {
            return self.error("unknown-name", span, message, Some(help));
        };

        let right = [&path[..i], &[near.to_string()]].concat().join(".");
        let written = path[..=i].join(".");
        let at = self.sources.text(span).find(&written).map(|at| span.start + at);
        let before = self.errors.len();
        self.error("unknown-name", span, message, Some(format!("did you mean `{right}`?")));

        if let (Some(e), Some(at)) = (self.errors.get_mut(before), at) {
            e.fix = Fix::replace(Applies::Maybe, at..at + written.len(), right);
        }
    }

    /// What a `use` line can take from a module.
    pub(super) fn names_of(&self, m: usize) -> Vec<String> {
        let module = &self.modules[m];
        let declared = module.declared.keys().filter(|name| self.is_visible(m, name));
        declared.chain(module.mods.keys()).cloned().collect()
    }

    /// The functions and constants that need no path in this file.
    fn values_here(&self) -> Vec<String> {
        let is_value = |item: &Item| *item == Item::Value;
        let own = self.modules[self.at].declared.iter().filter(|(_, item)| is_value(item)).map(|(name, _)| name);
        let used = self.uses.iter().filter(|(_, target)| matches!(target, Target::Item(_, item) if is_value(item)));
        let of_library = library_names().map(|(name, _)| name).filter(|name| name.starts_with(char::is_lowercase));
        let of_library = of_library.chain(PRELUDE.iter().map(|f| f.0)).map(String::from);
        let from_stars = self.stars.iter().flat_map(|star| self.items_of(&star.from, is_value));
        let cases = ["Some", "None", "Ok", "Err"].map(String::from);
        own.chain(used.map(|(name, _)| name)).cloned().chain(of_library).chain(from_stars).chain(cases).collect()
    }

    fn modules_here(&self) -> Vec<String> {
        let used = self.uses.iter().filter(|(_, target)| !matches!(target, Target::Item(..)));
        let of_library = STD.iter().filter(|s| s.1).map(|s| s.0.to_string());
        used.map(|(name, _)| name.clone()).chain(of_library).collect()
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
        let from_stars = self.stars.iter().flat_map(|star| self.items_of(&star.from, is_type));

        own.map(|(name, _)| name.clone())
            .chain(used.map(|(name, _)| name.clone()))
            .chain(BUILT_IN_TYPES.iter().chain(&of_library.collect::<Vec<_>>()).map(|name| name.to_string()))
            .chain(from_stars)
            .collect()
    }

    /// Those that a `use Crate.Order.*` brings, without the traits.
    fn items_of(&self, from: &Place, is_wanted: impl Fn(&Item) -> bool) -> Vec<String> {
        let Place::Module(m) = from else { return vec![] };
        let module = &self.modules[*m];
        let own = module
            .declared
            .iter()
            .filter(|(name, item)| is_wanted(item) && self.is_visible(*m, name) && !self.is_trait(&module.full(name)));
        own.map(|(name, _)| name.clone()).collect()
    }

    pub(super) fn is_trait(&self, full: &str) -> bool {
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
