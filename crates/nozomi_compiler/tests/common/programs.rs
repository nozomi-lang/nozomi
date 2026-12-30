//! What the tests with random programs do with one.

use nozomi_compiler::build::BuildError;
use nozomi_compiler::check::CheckError;
use nozomi_compiler::link::Sources;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Stdio};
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
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn binary: {e}"))?;

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let out = child.wait_with_output().map_err(|e| e.to_string())?;
                return Ok((
                    out.status.code(),
                    String::from_utf8_lossy(&out.stdout).into_owned(),
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ));
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("binary timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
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
