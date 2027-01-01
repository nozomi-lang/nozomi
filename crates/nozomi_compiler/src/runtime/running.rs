
// ---- `Process.start`: a program that runs next to the tasks. `std/process.nz` holds a
// pointer to its `Running`.

use std::process::Child;

struct Running {
    name: std::string::String,
    child: Child,
    /// Its other end closes when the program has ended.
    end: Rc<Socket>,
    has_ended: bool,
    /// What it prints, and its errors.
    output: [Pipe; 2],
    /// What it hasn't read yet, and how much of that is written already.
    input: Option<(Rc<Socket>, Vec<u8>, usize)>,
}
/// `file` is `None` after the end of it. The program has the bytes before `start` already.
struct Pipe { file: Option<Rc<Socket>>, bytes: Vec<u8>, start: usize }

impl Drop for Running {
    fn drop(&mut self) {
        // Both do nothing if `wait` or `kill` has seen the end.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Running {
    fn start(name: &str, mut command: std::process::Command, input: &str) -> io::Result<Running> {
        let mut child = command.spawn()?;

        match Running::watch(&mut child, input) {
            Ok((end, output, input)) => Ok(Running { name: name.into(), child, end, has_ended: false, output, input }),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }
    #[allow(clippy::type_complexity)]
    fn watch(child: &mut Child, input: &str) -> io::Result<(Rc<Socket>, [Pipe; 2], Option<(Rc<Socket>, Vec<u8>, usize)>)> {
        let pipe = |file: OwnedFd| Ok::<_, io::Error>(Pipe { file: Some(Socket::of_pipe(file, READ)?), bytes: Vec::new(), start: 0 });
        let (stdout, stderr) = (child.stdout.take().expect("it has a pipe"), child.stderr.take().expect("it has a pipe"));
        let output = [pipe(stdout.into())?, pipe(stderr.into())?];
        let input = match child.stdin.take() {
            Some(file) => Some((Socket::of_pipe(file.into(), WRITE)?, input.as_bytes().to_vec(), 0)),
            None => None,
        };

        let (here, there) = UnixStream::pair()?;
        here.set_nonblocking(true)?;
        let end = Socket::new(here.into(), None, false)?;
        let program = child.id();
        std::thread::Builder::new().spawn(move || {
            wait_for_end(program);
            drop(there);
        })?;
        Ok((end, output, input))
    }
    /// Goes on with what there is to read and to write. A part of it at a time, because a
    /// program can print without end.
    fn go_on(&mut self) -> io::Result<()> {
        if !self.has_ended && self.end.ends[READ].is_ready.get() {
            self.has_ended = true;
            // All that it printed is there now, even if no event has said so yet.
            self.output.iter().filter_map(|pipe| pipe.file.as_ref()).for_each(|file| file.ends[READ].is_ready.set(true));
        }

        self.output.iter_mut().for_each(Pipe::read);

        let Some((file, bytes, written)) = &mut self.input else { return Ok(()) };

        while *written < bytes.len() && file.ends[WRITE].is_ready.get() {
            let rest = &bytes[*written..];

            match checked_size(unsafe { write_file(file.file.as_raw_fd(), rest.as_ptr(), rest.len()) }) {
                Ok(count) => *written += count,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => file.is_full()?,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                // It is fine if the program doesn't read all of it.
                Err(_) => *written = bytes.len(),
            }
        }

        if *written == bytes.len() || self.has_ended {
            self.input = None;
        }

        Ok(())
    }
    /// Has it ended, and is nothing left to read? A program that it started may still have
    /// the pipes, and nobody waits for that one.
    fn is_done(&self) -> bool { self.has_ended && !self.output.iter().any(Pipe::is_ready) }
    /// Waits until there is something to do, or until something stops this task.
    async fn next(&self, limits: &Limits) -> Result<(), Problem> {
        let has_waited = breathe().await;
        stopped(limits.stopped_before_trying(has_waited).unwrap_or(DONE))?;
        let output = self.output.iter().filter_map(|pipe| pipe.file.as_ref()).map(|file| &file.ends[READ]);
        let input = self.input.iter().map(|(file, ..)| &file.ends[WRITE]);
        let end = (!self.has_ended).then_some(&self.end.ends[READ]);
        ready(&output.chain(input).chain(end).collect::<Vec<_>>()).await
    }
    async fn read_line(&mut self, line: &mut String) -> Result<bool, Problem> {
        let limits = HERE.with(|h| h.limits.borrow().clone());
        let mut searched = 0;

        loop {
            let is_over = self.output[0].file.is_none() || self.is_done();
            let bytes = self.output[0].left();
            let end = bytes[searched..].iter().position(|b| *b == b'\n').map(|i| searched + i + 1);

            if let Some(size) = end.or((is_over && !bytes.is_empty()).then_some(bytes.len())) {
                let found = self.text(bytes[..size].to_vec());
                self.output[0].start += size;
                *line = without_end(&found?).to_string().into();
                return Ok(true);
            }

            if is_over {
                return Ok(false);
            }

            searched = bytes.len();
            self.next(&limits).await?;
            self.go_on()?;
        }
    }
    async fn wait(&mut self, out: &mut String, errors: &mut String) -> Result<(Option<i32>, Option<i32>), Problem> {
        let limits = HERE.with(|h| h.limits.borrow().clone());

        while !self.is_done() {
            self.next(&limits).await?;
            self.go_on()?;
        }

        let status = self.child.wait()?;
        let [printed, failed] = [0, 1].map(|i| self.output[i].take());
        (*out, *errors) = (self.text(printed)?.into(), self.text(failed)?.into());
        Ok((status.code(), std::os::unix::process::ExitStatusExt::signal(&status)))
    }
    async fn kill(&mut self) -> Result<(), Problem> {
        if !self.end.ends[READ].is_ready.get() {
            self.child.kill()?;
        }

        self.end.ready(READ).await
    }
    fn text(&self, bytes: Vec<u8>) -> Result<std::string::String, Problem> {
        let why = |_| Problem(7, format!("`{}` printed something that isn't valid UTF-8", self.name));
        std::string::String::from_utf8(bytes).map_err(why)
    }
}

impl Pipe {
    fn is_ready(&self) -> bool { self.file.as_ref().is_some_and(|file| file.ends[READ].is_ready.get()) }
    fn left(&self) -> &[u8] { &self.bytes[self.start..] }
    fn take(&mut self) -> Vec<u8> {
        let left = self.left().to_vec();
        (self.bytes, self.start) = (Vec::new(), 0);
        left
    }
    fn read(&mut self) {
        const PART: usize = 1 << 16;
        let Some(file) = self.file.as_ref().filter(|file| file.ends[READ].is_ready.get()) else { return };
        self.bytes.drain(..std::mem::take(&mut self.start));
        self.bytes.reserve(PART);
        // SAFETY: there is room for this many bytes, and the system fills as many as it says.
        let count = checked_size(unsafe { read_file(file.file.as_raw_fd(), self.bytes.as_mut_ptr().add(self.bytes.len()), PART) });

        match count {
            Ok(0) => self.file = None,
            Ok(count) => unsafe { self.bytes.set_len(self.bytes.len() + count) },
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => file.is_empty(READ),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => self.file = None,
        }
    }
}

impl Socket {
    /// One end of a pipe, to read from it or to write into it.
    fn of_pipe(file: OwnedFd, side: usize) -> io::Result<Rc<Socket>> {
        const GET: i32 = 3;
        const SET: i32 = 4;
        const DOES_NOT_BLOCK: i32 = if cfg!(target_os = "macos") { 0x4 } else { 0x800 };
        let flags = checked(unsafe { fcntl(file.as_raw_fd(), GET) })?;
        checked(unsafe { fcntl(file.as_raw_fd(), SET, flags | DOES_NOT_BLOCK) })?;
        Socket::watched(file, true, true, None, true, &[side])
    }
}

fn checked_size(count: isize) -> io::Result<usize> { if count == -1 { Err(io::Error::last_os_error()) } else { Ok(count as usize) } }

/// The program stays there after its end, until its `Running` has asked how it ended. So its
/// number can't belong to another program when `kill` uses it.
fn wait_for_end(program: u32) {
    const ONE_PROGRAM: i32 = 1;
    const ENDED: i32 = 0x4;
    const LEAVE_IT: i32 = if cfg!(target_os = "macos") { 0x20 } else { 0x100_0000 };
    let mut about = [0u64; 32];

    while checked(unsafe { waitid(ONE_PROGRAM, program, about.as_mut_ptr().cast(), ENDED | LEAVE_IT) })
        .is_err_and(|e| e.kind() == io::ErrorKind::Interrupted)
    {}
}

unsafe extern "C" {
    #[link_name = "write"]
    fn write_file(file: i32, from: *const u8, size: usize) -> isize;
    fn waitid(kind: i32, id: u32, about: *mut u8, options: i32) -> i32;
}

/// `std/process.nz` has the only pointer to it, and lends it to one call at a time.
fn running<'a>(at: *mut u8) -> &'a mut Running { unsafe { &mut *at.cast() } }
pub fn running_start(
    program: Str<'_>,
    args: List<'_, String>,
    dir: Str<'_>,
    vars: List<'_, (String, String)>,
    input: Str<'_>,
) -> Result<*mut u8, Error> {
    flush();
    let vars = vars.iter().map(|(name, value)| (&**name, &**value));
    let command = system::command(program.0, args.iter().map(|arg| &**arg), dir.0, vars, !input.is_empty());
    let start = |command| Running::start(program.0, command, input.0).map_err(|e| system::cannot_run(program.0, e));
    known(command.and_then(start), |running| Box::into_raw(Box::new(running)).cast())
}
const OVER: u8 = 0;
const LINE: u8 = 1;
const PROBLEM_THERE: u8 = 2;
pub async fn running_read_line(at: *mut u8, line: &mut String) -> u8 {
    or_problem(running(at).read_line(line).await.map(|is_line| if is_line { LINE } else { OVER }), PROBLEM_THERE)
}
pub async fn running_wait(at: *mut u8, out: &mut String, errors: &mut String) -> (Option<i32>, Option<i32>) {
    or_problem(running(at).wait(out, errors).await, (None, None))
}
pub async fn running_kill(at: *mut u8) -> bool { or_problem(running(at).kill().await.map(|()| true), false) }
pub fn running_close(at: *mut u8) { drop(unsafe { Box::<Running>::from_raw(at.cast()) }) }
