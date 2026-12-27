
// ---- `Fs`, `Path`, `Env` and `Process`: `system.rs`, with the types of a
// program.

fn known<T, U>(answer: Result<T, std::string::String>, as_ours: impl Fn(T) -> U) -> Result<U, Error> {
    answer.map(as_ours).map_err(|why| Error(why.into()))
}

pub fn fs_read(path: Str<'_>) -> Result<String, Error> { known(system::read(path.0), String::from) }
pub fn fs_write(path: Str<'_>, text: Str<'_>) -> Result<(), Error> { known(system::write(path.0, text.0), |x| x) }
pub fn fs_read_bytes(path: Str<'_>) -> Result<Vector<u8>, Error> { known(system::read_bytes(path.0), vector_from) }
pub fn fs_write_bytes(path: Str<'_>, bytes: List<'_, u8>) -> Result<(), Error> { known(system::write_bytes(path.0, bytes.0), |x| x) }
pub fn fs_append(path: Str<'_>, text: Str<'_>) -> Result<(), Error> { known(system::append(path.0, text.0), |x| x) }
pub fn fs_append_bytes(path: Str<'_>, bytes: List<'_, u8>) -> Result<(), Error> { known(system::append_bytes(path.0, bytes.0), |x| x) }
pub fn fs_create(path: Str<'_>) -> Result<*mut u8, Error> { known(system::create(path.0), |file| Box::into_raw(Box::new(file)).cast()) }
/// As for `opened`, the only pointer to it is in `std/fs.nz`.
fn created<'a>(file: *mut u8) -> &'a mut system::Writer { unsafe { &mut *file.cast() } }
pub fn fs_write_part(file: *mut u8, text: Str<'_>) -> Result<(), Error> { known(created(file).write(text.0.as_bytes()), |x| x) }
pub fn fs_write_byte_part(file: *mut u8, bytes: List<'_, u8>) -> Result<(), Error> { known(created(file).write(bytes.0), |x| x) }
pub fn fs_flush(file: *mut u8) -> Result<(), Error> { known(created(file).flush(), |x| x) }
pub fn fs_finish(file: *mut u8) { drop(unsafe { Box::<system::Writer>::from_raw(file.cast()) }) }
pub fn fs_open(path: Str<'_>, start: u64, end: u64) -> Result<*mut u8, Error> {
    known(system::open(path.0, start..end), |file| Box::into_raw(Box::new(file)).cast())
}
/// `std/fs.nz` has the only pointer to it, and closes it last.
fn opened<'a>(file: *mut u8) -> &'a mut system::Open { unsafe { &mut *file.cast() } }
pub fn fs_read_part(file: *mut u8, text: &mut String) -> Result<(), Error> {
    let mut part = rust_text(std::mem::take(text));
    let done = opened(file).read(&mut part);
    *text = part.into();
    known(done, |x| x)
}
pub fn fs_read_byte_part(file: *mut u8, bytes: &mut Vector<u8>) -> Result<(), Error> { read_into(bytes, |part| opened(file).read_bytes(part)) }
pub fn fs_read_byte_lines(file: *mut u8, bytes: &mut Vector<u8>) -> Result<(), Error> { read_into(bytes, |part| opened(file).read_byte_lines(part)) }
fn read_into(bytes: &mut Vector<u8>, read: impl FnOnce(&mut Vec<u8>) -> Result<(), std::string::String>) -> Result<(), Error> {
    let mut part = rust_vec(std::mem::take(bytes));
    let done = read(&mut part);
    *bytes = vector_from(part);
    known(done, |x| x)
}
pub fn fs_close(file: *mut u8) { drop(unsafe { Box::<system::Open>::from_raw(file.cast()) }) }
pub fn fs_kind(path: Str<'_>) -> u8 { system::kind(path.0) }
pub fn fs_metadata(path: Str<'_>) -> Result<(u64, u8, bool, i64), Error> { known(system::metadata(path.0), |x| x) }
pub fn fs_read_dir(path: Str<'_>) -> Result<Vector<(String, u8)>, Error> {
    known(system::read_dir(path.0), |all| all.into_iter().map(|(name, kind)| (name.into(), kind)).collect())
}
pub fn fs_mkdir_all(path: Str<'_>) -> Result<(), Error> { known(system::mkdir_all(path.0), |x| x) }
pub fn fs_remove(path: Str<'_>) -> Result<(), Error> { known(system::remove(path.0), |x| x) }
pub fn fs_remove_all(path: Str<'_>) -> Result<(), Error> { known(system::remove_all(path.0), |x| x) }
pub fn fs_rename(from: Str<'_>, to: Str<'_>) -> Result<(), Error> { known(system::rename(from.0, to.0), |x| x) }
pub fn fs_copy(from: Str<'_>, to: Str<'_>) -> Result<(), Error> { known(system::copy(from.0, to.0), |x| x) }
pub fn fs_canonicalize(path: Str<'_>) -> Result<String, Error> { known(system::canonicalize(path.0), String::from) }

pub fn env_get(name: Str<'_>) -> Option<String> { system::var(name.0).map(String::from) }
pub fn env_vars() -> Vector<(String, String)> { system::vars().into_iter().map(|(name, value)| (name.into(), value.into())).collect() }
pub fn env_current_dir() -> Result<String, Error> { known(system::current_dir(), String::from) }
pub fn env_set_current_dir(path: Str<'_>) -> Result<(), Error> { known(system::set_current_dir(path.0), |x| x) }
pub fn env_args() -> Vector<String> { command_line().into_iter().map(String::from).collect() }

pub fn io_error(why: Str<'_>) -> Error { Error(why.own()) }
pub fn process_run(
    program: Str<'_>,
    args: List<'_, String>,
    dir: Str<'_>,
    vars: List<'_, (String, String)>,
    input: Str<'_>,
) -> Result<(Option<i32>, Option<i32>, String, String), Error> {
    flush();
    let vars = vars.iter().map(|(name, value)| (&**name, &**value));
    let ended = system::run(program.0, args.iter().map(|arg| &**arg), dir.0, vars, input.0);
    known(ended, |(code, signal, stdout, stderr)| (code, signal, stdout.into(), stderr.into()))
}
