//! What Nozomi keeps on the disk without being asked, so that the next command is faster. It
//! has a limit in bytes, and what nobody used for the longest time goes first.

use crate::rust_crates::cache;
use std::cell::{Cell, RefCell};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, SystemTime};

/// All that is outside the folders of projects may take so many bytes together, and so may
/// the last builds of one project.
pub const MOST_BYTES: u64 = 1_000_000_000;
/// What stays for one test from one run to the next.
const MOST_BYTES_OF_TEST: u64 = 500_000_000;
/// What is newer always stays: another command may need it now.
const NEW: Duration = Duration::from_secs(60);
/// The folders in the cache of this computer with a thing in each folder or file of theirs.
/// Another folder is a thing itself.
const GROUPS: [&str; 8] = ["changes", "constants", "lines", "packages", "programs", "runtimes", "std", "work"];

/// A folder with things that can be made or fetched again. One of them that is in use has a locked
/// file `lock` in it.
pub struct Store {
    pub folder: PathBuf,
    most: u64,
}

/// A file that this command has locked. A process that another thread starts has a copy of
/// each open file for a moment, so closing the file would not always unlock it at once.
pub struct Locked(File);

impl Locked {
    /// Waits for others that have it.
    fn wait(file: File) -> Option<Locked> {
        file.lock().ok()?;
        Some(Locked(file))
    }
    /// `None` if someone else has it.
    pub fn now(file: File) -> Option<Locked> {
        file.try_lock().ok()?;
        Some(Locked(file))
    }
    /// Of a file that is locked already.
    pub fn held(file: File) -> Locked {
        Locked(file)
    }
    pub fn use_now(&self) {
        let _ = self.0.set_modified(SystemTime::now());
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Store {
    pub fn new(folder: PathBuf) -> Store {
        Store { folder, most: MOST_BYTES }
    }
    /// The cache of this computer.
    pub fn shared() -> Store {
        Store::new(cache())
    }

    /// While it is held, nobody else adds or removes a thing.
    pub fn lock(&self) -> Option<Locked> {
        fs::create_dir_all(&self.folder).ok()?;
        Locked::wait(File::create(self.folder.join("lock")).ok()?)
    }

    /// Removes the oldest if all of it is too much now.
    pub fn tidy(&self) {
        if let Some(_one_at_a_time) = self.lock() {
            self.make_room(0, Path::new(""));
        }
    }

    /// The same after each build. It looks at every file, and what is newer than a minute stays, so
    /// once a minute is enough.
    pub fn tidy_sometimes(&self) {
        let last = self.folder.join("tidied");
        let is_new = last.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < NEW));

        if !is_new && File::create(last).is_ok() {
            self.tidy();
        }
    }

    /// Removes the oldest until there is space for so many bytes, and says whether there is.
    /// What `own` has doesn't count. Hold the lock for this.
    pub fn make_room(&self, bytes: u64, own: &Path) -> bool {
        self.remove_oldest(self.measured(own), bytes)
    }

    fn measured(&self, own: &Path) -> Vec<Measured> {
        let things = self.things().into_iter().filter(|t| t != own);
        things.map(|t| (used_at(&t), bytes_in(&t), t)).collect()
    }

    fn remove_oldest(&self, mut things: Vec<Measured>, bytes: u64) -> bool {
        things.sort();
        let folder = self.folder.join("packages");
        let is_package = |thing: &Path| thing.starts_with(&folder);
        let mut all = bytes + things.iter().map(|t| t.1).sum::<u64>();
        let mut packages: u64 = things.iter().filter(|t| is_package(&t.2)).map(|t| t.1).sum();

        for (_, size, thing) in things {
            // Only the network has a package, so it makes no room for what can be made again here.
            let is_package = is_package(&thing);
            let sum = if is_package { packages } else { all };
            let is_wanted = sum <= self.most && !is_left_over(&thing);
            // Someone may have used it since it was measured.
            let is_new = used_at(&thing).and_then(|at| at.elapsed().ok()).is_none_or(|age| age < NEW);

            if !is_wanted && !is_new && is_free(&thing) && remove(&thing).is_ok() {
                all -= size;
                packages -= if is_package { size } else { 0 };
            }
        }

        all <= self.most
    }

