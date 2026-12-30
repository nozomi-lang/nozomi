// ---- where no Rust crate can poll a task

#[derive(Default)]
struct Outside;
impl Outside {
    fn inside(_: &Task) -> Outside { Outside }
    fn way(&self) -> Way { Way }
    fn watch(&self, _: Instant) {}
    fn unwatch(&self) {}
    fn wake(&self) -> bool { false }
}
fn our_waker() -> &'static Waker { Waker::noop() }
impl<T> Fut<'_, T> {
    fn look_who_polls(&mut self, _: &Context) {}
}
struct Way;
impl Way {
    fn ring(&self) {}
}
#[derive(Default)]
struct Started;
impl Started {
    fn place(&self) -> usize { 0 }
    fn put(&self, _: usize, _: Rc<Task>) {}
    fn take(&self, _: usize) {}
}
fn watch_queue(_: &std::sync::Arc<std::os::fd::OwnedFd>) {}
