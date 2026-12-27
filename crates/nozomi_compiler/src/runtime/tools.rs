
// ---- `Fs`, `Path`, `Env` and `Process`: `system.rs`, with the types of a
// program.

fn known<T, U>(answer: Result<T, std::string::String>, as_ours: impl Fn(T) -> U) -> Result<U, Error> {
    answer.map(as_ours).map_err(|why| Error(why.into()))
}

pub fn fs_read(path: &String) -> Result<String, Error> { known(system::read(path), String::from) }
pub fn fs_write(path: &String, text: &String) -> Result<(), Error> { known(system::write(path, text), |x| x) }
pub fn fs_read_bytes(path: &String) -> Result<Vector<u8>, Error> { known(system::read_bytes(path), vector_from) }
pub fn fs_write_bytes(path: &String, bytes: &Vector<u8>) -> Result<(), Error> { known(system::write_bytes(path, bytes), |x| x) }
pub fn fs_append(path: &String, text: &String) -> Result<(), Error> { known(system::append(path, text), |x| x) }
pub fn fs_append_bytes(path: &String, bytes: &Vector<u8>) -> Result<(), Error> { known(system::append_bytes(path, bytes), |x| x) }
pub fn fs_create(path: &String) -> Result<*mut u8, Error> { known(system::create(path), |file| Box::into_raw(Box::new(file)).cast()) }
/// As for `opened`, the only pointer to it is in `std/fs.nz`.
fn created<'a>(file: *mut u8) -> &'a mut system::Writer { unsafe { &mut *file.cast() } }
pub fn fs_write_part(file: *mut u8, text: &String) -> Result<(), Error> { known(created(file).write(text.as_bytes()), |x| x) }
pub fn fs_write_byte_part(file: *mut u8, bytes: &Vector<u8>) -> Result<(), Error> { known(created(file).write(bytes), |x| x) }
pub fn fs_flush(file: *mut u8) -> Result<(), Error> { known(created(file).flush(), |x| x) }
pub fn fs_finish(file: *mut u8) { drop(unsafe { Box::<system::Writer>::from_raw(file.cast()) }) }
pub fn fs_open(path: &String) -> Result<*mut u8, Error> { known(system::open(path), |file| Box::into_raw(Box::new(file)).cast()) }
/// `std/fs.nz` has the only pointer to it, and closes it last.
fn opened<'a>(file: *mut u8) -> &'a mut system::Open { unsafe { &mut *file.cast() } }
pub fn fs_read_part(file: *mut u8, text: &mut String) -> Result<(), Error> {
    let mut part = rust_text(std::mem::take(text));
    let done = opened(file).read(&mut part);
    *text = part.into();
    known(done, |x| x)
}
pub fn fs_read_byte_part(file: *mut u8, bytes: &mut Vector<u8>) -> Result<(), Error> {
    let mut part = rust_vec(std::mem::take(bytes));
    let done = opened(file).read_bytes(&mut part);
    *bytes = vector_from(part);
    known(done, |x| x)
}
pub fn fs_close(file: *mut u8) { drop(unsafe { Box::<system::Open>::from_raw(file.cast()) }) }
pub fn fs_kind(path: &String) -> u8 { system::kind(path) }
pub fn fs_metadata(path: &String) -> Result<(u64, u8, bool, i64), Error> { known(system::metadata(path), |x| x) }
pub fn fs_read_dir(path: &String) -> Result<Vector<(String, u8)>, Error> {
    known(system::read_dir(path), |all| all.into_iter().map(|(name, kind)| (name.into(), kind)).collect())
}
pub fn fs_mkdir_all(path: &String) -> Result<(), Error> { known(system::mkdir_all(path), |x| x) }
pub fn fs_remove(path: &String) -> Result<(), Error> { known(system::remove(path), |x| x) }
pub fn fs_remove_all(path: &String) -> Result<(), Error> { known(system::remove_all(path), |x| x) }
pub fn fs_rename(from: &String, to: &String) -> Result<(), Error> { known(system::rename(from, to), |x| x) }
pub fn fs_copy(from: &String, to: &String) -> Result<(), Error> { known(system::copy(from, to), |x| x) }
pub fn fs_canonicalize(path: &String) -> Result<String, Error> { known(system::canonicalize(path), String::from) }

pub fn env_get(name: &String) -> Option<String> { system::var(name).map(String::from) }
pub fn env_vars() -> Vector<(String, String)> { system::vars().into_iter().map(|(name, value)| (name.into(), value.into())).collect() }
pub fn env_current_dir() -> Result<String, Error> { known(system::current_dir(), String::from) }
pub fn env_set_current_dir(path: &String) -> Result<(), Error> { known(system::set_current_dir(path), |x| x) }
pub fn env_args() -> Vector<String> { command_line().into_iter().map(String::from).collect() }

pub fn io_error(why: &String) -> Error { Error(why.clone()) }
pub fn process_run(
    program: &String,
    args: &Vector<String>,
    dir: &String,
    vars: &Vector<(String, String)>,
    input: &String,
) -> Result<(Option<i32>, Option<i32>, String, String), Error> {
    flush();
    let vars = vars.iter().map(|(name, value)| (&**name, &**value));
    let ended = system::run(program, args.iter().map(|arg| &**arg), dir, vars, input);
    known(ended, |(code, signal, stdout, stderr)| (code, signal, stdout.into(), stderr.into()))
}