    fn things(&self) -> Vec<PathBuf> {
        let is_group = |f: &Path| GROUPS.iter().any(|g| f.file_name().is_some_and(|name| name == *g));
        let folders = files_in(&self.folder).into_iter().filter(|f| f.is_dir());
        let things = folders.flat_map(|f| if is_group(&f) { files_in(&f) } else { vec![f] });
        // The crates of all projects have a limit of their own.
        things.filter(|f| !f.ends_with("lock") && *f != self.folder.join("crates")).collect()
    }
}

/// When it was used, its bytes, and where it is.
type Measured = (Option<SystemTime>, u64, PathBuf);

/// Notes that a thing is used now.
pub fn use_now(thing: &Path) -> bool {
    let is_there = File::open(thing).and_then(|file| file.set_modified(SystemTime::now()));
    is_there.is_ok()
}

/// A name that no other command and no other thread has.
pub fn own_name(of: &str) -> String {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    format!("{of}-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
}

/// The folder in which one command works. It is gone when this is dropped, or if the command
/// was stopped, after the next one.
pub struct Work {
    pub folder: PathBuf,
    /// `None` outside the cache of this computer.
    lock: Option<Locked>,
}

impl Work {
    pub fn new(command: &str) -> Work {
        Work::within(&Store::shared(), command).unwrap_or_else(|| {
            // Nobody may write in the cache.
            let folder = std::env::temp_dir().join(format!("nozomi-{}", own_name(command)));
            _ = fs::create_dir_all(&folder);
            Work { folder, lock: None }
        })
    }

    fn within(store: &Store, command: &str) -> Option<Work> {
        let folder = std::path::absolute(store.folder.join("work")).ok()?;
        let _one_at_a_time = store.lock()?;
        files_in(&folder).iter().filter(|f| is_free(f)).for_each(|f| _ = remove(f));

        let folder = folder.join(own_name(command));
        fs::create_dir_all(&folder).ok()?;
        let lock = Locked::now(File::create(folder.join("lock")).ok()?)?;
        Some(Work { folder, lock: Some(lock) })
    }
}

/// A folder that stays when the command ends, and that nobody removes until this is dropped.
pub struct Held {
    pub folder: PathBuf,
    lock: Option<Locked>,
}

impl Held {
    /// Empties the folder first. `None` if another command has it. Hold the lock of the store.
    pub fn empty(folder: PathBuf) -> Option<Held> {
        if !is_free(&folder) {
            return None;
        }

        _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).ok()?;
        let lock = Locked::now(File::create(folder.join("lock")).ok()?)?;
        Some(Held { folder, lock: Some(lock) })
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // Windows removes no open file. From now on, the folder says itself when it was used.
        self.lock = None;
        _ = fs::remove_file(self.folder.join("lock"));
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        // Windows removes no open file.
        self.lock = None;
        let _ = fs::remove_dir_all(&self.folder);
    }
}

thread_local!(static FOLDERS: RefCell<Vec<Work>> = const { RefCell::new(Vec::new()) });

/// An empty folder for the test that runs on this thread. It is gone when the test ends, also
/// if it fails, and after a test run that was stopped, the next one removes it. One that
/// `side_by_side` needs for one of many is gone after that one.
pub fn for_test(name: &str) -> PathBuf {
    static COUNT: AtomicUsize = AtomicUsize::new(0);

    let store = Store::new(std::env::temp_dir().join("nozomi-tests"));
    let number = COUNT.fetch_add(1, Ordering::Relaxed);
    let work = Work::within(&store, &number.to_string()).expect("cannot make a folder for the test");
    // Not beside the lock, which may have the same name.
    let folder = work.folder.join("test").join(name);
    fs::create_dir_all(&folder).unwrap();
    FOLDERS.with_borrow_mut(|all| all.push(work));
    folder.canonicalize().unwrap()
}

