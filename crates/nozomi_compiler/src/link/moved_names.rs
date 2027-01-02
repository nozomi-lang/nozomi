//! A name that this file can't see, and another module of the package has: which one it is, and the
//! `use` line for it. After a file is split in two, most names are like that.

use super::*;

/// Where a name is that somebody left out the way to.
enum Home {
    Nowhere,
    /// In this module alone.
    One(usize),
    /// In this module alone, which doesn't list it in its `.nzi`.
    Hidden(usize),
    Several(Vec<usize>),
}

impl Linker {
    fn home_of(&self, name: &str) -> Home {
        // An `extern` block has types of C, and a `use` leads none of ours there.
        if self.modules[self.at].is_c {
            return Home::Nowhere;
        }

        let own = self.modules[self.at].package;
        let has_it = |m: &usize| {
            let module = &self.modules[*m];
            *m != self.at
                && own.is_some()
                && module.package == own
                && !module.is_c
                && module.declared.contains_key(name)
        };
        let (shown, hidden): (Vec<usize>, Vec<usize>) =
            (0..self.modules.len()).filter(has_it).partition(|m| self.is_visible(*m, name));

        match (&shown[..], &hidden[..]) {
            ([], []) => Home::Nowhere,
            ([m], _) => Home::One(*m),
            ([], [m]) => Home::Hidden(*m),
            ([], _) => Home::Several(hidden),
            _ => Home::Several(shown),
        }
    }

    /// `Domain`, or the main file, which has no name.
    fn called(&self, m: usize) -> String {
        match self.modules[m].name.as_str() {
            "" => "the main file".into(),
            name => format!("`{name}`"),
        }
    }

    fn path_in(&self, m: usize, name: &str) -> String {
        let module = self.modules[m].name.as_str();
        ["Crate", module, name].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(".")
    }

    /// Says which modules have it, if one of them doesn't show it or if there are several.
    fn without_one_home(&self, name: &str, home: &Home) -> Option<String> {
        match home {
            Home::Nowhere | Home::One(_) => None,
            Home::Hidden(m) => {
                let file = self.modules[*m].interface.as_ref().map_or("its `.nzi`".into(), |l| format!("`{}`", l.file));
                Some(format!("{} has it, but {file} doesn't list it", self.called(*m)))
            }
            Home::Several(all) => {
                let names: Vec<String> = all.iter().map(|m| self.called(*m)).collect();
                let (last, before) = names.split_last()?;
                let way = self.path_in(all[0], name);
                Some(format!("{} and {last} have one: add the right `use`, such as `use {way}`", before.join(", ")))
            }
        }
    }

    /// An error for a name without its `use`, if a module of this package has it.
    pub(super) fn is_elsewhere(&mut self, name: &str, span: &Span) -> bool {
        if self.is_local(name) {
            return false;
        }

        let home = self.home_of(name);

        // `use Order.total` has an edit that brings the name.
        let brings = |e: &CheckError| {
            let is_use = e.help.as_ref().is_some_and(|help| help.starts_with("write `use Crate."));
            is_use && self.sources.locate(&e.span).0 == self.sources.locate(span).0 && {
                self.sources.text(&e.span).ends_with(&format!(".{name}"))
            }
        };

        if self.errors.iter().any(brings) {
            return true;
        }

        let (help, fix) = match home {
            Home::Nowhere => return false,
            Home::One(m) => {
                let line = format!("use {}", self.path_in(m, name));
                (format!("{} has it: add `{line}`", self.called(m)), self.with_use_line(&line, span))
            }
            _ => (self.without_one_home(name, &home).unwrap_or_default(), None),
        };
        let before = self.errors.len();
        self.error("unknown-name", span, format!("`{name}` is not defined"), Some(help));

        if let Some(e) = self.errors.get_mut(before) {
            e.fix = fix;
        }

        true
    }

    /// The help for `Stock.TestClock`, if another module has the `TestClock`. `names[i]` is what the
    /// module doesn't have. `span` can go on behind the path, as in `Stock.TestClock { n: 1 }`.
    pub(super) fn in_another_module(&self, names: &[&str], i: usize, span: &Span) -> Option<(String, Option<Fix>)> {
        let name = names[i];
        let home = self.home_of(name);

        if let Some(help) = self.without_one_home(name, &home) {
            return Some((help, None));
        }

        let Home::One(m) = home else { return None };
        let (way, short) = (self.path_in(m, name), names[i..].join("."));

        let known = match self.uses.get(name) {
            Some(Target::Item(full, _)) => Some(*full == self.modules[m].full(name)),
            Some(_) => Some(false),
            None => self.modules[self.at].declared.contains_key(name).then_some(false),
        };
        let (path, text) = (names.join("."), self.sources.text(span));
        let place = match text.strip_prefix(path.as_str()) {
            // `find_types` looks for the place of a type.
            _ if self.in_type.is_some() => Some(span.clone()),
            Some(rest) if !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') => {
                Some(span.start..span.start + path.len())
            }
            _ => None,
        };
        let write = || Fix::replace(Applies::Machine, place.clone()?, short.clone());

        Some(match known {
            Some(true) => (format!("{} has it: write `{name}`", self.called(m)), write()),
            // The file has another one of this name.
            Some(false) => (format!("{} has it: `{way}`", self.called(m)), None),
            None => {
                let line = self.with_use_line(&format!("use {way}"), span);
                let fix = write().zip(line).map(|(mut fix, line)| {
                    fix.edits.extend(line.edits);
                    fix.edits.sort_by_key(|e| e.span.start);
                    fix
                });
                (format!("{} has it: add `use {way}`, and write `{name}` here", self.called(m)), fix)
            }
        })
    }

    /// The last error is about a `use` line whose name has moved to another module. `removed` is the
    /// text that goes with this name.
    pub(super) fn moved_use(&mut self, path: &[String], span: &Span, removed: Span) {
        let Some(name) = path.last().filter(|_| path[0] == "Crate" && path.len() > 2) else { return };
        let home = self.home_of(name);

        let (help, fix) = match home {
            Home::One(m) => {
                let way = self.path_in(m, name);
                let fix = match self.sources.text(span).find(&path.join(".")) {
                    Some(at) => {
                        let start = span.start + at;
                        Fix::replace(Applies::Machine, start..start + path.join(".").len(), way.clone())
                    }
                    // `use Crate.Domain.{State, Seat}`
                    None => self.with_use_line(&format!("use {way}"), span).and_then(|mut fix| {
                        fix.edits.extend(Fix::replace(Applies::Machine, removed, "")?.edits);
                        Some(fix)
                    }),
                };
                (format!("{} has it: write `use {way}`", self.called(m)), fix)
            }
            _ => match self.without_one_home(name, &home) {
                Some(help) => (help, None),
                None => return,
            },
        };

        if let Some(e) = self.errors.last_mut() {
            (e.help, e.fix) = (Some(help), fix);
        }
    }
}
