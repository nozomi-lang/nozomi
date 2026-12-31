//! A person at a terminal, for the tests of what a command shows only there.

use std::fs::File;
use std::os::fd::FromRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Mutex;

/// Both ends of a new terminal: the person's, and the program's.
pub fn terminal() -> (File, File) {
    extern "C" {
        fn posix_openpt(flags: i32) -> i32;
        fn grantpt(file: i32) -> i32;
        fn unlockpt(file: i32) -> i32;
        fn ptsname(file: i32) -> *const std::ffi::c_char;
    }
    // `ptsname` gives the same memory to every thread.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    const READ_AND_WRITE: i32 = 2;
    // Otherwise it can become the terminal of the tests themselves, and stay open with them.
    const NOT_OURS: i32 = if cfg!(target_os = "macos") { 0x20000 } else { 0o400 };

    // SAFETY: the file is open until `File` closes it, and the name is copied
    // before another thread can ask for one.
    let (person, name) = unsafe {
        let file = posix_openpt(READ_AND_WRITE | NOT_OURS);
        assert!(file >= 0 && grantpt(file) == 0 && unlockpt(file) == 0, "{}", std::io::Error::last_os_error());
        (File::from_raw_fd(file), std::ffi::CStr::from_ptr(ptsname(file)).to_str().unwrap().to_string())
    };

    // `try_clone` makes one that the programs of other tests don't get, which
    // would keep it open.
    let person = person.try_clone().unwrap();
    (person, File::options().read(true).write(true).custom_flags(NOT_OURS).open(name).unwrap())
}
