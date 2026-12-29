// ---- where no Rust crate can poll a task

#[derive(Default)]
struct Outside;
impl Outside {
    fn wake(&self) -> bool { false }
}
fn our_waker() -> &'static Waker { Waker::noop() }
impl<T> Fut<'_, T> {
    fn look_who_polls(&mut self, _: &Context) {}
}
#[derive(Default)]
struct Started;
impl Started {
    fn place(&self) -> usize { 0 }
    fn put(&self, _: usize, _: Rc<Task>) {}
    fn take(&self, _: usize) {}
}