/// The same for a test that needs crates of others: what Cargo built for it stays in `target`,
/// where Cargo sees itself what another `rustc` or another flag changes. A test for what happens
/// without that takes `for_test`.
pub fn kept_for_test(name: &str) -> PathBuf {
    let test = std::env::current_exe().unwrap();
    let target = test.ancestors().find(|folder| is_from_cargo(folder)).expect("the test isn't in a `target` of Cargo");
    kept_within(&target.join("tests"), name, MOST_BYTES_OF_TEST)
}

fn kept_within(all: &Path, name: &str, most: u64) -> PathBuf {
    thread_local!(static LOCKS: RefCell<Vec<Locked>> = const { RefCell::new(Vec::new()) });
    let folder = all.join(name);
    fs::create_dir_all(&folder).unwrap();

    let Some(lock) = Locked::now(File::create(all.join(format!("{name}.lock"))).unwrap()) else {
        return for_test(name);
    };

    if bytes_in(&folder) > most {
        fs::remove_dir_all(&folder).unwrap();
        fs::create_dir(&folder).unwrap();
    } else {
        keep_what_cargo_built(&folder);
    }

    LOCKS.with_borrow_mut(|all| all.push(lock));
    folder.canonicalize().unwrap()
}

/// Says whether there is something.
fn keep_what_cargo_built(folder: &Path) -> bool {
    let mut is_needed = false;

    for thing in files_in(folder) {
        let is_folder = thing.is_dir() && !thing.is_symlink();

        if is_folder && (is_from_cargo(&thing) || keep_what_cargo_built(&thing)) {
            is_needed = true;
        } else if is_folder {
            fs::remove_dir(thing).unwrap();
        } else {
            fs::remove_file(thing).unwrap();
        }
    }

    is_needed
}

/// Cargo marks each `target` that it makes.
fn is_from_cargo(folder: &Path) -> bool {
    folder.join("CACHEDIR.TAG").exists()
}

/// Does this with each of them for a test, some at the same time, and gives the results in the same
/// order. One that fails doesn't stop the others.
pub fn side_by_side<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    // Its threads could wait for the place that this one has.
    if Place::is_taken_here() {
        return all.iter().map(work).collect();
    }

    let next = AtomicUsize::new(0);
    let some = || {
        let mut done = Vec::new();

        loop {
            let number = next.fetch_add(1, Ordering::Relaxed);
            let Some(one) = all.get(number) else { return done };
            let _place = Place::take();
            let folders = FOLDERS.with_borrow(Vec::len);
            done.push((number, catch_unwind(AssertUnwindSafe(|| work(one)))));
            // Each has an open file, and Linux gives a program 1,024 of them.
            drop(FOLDERS.with_borrow_mut(|all| all.split_off(folders)));
        }
    };

    let mut done: Vec<_> = std::thread::scope(|threads| {
        let started: Vec<_> = (0..Place::count().min(all.len())).map(|_| threads.spawn(some)).collect();
        started.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });
    done.sort_by_key(|(number, _)| *number);
    done.into_iter().map(|(_, result)| result.unwrap_or_else(|why| resume_unwind(why))).collect()
}

/// All tests of a process share so many places, so that they don't start more programs together
/// than the computer can run.
struct Place;

static TAKEN: Mutex<usize> = Mutex::new(0);
static ONE_IS_FREE: Condvar = Condvar::new();
thread_local!(static HAS_PLACE: Cell<bool> = const { Cell::new(false) });

impl Place {
    fn count() -> usize {
        std::thread::available_parallelism().map_or(4, |n| n.get())
    }
    fn is_taken_here() -> bool {
        HAS_PLACE.get()
    }
    fn take() -> Place {
        let taken = TAKEN.lock().unwrap();
        *ONE_IS_FREE.wait_while(taken, |taken| *taken >= Place::count()).unwrap() += 1;
        HAS_PLACE.set(true);
        Place
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        HAS_PLACE.set(false);
        *TAKEN.lock().unwrap() -= 1;
        ONE_IS_FREE.notify_one();
    }
}

