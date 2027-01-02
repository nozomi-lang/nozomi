//! Which program a module's file belongs to.

use crate::ast::Stmt;
use crate::link::snake;
pub use crate::packages::folders as package_folders;
use nozomi_syntax::table::{HashMap, New};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

/// The main file of the program that `file` is a module of: the one whose
/// `mod` lines lead to it. `None` for a main file, and for a file on its own.
pub fn main_file(file: &Path) -> Option<PathBuf> {
    main_file_with(file, &HashMap::new())
}

/// The same, reading open unsaved files from `open` instead of disk.
pub fn main_file_with(file: &Path, open: &HashMap<PathBuf, String>) -> Option<PathBuf> {
    let open = Open::new(open);

    open.find(file, &mut Vec::new()).or_else(|| {
        // An interface says what its module has, also when no program has that one.
        let module = file.with_extension("nz");
        let is_interface = file.extension().is_some_and(|e| e == "nzi");
        let is_open = || place(&module).is_some_and(|real| open.files.iter().any(|(_, at, _)| *at == real));
        (is_interface && (module.exists() || is_open())).then_some(module)
    })
}

/// The main files of all programs that `file` is a module of.
pub fn main_files(file: &Path) -> Vec<PathBuf> {
    let none = HashMap::new();
    let open = Open::new(&none);
    let mut file = file.to_path_buf();

    loop {
        match open.above(&file) {
            Some(Above::Module(parent)) => file = parent,
            Some(Above::Beside(files)) => {
                return files.into_iter().filter(|m| open.find(m, &mut Vec::new()).is_none()).collect();
            }
            None => return Vec::new(),
        }
    }
}

/// The `.nz` and `.nzi` files in a folder, and in those inside it.
pub fn source_files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut inside: Vec<PathBuf> =
        std::fs::read_dir(folder).into_iter().flatten().filter_map(|e| Some(e.ok()?.path())).collect();
    inside.sort();

    for path in inside {
        let name = path.file_name().unwrap_or_default().to_string_lossy();

        if path.is_dir() {
            let is_other = name.starts_with('.') || ["target", "node_modules"].contains(&&*name);

            if !is_other && !path.is_symlink() {
                found.extend(source_files(&path));
            }
        } else if name.ends_with(".nz") || name.ends_with(".nzi") {
            found.push(path);
        }
    }

    found
}

/// The files in a folder, and in those inside it, that have tests.
pub fn files_with_tests(folder: &Path) -> Vec<PathBuf> {
    let has_tests = |text: String| text.contains("#[test]") || crate::link::has_examples(&text);
    let files = source_files(folder).into_iter().filter(|f| std::fs::read_to_string(f).is_ok_and(has_tests));
    let mut found: Vec<PathBuf> = files.map(|f| f.with_extension("nz")).collect();
    found.dedup();
    found
}

/// The files that are open in an editor, whose text counts instead of the one on disk.
struct Open<'a> {
    /// The key in the map, where that file really is, and its text.
    files: Vec<(&'a PathBuf, PathBuf, &'a String)>,
}

/// Where the `mod` line for a file is.
enum Above {
    /// `order/pricing.nz` is a module of `order.nz`.
    Module(PathBuf),
    /// Main files, or other modules of a program.
    Beside(Vec<PathBuf>),
}

impl<'a> Open<'a> {
    fn new(open: &'a HashMap<PathBuf, String>) -> Self {
        let files = open.iter().map(|(path, text)| (path, place(path).unwrap_or(path.clone()), text));
        Open { files: files.collect() }
    }

    fn find(&self, file: &Path, seen: &mut Vec<PathBuf>) -> Option<PathBuf> {
        if seen.iter().any(|s| s == file) {
            return None;
        }

        seen.push(file.to_path_buf());

        match self.above(file)? {
            Above::Module(parent) => self.find(&parent, seen),
            Above::Beside(files) => files.into_iter().find(|m| self.find(m, seen).is_none()),
        }
    }

    /// The files with the `mod` line for `file`.
    fn above(&self, file: &Path) -> Option<Above> {
        let folder = file.parent()?;
        // `order/pricing.nz` is a module of `order.nz`.
        let folder = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
        let real_folder = folder.canonicalize().ok();
        let name = real_folder.as_ref().and_then(|p| p.file_name()).or_else(|| folder.file_name())?.to_owned();
        let around =
            if folder.file_name().is_some() { folder.with_file_name(name) } else { folder.join("..").join(name) };
        let parent = around.with_extension("nz");

        if place(&parent).is_some_and(|real| self.has_mod(&real, file)) {
            return Some(Above::Module(parent));
        }

        // The files of a program's own modules are next to its main file.
        let real_folder = real_folder.unwrap_or_else(|| folder.to_path_buf());
        let mut mains: Vec<(PathBuf, PathBuf)> = Vec::new();

        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name();

            if Path::new(&name).extension().is_none_or(|e| e != "nz") {
                continue;
            }

            let path = file.with_file_name(&name);
            let is_link = entry.file_type().is_ok_and(|t| t.is_symlink());
            let real = if is_link { place(&path) } else { Some(real_folder.join(&name)) };
            mains.extend(real.map(|real| (path, real)));
        }

