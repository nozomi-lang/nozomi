// ---- The end of a program with Rust crates, which can come from one of them

unsafe extern "C" {
    fn atexit(run: extern "C" fn()) -> std::ffi::c_int;
}
/// The system calls it at the end, also if a crate ends the program.
extern "C" fn write_the_rest() {
    // Another thread may be printing, for a moment. If this one ends the program because it
    // can't write, it is locked for ever.
    let out = (0..20).find_map(|_| {
        OUT.try_lock().ok().or_else(|| {
            std::thread::sleep(std::time::Duration::from_millis(1));
            None
        })
    });

    if let Some(out) = out {
        let _ = write_parts(&mut [std::io::IoSlice::new(&out.text)]).and_then(|_| std::io::stdout().flush());
    }
}
pub fn on_thread_with_crates(run: impl FnOnce() + Send + 'static) {
    on_main_thread(|| on_rust_thread(run))
}
/// The thread that the system starts. In some systems a window works only there.
pub fn on_main_thread(run: impl FnOnce()) {
    // SAFETY: the function is there until the end, and can't panic.
    unsafe { atexit(write_the_rest) };
    run()
}
