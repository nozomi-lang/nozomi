// ---- What a program shows when it stops with an error

// Every program has this, and it is the same in all of them. So a build compiles it once, as a
// crate: see `runtime_crate.rs`. Otherwise it is a module.

use std::io::Write;

/// What this has to know about the program.
pub struct Tables {
    pub names: &'static [&'static str],
    pub files: &'static [&'static str],
    /// For each call, its file, line and column in Rust, its name, and its file, line and column.
    /// The name of a function of the library has the mark `OF_LIBRARY`.
    pub calls: &'static [[u32; 7]],
    /// The same for each part that calls a Rust crate: its file, where it starts and ends in Rust,
    /// and its place.
    pub from_rust: &'static [[u32; 8]],
}

/// Where something asked for more memory than there is: the call that led there says it.
const MEMORY: &str = "std/core";
/// There is no room for one more call: the last one says where.
pub const FULL_STACK: &str = "the stack";

/// `more` is what a Rust crate adds, before the calls. `note` is what a test says about its input.
pub fn show_error(message: &str, at: &str, more: &str, note: &str, tables: &Tables) {
    let place = if matches!(at, "" | MEMORY | FULL_STACK) { String::new() } else { format!("\n --> {at}") };
    // A panic here would come back to this. The calls need memory, and a full stack may have been in
    // the middle of getting some.
    _ = write!(std::io::stderr(), "error: {message}{place}{more}");
    let calls = show(&lines(), at, tables);
    _ = write!(std::io::stderr(), "{calls}\n{note}");
}
pub fn check_arguments() {
    if let Some(arg) = std::env::args_os().skip(1).find(|arg| arg.to_str().is_none()) {
        eprintln!("error: the argument {arg:?} isn't valid UTF-8");
        std::process::exit(2)
    }
}

// ---- The calls that led there. Rust's own backtrace says which line of `main.rs` or `part_0.rs`
// each is on, and `Tables` which line of the program that is. Without its line tables, as after
// `strip`, nothing is shown.

/// The interpreter shows as many.
const MOST: usize = 8;
/// Finding the lines of more takes too long.
const DEEPEST: usize = 100_000;
const OF_LIBRARY: u32 = 1 << 31;

/// A place in Rust: the number of the file as in `Tables`, the line and the column.
type Place = (u32, u32, u32);

/// The place of each call, from the last one.
fn lines() -> Vec<Place> {
    if cfg!(miri) || depth() > DEEPEST {
        return Vec::new();
    }

    let trace = std::backtrace::Backtrace::force_capture().to_string();
    let mut rest = trace.as_bytes();
    let mut found = Vec::new();

    while !rest.is_empty() {
        let end = rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len());

        if let Some(call) = place(&rest[..end]) {
            found.push(call);
        }

        rest = &rest[rest.len().min(end + 1)..];
    }

    found
}

/// The place in `at /tmp/main.rs:12:5`. A function on the lines of the program is in a file such as
/// `/tmp/nz3-1/../cart.nz`. With bytes, a program is 2 to 3 KB smaller.
#[inline(never)]
fn place(mut text: &[u8]) -> Option<Place> {
    let column = last_number(&mut text)?;
    let line = last_number(&mut text)?;
    let file = text.trim_ascii_start().strip_prefix(b"at ")?;
    let name = file.iter().rposition(|b| *b == b'/').map_or(0, |slash| slash + 1);
    let number = match &file[name..] {
        b"main.rs" => 0,
        _ if file[..name].ends_with(b"/../") => {
            let mut folder = &file[..name - 4];
            let sheet = last_number(&mut folder)?;
            let part = last_number(&mut folder)?;
            folder.ends_with(b"n").then_some(part << 16 | sheet + 1)?
        }
        part => last_number(&mut part.strip_prefix(b"part")?.strip_suffix(b".rs")?)? + 1 << 16,
    };
    Some((number, line, column))
}

/// Takes a number off the end, and the character before it.
#[inline(never)]
fn last_number(text: &mut &[u8]) -> Option<u32> {
    let (mut number, mut unit) = (0_u32, 1_u32);

    while let [before @ .., last] = *text {
        *text = before;

        if !last.is_ascii_digit() {
            return Some(number);
        }

        number = number.wrapping_add(unit.wrapping_mul(u32::from(last - b'0')));
        unit = unit.wrapping_mul(10);
    }

    None
}