        // One that isn't saved yet.
        for (path, real, _) in &self.files {
            if real.parent() == Some(&real_folder) && !mains.iter().any(|m| m.1 == *real) {
                mains.push((path.to_path_buf(), real.clone()));
            }
        }

        let own = place(file);
        mains.sort();
        let has_it = |(_, real): &(PathBuf, PathBuf)| Some(real) != own.as_ref() && self.has_mod(real, file);
        Some(Above::Beside(mains.into_iter().filter(has_it).map(|(path, _)| path).collect()))
    }

    /// Does the file at `real` have the `mod` line for `module`?
    fn has_mod(&self, real: &Path, module: &Path) -> bool {
        if real.extension().is_none_or(|e| e != "nz") {
            return false;
        }

        let mods = match self.files.iter().find(|(_, place, _)| place == real) {
            Some((_, _, text)) => mods_in(text),
            None => mods_on_disk(real),
        };
        module.file_stem().is_some_and(|m| mods.iter().any(|name| *m == **name))
    }
}

/// The files that the `mod` lines of this text name.
fn mods_in(text: &str) -> Rc<[String]> {
    if !text.contains("mod ") {
        return Rc::default();
    }

    let items = nozomi_syntax::parser::parse_file(text).0.items;
    items.iter().filter_map(|s| if let Stmt::Mod { name, .. } = s { Some(snake(name)) } else { None }).collect()
}

/// The same for a file on disk. An editor asks at each key, and `nozomi test` for each file: only a
/// file that changed is read again.
fn mods_on_disk(file: &Path) -> Rc<[String]> {
    type Read = (Option<SystemTime>, u64, Rc<[String]>);

    thread_local! {
        static READ: RefCell<HashMap<PathBuf, Read>> = RefCell::new(HashMap::new());
    }

    let Ok(about) = std::fs::metadata(file) else { return Rc::default() };
    let (changed, len) = (about.modified().ok(), about.len());
    let known = READ.with_borrow(|read| read.get(file).filter(|r| r.0 == changed && r.1 == len).map(|r| r.2.clone()));

    if let Some(mods) = known.filter(|_| changed.is_some()) {
        return mods;
    }

    let mods = std::fs::read_to_string(file).map(|text| mods_in(&text)).unwrap_or_default();
    READ.with_borrow_mut(|read| read.insert(file.to_path_buf(), (changed, len, mods.clone())));
    mods
}

pub fn same_file(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }

    if surely_others(Path::new(a), Path::new(b)) {
        return false;
    }

    place(Path::new(a)).is_some_and(|a| place(Path::new(b)) == Some(a))
}

/// What the system says about two files often shows that they aren't the same. A program asks about
/// each of its modules, and to find where both really are takes much longer.
#[cfg(unix)]
fn surely_others(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let number = |path: &Path| std::fs::metadata(path).ok().map(|about| (about.dev(), about.ino()));
    number(a) != number(b)
}

#[cfg(not(unix))]
fn surely_others(_: &Path, _: &Path) -> bool {
    false
}

/// Where a file really is, also if only its folder is there yet.
fn place(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok().or_else(|| {
        let parent = path.parent()?.canonicalize().ok()?;
        Some(parent.join(path.file_name()?))
    })
}

#[test]
fn a_main_file_is_read_again_when_it_changed() {
    let dir = std::env::temp_dir().join(format!("nozomi-main-file-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (main, order) = (dir.join("main.nz"), dir.join("order.nz"));
    std::fs::write(&order, "let cents = 5\n").unwrap();
    std::fs::write(&main, "print 1\n").unwrap();
    assert_eq!(main_file(&order), None);

    std::fs::write(&main, "mod Order\n\nprint Order.cents\n").unwrap();
    assert_eq!(main_file(&order), Some(main.clone()));
    assert_eq!(main_file(&main), None);

    // What an editor has open counts, saved or not.
    let open = |path: &Path, text: &str| [(path.to_path_buf(), text.to_string())].into_iter().collect();
    assert_eq!(main_file_with(&order, &open(&main, "print 1\n")), None);
    std::fs::remove_file(&main).unwrap();
    let new = dir.join("new.nz");
    assert_eq!(main_file_with(&order, &open(&new, "mod Order\n")), Some(new));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_file_is_the_same_by_each_of_its_paths() {
    let dir = std::env::temp_dir().join(format!("nozomi-same-file-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("order")).unwrap();
    std::fs::write(dir.join("main.nz"), "print 1\n").unwrap();
    std::fs::write(dir.join("order.nz"), "print 1\n").unwrap();
    std::os::unix::fs::symlink("main.nz", dir.join("link.nz")).unwrap();
    std::fs::hard_link(dir.join("main.nz"), dir.join("second.nz")).unwrap();
    let same = |a: &str, b: &str| {
        let [a, b] = [a, b].map(|name| dir.join(name).to_string_lossy().into_owned());
        assert_eq!(same_file(&a, &b), same_file(&b, &a));
        same_file(&a, &b)
    };
    assert!(same("main.nz", "order/../main.nz") && same("main.nz", "link.nz"));
    assert!(!same("main.nz", "order.nz") && !same("main.nz", "second.nz"));
    // Files that aren't there yet have a place too.
    assert!(same("new.nz", "order/../new.nz"));
    assert!(!same("new.nz", "main.nz") && !same("new.nz", "other.nz"));
    std::fs::remove_dir_all(&dir).unwrap();
}