/// Longer than any program of the tests takes, also on a crowded computer.
pub const TEST_LIMIT: Duration = Duration::from_secs(600);

/// Run a program that this process just wrote, for a test: one that hangs is stopped.
pub fn run_new(command: &mut Command) -> io::Result<Output> {
    run_within(command, TEST_LIMIT)
}

/// The same with another limit.
pub fn run_within(command: &mut Command, limit: Duration) -> io::Result<Output> {
    let child = start_new(command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))?;
    let id = child.id();
    let (send, ended) = channel();
    std::thread::spawn(move || send.send(child.wait_with_output()));

    ended.recv_timeout(limit).unwrap_or_else(|_| {
        stop(id);
        let mut message = format!("it still ran after {limit:?}, so the test stopped it: {command:?}");

        // Something that the program started can still hold its output.
        if let Ok(Ok(out)) = ended.recv_timeout(Duration::from_secs(5)) {
            let printed = [out.stdout, out.stderr].concat();
            message += &format!("\nIt printed:\n{}", String::from_utf8_lossy(&printed));
        }

        Err(io::Error::new(ErrorKind::TimedOut, message))
    })
}

/// A process that another thread starts at that time has the file open for a moment too, and Linux
/// doesn't run a file that somebody can still write.
pub fn start_new(command: &mut Command) -> io::Result<Child> {
    for _ in 0..500 {
        match command.spawn() {
            Err(e) if e.kind() == ErrorKind::ExecutableFileBusy => std::thread::sleep(Duration::from_millis(10)),
            result => return result,
        }
    }

    command.spawn()
}

/// Stops a process, and then what it started, so that it can't go on with the next thing.
fn stop(id: u32) {
    let id = id.to_string();
    let started = Command::new("pgrep").args(["-P", &id]).output().map(|out| out.stdout).unwrap_or_default();
    _ = Command::new("kill").args(["-9", &id]).status();
    String::from_utf8_lossy(&started).lines().filter_map(|id| id.parse().ok()).for_each(stop);
}

/// When it was used for the last time.
fn used_at(thing: &Path) -> Option<SystemTime> {
    let time = |file: &Path| file.metadata().and_then(|m| m.modified()).ok();
    time(&thing.join("lock")).or_else(|| time(thing))
}

pub fn is_free(thing: &Path) -> bool {
    match File::open(thing.join("lock")) {
        Ok(lock) => Locked::now(lock).is_some(),
        // Without one, or in a file, nobody can hold it. Any other error says nothing about that.
        Err(e) => matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory),
    }
}

/// Was it made from a file that is gone? Then nobody will use it.
fn is_left_over(thing: &Path) -> bool {
    fs::read_to_string(thing.join("made-from")).is_ok_and(|file| !Path::new(&file).exists())
}

fn remove(thing: &Path) -> std::io::Result<()> {
    if thing.is_dir() {
        fs::remove_dir_all(thing)
    } else {
        fs::remove_file(thing)
    }
}

pub fn files_in(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path()).collect()
}

pub fn bytes_in(thing: &Path) -> u64 {
    match thing.symlink_metadata() {
        Ok(m) if m.is_dir() => files_in(thing).iter().map(|f| bytes_in(f)).sum(),
        Ok(m) => m.len() / names_of(&m),
        Err(_) => 0,
    }
}

/// `rustc` gives a file that didn't change one more name, and that takes no space.
#[cfg(unix)]
fn names_of(file: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(file).max(1)
}
#[cfg(not(unix))]
fn names_of(_: &fs::Metadata) -> u64 {
    1
}

/// The substring from `NOZOMI_ONLY`, if set and non-empty.
pub fn only_filter() -> Option<String> {
    std::env::var("NOZOMI_ONLY").ok().filter(|s| !s.is_empty())
}

/// Keep only the paths whose program name contains `NOZOMI_ONLY`, when set.
/// A multi-file program's name is the folder that holds its `main.nz`.
pub fn filter_only(paths: &mut Vec<PathBuf>) -> Option<String> {
    let only = only_filter()?;
    filter_paths(paths, &only);
    Some(only)
}

