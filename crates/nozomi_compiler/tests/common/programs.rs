//! What the tests with random programs do with one.

use nozomi_compiler::build::BuildError;
use nozomi_compiler::check::CheckError;
use nozomi_compiler::link::Sources;
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub fn format_build_error(e: BuildError) -> String {
    match e {
        BuildError::Tool(m) | BuildError::Elsewhere(m) => m,
        BuildError::Program(errors, sources) => errors
            .iter()
            .map(|e| format!("{}: error[{}]: {}", sources.place(&e.span), e.code, e.message))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// Run a compiled binary with a timeout, killing it if it hangs.
pub fn run_binary(bin: &Path, args: &[String], timeout: Duration) -> Result<(Option<i32>, String, String), String> {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn binary: {e}"))?;
    // A program that prints more than a pipe holds waits until somebody reads it.
    let (out, err) = (read(child.stdout.take()), read(child.stderr.take()));
    let start = Instant::now();

    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("binary timed out after {}s", timeout.as_secs()));
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    };

    Ok((status.code(), out.join().unwrap(), err.join().unwrap()))
}
fn read(from: Option<impl Read + Send + 'static>) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.map(|mut from| from.read_to_end(&mut bytes));
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// The numbers of the functions that these errors are in.
pub fn refused(source: &str, errors: &[CheckError], sources: &Sources) -> BTreeSet<usize> {
    let number = |line: &str| -> Option<usize> {
        let rest = line.strip_prefix("let f").or_else(|| line.strip_prefix("let async f"))?;
        // Also one that is made for another one, as `f3_last`.
        rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
    };
    let starts: Vec<_> = source.lines().enumerate().filter_map(|(i, l)| Some((i + 1, number(l)?))).collect();
    let function = |e: &CheckError| {
        let (_, text, at) = sources.locate(&e.span);
        let line = nozomi_compiler::line_col(text, at.start).0;
        starts.iter().rev().find(|s| s.0 <= line).map(|s| s.1)
    };
    errors.iter().filter_map(function).collect()
}
