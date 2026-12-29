// ---- where nobody needs to know how many threads can go on, or nobody can know it

fn threads_start(_: usize) {}
fn threads_end(_: usize) {}
fn thread_goes_on() {}
fn thread_waits() {}
struct LoopRounds { at: &'static str, all: usize, threads: usize, left: usize }
fn rounds_left(_: usize, _: LoopRounds) {}
fn rounds_are_done(_: usize) {}