/// If it stopped in the library, the call that led there from the program counts too.
fn show(lines: &[Place], at: &str, tables: &Tables) -> String {
    let mut text = String::new();
    let (mut is_in_library, is_memory) = (at.starts_with("std/"), at == MEMORY);
    let is_full_stack = at == FULL_STACK;
    let mut found: Vec<([u32; 4], usize)> = Vec::new();
    let mut more = 0;
    let mut picked = None;

    for at in lines {
        let Ok(i) = tables.calls.binary_search_by_key(at, |c| (c[0], c[1], c[2])) else { continue };
        let [.., mut name, file, line, column] = tables.calls[i];

        if name >= OF_LIBRARY {
            if !is_in_library {
                continue;
            }

            if is_memory {
                is_in_library = false;
                text += "\n --> ";
                add_place(&mut text, tables.files[file as usize], line, column);
                continue;
            }

            name -= OF_LIBRARY;
        }

        is_in_library = false;

        // The method that a `dyn` value picked: the call itself comes next.
        if line == 0 {
            picked = Some(name);
            continue;
        }

        let call = [picked.take().unwrap_or(name), file, line, column];
        let is_full = found.len() == MOST;

        match found.last_mut() {
            Some((last, count)) if more == 0 && *last == call => *count += 1,
            _ if is_full => more += 1,
            _ => found.push((call, 1)),
        }
    }

    if let Some(([_, file, line, column], _)) = found.first().filter(|_| is_full_stack) {
        text += "\n --> ";
        add_place(&mut text, tables.files[*file as usize], *line, *column);
    }

    for ([name, file, line, column], count) in &found {
        text += "\n  in `";
        text += tables.names[*name as usize];
        text += "`, called at ";
        add_place(&mut text, tables.files[*file as usize], *line, *column);

        // Only the last calls were looked at, and there are many more.
        if is_full_stack && *count > 1 {
            text += ", again and again";
        } else if *count > 1 {
            text += ", ";
            text += &count.to_string();
            text += " times";
        }
    }

    match more {
        0 => {}
        _ if is_full_stack => text += "\n  and so on",
        1 => text += "\n  and one more call",
        n => {
            text += "\n  and ";
            text += &n.to_string();
            text += " more calls";
        }
    }

    text
}

#[inline(never)]
fn add_place(text: &mut String, file: &str, line: u32, column: u32) {
    *text += file;
    *text += ":";
    *text += &line.to_string();
    *text += ":";
    *text += &column.to_string();
}

/// Where the program called the Rust crate that stopped.
fn from_rust(lines: &[Place], tables: &Tables) -> String {
    let mut text = String::new();

    for at in lines {
        let inside = tables.from_rust.iter().rfind(|c| (c[0], c[1], c[2]) <= *at && *at < (c[0], c[3], c[4]));

        if let Some(c) = inside {
            add_place(&mut text, tables.files[c[5] as usize], c[6], c[7]);
            break;
        }
    }

    text
}

fn depth() -> usize {
    type Count = unsafe extern "C" fn(*mut std::ffi::c_void, *mut usize) -> i32;
    unsafe extern "C" {
        fn _Unwind_Backtrace(each: Count, count: *mut usize) -> i32;
    }
    unsafe extern "C" fn each(_: *mut std::ffi::c_void, count: *mut usize) -> i32 {
        // SAFETY: it is the `count` below, which nothing else uses.
        unsafe { *count += 1 };
        // 0 goes on, and 5 is the end of the stack.
        if unsafe { *count } > DEEPEST { 5 } else { 0 }
    }

    let mut count = 0;
    // SAFETY: `each` only counts. Rust's library links the function.
    unsafe { _Unwind_Backtrace(each, &mut count) };
    count
}
/// A panic in a Rust crate stops the program like an error of its own.
pub fn show_panics(stop: fn(&str, &str, &str) -> !, tables: fn() -> Tables) {
    std::panic::set_hook(Box::new(move |panic| {
        let what = panic.payload();
        let text = match (what.downcast_ref::<&str>(), what.downcast_ref::<String>()) {
            (Some(text), _) => *text,
            (_, Some(text)) => text,
            _ => "",
        };
        // A sort of Rust says so about a `cmp`.
        let is_order = text.starts_with("user-provided comparison function");
        let text = if is_order { "this order contradicts itself, so nothing can be sorted by it" } else { text };
        let mut place = String::new();

        if let Some(at) = panic.location().filter(|_| !is_order) {
            place += "\n  in Rust, at ";
            add_place(&mut place, file_in_crate(at.file()), at.line(), at.column());
        }

        stop(text, &from_rust(&lines(), &tables()), &place)
    }));
}
/// Crates are in `registry/src/index.crates.io-…/`, and Rust's own library in
/// `rustlib/src/rust/` or `/rustc/<commit>/`.
fn file_in_crate(file: &str) -> &str {
    let bytes = file.as_bytes();

    for folder in [&b"/registry/src/"[..], b"/rustlib/src/", b"/rustc/"] {
        for start in 0..bytes.len() {
            if bytes[start..].starts_with(folder) {
                let inside = start + folder.len();
                let slash = bytes[inside..].iter().position(|b| *b == b'/');
                return slash.map_or(file, |slash| &file[inside + slash + 1..]);
            }
        }
    }

    file
}
