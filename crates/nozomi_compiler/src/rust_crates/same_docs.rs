//! What is read about a crate, for the language server, which checks a program at each key. To
//! read it again takes longer than all the rest of a check.

use super::docs::Docs;
use super::import::STD;
use nozomi_syntax::table::{HashMap, New, Quick};
use std::cell::RefCell;
use std::hash::Hasher;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

struct Same {
    docs: Rc<Docs>,
    /// How this program calls the crates that it names.
    called: Vec<(String, Option<String>)>,
    /// The last check that used it.
    used: usize,
}

#[derive(Default)]
struct All {
    /// By the name of the crate, and the length and hash of the text.
    docs: HashMap<(String, usize, u64), Same>,
    checks: usize,
}

/// A program that isn't checked again in so many checks was closed, or has other versions now.
const UNUSED: usize = 200;

static STAYS: AtomicBool = AtomicBool::new(false);

thread_local! {
    static ALL: RefCell<Option<All>> = const { RefCell::new(None) };
    static SHOWN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// A check reads only the methods that the program calls. The editor asks what else these types of
/// crates have.
pub fn with_all_methods_of<T>(types: Vec<String>, check: impl FnOnce() -> T) -> T {
    SHOWN.set(types);
    let checked = check();
    SHOWN.take();
    checked
}

pub(super) fn has_all_methods(name: &str) -> bool {
    SHOWN.with_borrow(|types| types.iter().any(|t| t == name))
}

/// This command ends after one check. To give back what it read about crates takes a tenth of that.
pub fn leave_docs() {
    STAYS.store(true, Ordering::Relaxed);
}

/// From now on this thread keeps what it reads about crates.
pub fn keep_docs() {
    ALL.set(Some(All { docs: HashMap::new(), checks: 0 }));
}

/// A new check of a program begins.
pub(super) fn next_check() {
    ALL.with_borrow_mut(|all| {
        let Some(all) = all else { return };
        all.checks += 1;
        let checks = all.checks;
        all.docs.retain(|_, same| same.used + UNUSED > checks);
    });
}

/// What was read about `core`, `alloc` or `std`. It stays the same: a server finds Rust once.
pub(super) fn std_docs_of(name: &str) -> Option<Rc<Docs>> {
    ALL.with_borrow_mut(|all| {
        let All { docs, checks } = all.as_mut().filter(|_| STD.contains(&name))?;
        let (_, same) = docs.iter_mut().find(|(key, _)| key.0 == name)?;
        same.used = *checks;
        Some(same.docs.clone())
    })
}

/// `Docs::read`, or what it gave for the same text before.
pub(super) fn docs_of(name: &str, text: String, called: &dyn Fn(&str) -> Option<String>) -> Option<Rc<Docs>> {
    if ALL.with_borrow(|all| all.is_none()) {
        let docs = Docs::read(name, text, called).map(Rc::new);
        docs.iter().filter(|_| STAYS.load(Ordering::Relaxed)).for_each(|docs| std::mem::forget(docs.clone()));
        return docs;
    }

    let mut hasher = Quick::default();
    hasher.write(text.as_bytes());
    let key = (name.to_string(), text.len(), hasher.finish());

    let known = ALL.with_borrow_mut(|all| {
        let All { docs, checks } = all.as_mut()?;
        let same = docs.get_mut(&key).filter(|s| s.called.iter().all(|(name, own)| called(name) == *own))?;
        same.used = *checks;
        Some(same.docs.clone())
    });

    if known.is_some() {
        return known;
    }

    let asked = RefCell::new(Vec::new());
    let docs = Rc::new(Docs::read(name, text, &|name| {
        let own = called(name);
        asked.borrow_mut().push((name.to_string(), own.clone()));
        own
    })?);

    ALL.with_borrow_mut(|all| {
        let Some(all) = all else { return };
        all.docs.insert(key, Same { docs: docs.clone(), called: asked.take(), used: all.checks });
    });
    Some(docs)
}

#[test]
fn a_text_is_read_again_when_it_or_the_program_changed() {
    let text = |path: &str| {
        let paths = format!(r#"{{"0": {{"crate_id": 1, "path": ["b", "{path}"], "kind": "struct"}}}}"#);
        let json =
            format!(r#"{{"root": 0, "format_version": 57, "index": {{}}, "paths": {paths}, "external_crates": {{}}}}"#);
        super::rustdoc::Rustdoc::read("a", &json).unwrap().write()
    };
    let docs = |text: &str, own: &str| {
        next_check();
        docs_of("a", text.into(), &|_| Some(own.into())).unwrap()
    };
    let (one, two) = (text("One"), text("Two"));

    // A command checks a program once, and keeps nothing.
    assert!(!Rc::ptr_eq(&docs(&one, "b"), &docs(&one, "b")));
    keep_docs();
    let first = docs(&one, "b");
    assert!(Rc::ptr_eq(&first, &docs(&one, "b")));
    assert!(!Rc::ptr_eq(&first, &docs(&two, "b")));
    assert!(Rc::ptr_eq(&first, &docs(&one, "b")));
    assert!(!Rc::ptr_eq(&first, &docs(&one, "c")));

    // The files of Rust's library are large, and don't change.
    assert!(std_docs_of("a").is_none() && std_docs_of("core").is_none());
    let core = docs_of("core", one, &|_| None).unwrap();
    assert!(Rc::ptr_eq(&core, &std_docs_of("core").unwrap()));
}
