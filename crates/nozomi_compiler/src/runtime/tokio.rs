// ---- Rust crates that are built on Tokio
//
// Their sockets, times and tasks are Tokio's, which looks after them on threads of its own.
// Their futures run in the task that awaits them.

pub fn run_beside_tokio<T>(main: impl Future<Output = T>) -> T {
    static TOKIO: std::sync::LazyLock<::nozomi_tokio::runtime::Runtime> = std::sync::LazyLock::new(|| {
        let tokio = ::nozomi_tokio::runtime::Builder::new_multi_thread().enable_all().build();
        tokio.expect("the system gives no more threads")
    });
    let _entered = TOKIO.enter();
    run(main)
}
