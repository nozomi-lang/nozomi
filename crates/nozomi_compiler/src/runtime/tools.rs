
// ---- `Fs`, `Path`, `Env` and `Process`: `system.rs`, with the types of a
// program.

fn known<T, U>(answer: Result<T, std::string::String>, as_ours: impl Fn(T) -> U) -> Result<U, Error> {
    answer.map(as_ours).map_err(|why| Error(why.into()))
}

pub fn fs_read(path: &String) -> Result<String, Error> { known(system::read(path), String::from) }
pub fn fs_write(path: &String, text: &String) -> Result<(), Error> { known(system::write(path, text), |x| x) }
pub fn fs_read_bytes(path: &String) -> Result<Vector<u8>, Error> { known(system::read_bytes(path), vector_from) }
pub fn fs_write_bytes(path: &String, bytes: &Vector<u8>) -> Result<(), Error> { known(system::write_bytes(path, bytes), |x| x) }
pub fn fs_kind(path: &String) -> u8 { system::kind(path) }
pub fn fs_read_dir(path: &String) -> Result<Vector<(String, u8)>, Error> {
    known(system::read_dir(path), |all| all.into_iter().map(|(name, kind)| (name.into(), kind)).collect())
}
pub fn fs_mkdir_all(path: &String) -> Result<(), Error> { known(system::mkdir_all(path), |x| x) }
pub fn fs_remove(path: &String) -> Result<(), Error> { known(system::remove(path), |x| x) }
pub fn fs_rename(from: &String, to: &String) -> Result<(), Error> { known(system::rename(from, to), |x| x) }
pub fn fs_copy(from: &String, to: &String) -> Result<(), Error> { known(system::copy(from, to), |x| x) }
pub fn fs_canonicalize(path: &String) -> Result<String, Error> { known(system::canonicalize(path), String::from) }

pub fn env_get(name: &String) -> Option<String> { system::var(name).map(String::from) }
pub fn env_vars() -> Vector<(String, String)> { system::vars().into_iter().map(|(name, value)| (name.into(), value.into())).collect() }
pub fn env_current_dir() -> Result<String, Error> { known(system::current_dir(), String::from) }
pub fn env_set_current_dir(path: &String) -> Result<(), Error> { known(system::set_current_dir(path), |x| x) }
pub fn env_args() -> Vector<String> { GIVEN.get().into_iter().flatten().map(|arg| arg.clone().into()).collect() }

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
