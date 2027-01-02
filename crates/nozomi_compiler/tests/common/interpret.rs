//! Runs a program as `nozomi run` does, without a build.

#![allow(dead_code)]

use nozomi_compiler::build::{check_to_run, BuildError, ToRun};
use nozomi_compiler::world::{Output, RtError, World};

/// How a program ended, and what it printed.
pub type Ran = (Result<i32, RtError>, String);

/// A program without errors.
pub fn checked(source: &str) -> ToRun {
    check_to_run("main.nz", source, false).unwrap_or_else(|e| match e {
        BuildError::Tool(why) | BuildError::Elsewhere(why) => panic!("{why}"),
        BuildError::Program(errors, sources) => {
            let shown = errors.iter().map(|e| format!("{}: {}\n", sources.place(&e.span), e.message));
            panic!("{}", shown.collect::<String>())
        }
    })
}

/// `None` if `nozomi run` builds it.
pub fn ran(program: &ToRun, args: &[String]) -> Option<Ran> {
    let engine = program.engine.as_ref().ok()?;
    let (result, out) = engine.run(World::new(args.to_vec(), Output::Capture(String::new())));
    let Output::Capture(said) = out else { unreachable!() };
    Some((result, said))
}

/// The same for a program that surely runs without a build.
pub fn interpreted(program: &ToRun, args: &[String]) -> Ran {
    ran(program, args).unwrap_or_else(|| {
        let why = program.engine.as_ref().err();
        panic!("the interpreter doesn't have {}", why.map_or("", String::as_str))
    })
}

/// What the built program writes when it stops in the same way.
pub fn stopped(program: &ToRun, error: &RtError) -> String {
    let place = |span| program.sources.place(span);
    let calls = error.calls.iter().map(|(name, at, count)| {
        let times = if *count > 1 { format!(", {count} times") } else { String::new() };
        format!("  in `{name}`, called at {}{times}\n", place(at))
    });
    let more = match error.more_calls {
        0 => String::new(),
        1 => "  and one more call\n".into(),
        n => format!("  and {n} more calls\n"),
    };
    format!("error: {}\n --> {}\n{}{more}", error.msg, place(&error.span), calls.collect::<String>())
}