fn filter_paths(paths: &mut Vec<PathBuf>, only: &str) {
    let needle = only.strip_suffix(".nz").unwrap_or(only);
    paths.retain(|p| {
        let named = if p.ends_with("main.nz") { p.parent().unwrap_or(p) } else { p.as_path() };
        named.file_stem().is_some_and(|s| s.to_string_lossy().contains(needle))
    });
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn store(name: &str, most: u64) -> Store {
        Store { folder: for_test(name), most }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_hangs_is_stopped() {
        assert_eq!(run_new(Command::new("sh").args(["-c", "echo tea"])).unwrap().stdout, b"tea\n");

        // The shell waits for a process of its own, which holds the output too.
        let mut shell = Command::new("sh");
        shell.args(["-c", "echo tea; sleep 1000; echo more"]);
        let start = std::time::Instant::now();
        let error = run_within(&mut shell, Duration::from_secs(5)).unwrap_err().to_string();
        assert!(error.starts_with("it still ran after 5s, so the test stopped it: \"sh\""), "{error}");
        assert!(error.ends_with("It printed:\ntea\n"), "{error}");
        assert!(start.elapsed() < Duration::from_secs(500));
    }

    pub fn make_older(file: &Path, seconds: u64) {
        File::open(file).unwrap().set_modified(SystemTime::now() - Duration::from_secs(seconds)).unwrap();
    }

    /// Something of 1,000 bytes that was used so many seconds ago.
    fn add(store: &Store, thing: &str, seconds: u64) -> PathBuf {
        let thing = store.folder.join(thing);
        fs::create_dir_all(&thing).unwrap();
        fs::write(thing.join("a.o"), [0; 1000]).unwrap();
        make_older(&thing, seconds);
        thing
    }

    #[test]
    fn everything_has_one_limit_and_the_oldest_goes_first() {
        let store = &store("limit", 3000);
        let names = ["lines/a-1", "runtimes/b-2", "rustc-1.90.0", "std/0.1.0", "changes/c-3"];
        let things = [500, 900, 800, 600, 700].into_iter().zip(names).map(|(age, name)| add(store, name, age));
        let mut things: Vec<PathBuf> = things.collect();
        fs::create_dir_all(store.folder.join("programs")).unwrap();
        things.push(store.folder.join("programs/0a1b"));
        fs::write(&things[5], [0; 1000]).unwrap();
        make_older(&things[5], 1000);
        fs::write(store.folder.join("last-error.txt"), "backend\n").unwrap();

        store.tidy();
        let are_there = || things.iter().map(|t| t.exists()).collect::<Vec<_>>();
        assert_eq!(are_there(), [true, false, false, true, true, false]);
        assert!(store.folder.join("last-error.txt").exists());

        assert!(store.make_room(1500, &things[4]), "its own bytes don't count");
        assert_eq!(are_there(), [true, false, false, false, true, false]);
        assert!(!store.make_room(3001, &things[4]));
    }

    #[test]
    fn many_builds_tidy_once_a_minute() {
        let own = store("sometimes", 100);
        let first = add(&own, "lines/a", 900);
        own.tidy_sometimes();
        assert!(!first.exists());

        let second = add(&own, "lines/b", 900);
        own.tidy_sometimes();
        assert!(second.exists());
        make_older(&own.folder.join("tidied"), 61);
        own.tidy_sometimes();
        assert!(!second.exists());
    }

    #[test]
    fn what_someone_uses_stays() {
        let own = store("used", 100);
        let (new, busy, used) =
            (add(&own, "lines/new", 5), add(&own, "work/busy", 900), add(&own, "packages/used", 900));
        let lock = Locked::now(File::create(busy.join("lock")).unwrap()).unwrap();
        lock.0.set_modified(SystemTime::now() - Duration::from_secs(900)).unwrap();
        assert!(use_now(&used));
        own.tidy();
        assert_eq!([&new, &busy, &used].map(|t| t.exists()), [true, true, true]);
        drop(lock);
        own.tidy();
        assert_eq!([&new, &busy, &used].map(|t| t.exists()), [true, false, true]);
    }

    #[test]
    fn what_someone_uses_while_all_is_measured_stays() {
        let own = store("measured", 100);
        let things = ["lines/a", "lines/b"].map(|name| add(&own, name, 900));
        let measured = own.measured(Path::new(""));
        assert!(use_now(&things[0]));
        assert!(!own.remove_oldest(measured, 0));
        assert_eq!(things.map(|t| t.exists()), [true, false]);
    }

    /// Without the network nobody can get it again.
    #[test]
    fn a_package_goes_only_if_the_packages_are_too_much() {
        let store = &store("packages", 1500);
        let first = add(store, "packages/a", 9000);
        let built = ["lines/a", "programs/b"].map(|name| add(store, name, 900));
        store.tidy();
        assert!(first.exists());
        assert_eq!(built.map(|t| t.exists()), [false, false]);

        let second = add(store, "packages/b", 800);
        store.tidy();
        assert_eq!([first, second].map(|t| t.exists()), [false, true]);
    }

    /// Such as when too many files are open. Nobody knows then whether someone uses the folder.
    #[cfg(unix)]
    #[test]
    fn a_lock_that_cannot_be_opened_is_not_free() {
        let own = store("locks", 0);
        let (busy, folder, file) = (add(&own, "work/busy", 1), add(&own, "work/a", 1), own.folder.join("programs/b"));
        std::os::unix::fs::symlink("lock", busy.join("lock")).unwrap();
        fs::create_dir_all(own.folder.join("programs")).unwrap();
        fs::write(&file, "tea").unwrap();
        assert_eq!([&busy, &folder, &file].map(|t| is_free(t)), [false, true, true]);
        drop(Work::within(&own, "run"));
        assert_eq!([&busy, &folder].map(|t| t.exists()), [true, false]);
    }

    #[test]
    fn the_folder_of_a_test_goes_away_when_it_fails() {
        let test = std::thread::spawn(|| {
            let folder = for_test("fails");
            fs::write(folder.join("a"), "").unwrap();
            std::panic::resume_unwind(Box::new(folder));
        });
        let folder = test.join().unwrap_err().downcast::<PathBuf>().unwrap();
        assert!(folder.ends_with("test/fails") && !folder.ancestors().nth(2).unwrap().exists());
    }

    /// What Cargo built in the folder of a test stays for the next run, and nothing else does.
    #[test]
    fn a_kept_folder_has_only_what_cargo_built() {
        let all = for_test("kept");
        let run = |most| std::thread::scope(|run| run.spawn(|| kept_within(&all, "tea", most)).join().unwrap());
        let folder = run(MOST_BYTES);
        let add = |file: &str| {
            fs::create_dir_all(folder.join(file).parent().unwrap()).unwrap();
            fs::write(folder.join(file), "tea").unwrap();
        };
        let crates = ["target/nozomi/target/CACHEDIR.TAG", "target/nozomi/target/release/deps/libtea.rlib"];
        let others = ["tea.nz", "target/release/tea", "target/nozomi/changes/a", "src/tea/main.nz"];
        crates.iter().chain(&others).for_each(|file| add(file));

        assert_eq!(run(MOST_BYTES), folder);
        assert!(crates.iter().all(|file| folder.join(file).exists()));
        assert_eq!(files_in(&folder), [folder.join("target")]);
        assert_eq!(files_in(&folder.join("target")), [folder.join("target/nozomi")]);
        assert_eq!(files_in(&folder.join("target/nozomi")), [folder.join("target/nozomi/target")]);

        // Now it is too large.
        assert_eq!(run(5), folder);
        assert_eq!(files_in(&folder), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_kept_folder_is_for_one_run_at_a_time() {
        let all = for_test("kept-once");
        let first = kept_within(&all, "tea", 5);
        fs::write(first.join("tea.nz"), "too large").unwrap();
        // It isn't even emptied for the second.
        let second = kept_within(&all, "tea", 5);
        assert!(first != second && files_in(&second).is_empty() && first.join("tea.nz").exists());
        let other = kept_within(&all, "coffee", 5);
        assert!(other.starts_with(all.canonicalize().unwrap()));
    }

    /// `copy` is what a process has that another thread starts just now.
    #[test]
    fn a_lock_ends_when_it_is_dropped() {
        let own = store("lock", MOST_BYTES);
        let thing = add(&own, "work/a", 1);
        let lock = Locked::now(File::create(thing.join("lock")).unwrap()).unwrap();
        let copy = lock.0.try_clone().unwrap();
        assert!(!is_free(&thing));
        drop(lock);
        assert!(is_free(&thing));
        drop(copy);
    }

    #[test]
    fn what_a_stopped_command_left_is_removed() {
        let own = store("work", MOST_BYTES);
        let left = add(&own, "work/build-1", 1);
        let first = Work::within(&own, "run").unwrap();
        assert!(!left.exists() && first.folder.exists());
        // Another thread can do the same.
        let second = Work::within(&own, "run").unwrap();
        assert!(first.folder.exists() && second.folder.exists() && first.folder != second.folder);
        let folder = first.folder.clone();
        drop(first);
        assert!(!folder.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_with_two_names_counts_once() {
        let own = store("names", MOST_BYTES);
        let folder = add(&own, "lines/a", 1);
        fs::hard_link(folder.join("a.o"), folder.join("b.o")).unwrap();
        assert_eq!(bytes_in(&folder), 1000);
    }

    #[test]
    fn many_side_by_side_keep_their_order_and_the_limit() {
        let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let numbers: Vec<usize> = (0..200).collect();
        let work = |n: &usize| {
            most.fetch_max(now.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(1));
            // One in another waits for nobody.
            let doubled = side_by_side(&[*n, *n], |n| *n).iter().sum::<usize>();
            now.fetch_sub(1, Ordering::Relaxed);
            doubled
        };
        let doubled: Vec<usize> = numbers.iter().map(|n| n * 2).collect();
        std::thread::scope(|threads| {
            (0..3).for_each(|_| _ = threads.spawn(|| assert_eq!(side_by_side(&numbers, work), doubled)));
        });
        assert!(most.into_inner() <= Place::count());
    }

    #[test]
    fn one_that_fails_says_so_and_the_others_still_run() {
        let ran = AtomicUsize::new(0);
        let work = |n: &usize| {
            ran.fetch_add(1, Ordering::Relaxed);
            assert!(*n != 3, "it was {n}");
        };
        let why = catch_unwind(AssertUnwindSafe(|| side_by_side(&[1, 2, 3, 4, 5], work))).unwrap_err();
        assert_eq!(why.downcast_ref::<String>().unwrap(), "it was 3");
        assert_eq!(ran.into_inner(), 5);
        // Its place is free again.
        assert_eq!(side_by_side(&[1; 100], |n| *n).len(), 100);

        let stays = for_test("stays");
        let folders = side_by_side(&[1; 40], |_| for_test("one-of-many"));
        assert!(stays.exists() && folders.iter().all(|folder| !folder.exists()));
    }

    #[test]
    fn nozomi_only_filters_by_program_name() {
        let all = || {
            vec![
                PathBuf::from("tests/programs/string_pop.nz"),
                PathBuf::from("tests/programs/hello.nz"),
                PathBuf::from("tests/modules/shop/main.nz"),
            ]
        };
        let mut by_stem = all();
        filter_paths(&mut by_stem, "string_pop");
        assert_eq!(by_stem, [PathBuf::from("tests/programs/string_pop.nz")]);

        let mut with_ext = all();
        filter_paths(&mut with_ext, "hello.nz");
        assert_eq!(with_ext, [PathBuf::from("tests/programs/hello.nz")]);

        let mut module = all();
        filter_paths(&mut module, "shop");
        assert_eq!(module, [PathBuf::from("tests/modules/shop/main.nz")]);

        let mut none = all();
        filter_paths(&mut none, "does_not_exist");
        assert!(none.is_empty());
    }
}
