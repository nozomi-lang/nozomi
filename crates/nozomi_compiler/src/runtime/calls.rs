
// ---- The calls that led to where a program stops

/// Rust's own backtrace says which line of `main.rs` or `part_0.rs` each call is on, and
/// `CALLS` which line of the program that is. Without its line tables, as after
/// `strip`, nothing is shown.
///
/// Every program has this, so it is written for `rustc` to be done with it soon: with loops, and
/// without `format!`.
mod calls {
    use crate::{CALLS, FILES, FROM_RUST, NAMES};

    /// The interpreter shows as many.
    const MOST: usize = 8;
    /// Finding the lines of more takes too long.
    const DEEPEST: usize = 100_000;
    /// Line 5 of `part_0.rs` is this and 5 in `CALLS`, and line 5 of `main.rs` is 5.
    const LINES_OF_FILE: u32 = 1 << 22;

    /// The line and column of each call, from the last one.
    pub fn lines() -> Vec<(u32, u32)> {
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

    /// The line and column of `at /tmp/main.rs:12:5`. With bytes, a program is 2 to 3 KB smaller.
    #[inline(never)]
    fn place(mut text: &[u8]) -> Option<(u32, u32)> {
        let column = last_number(&mut text)?;
        let line = last_number(&mut text)?;
        let file = text.trim_ascii_start().strip_prefix(b"at ")?;
        let name = file.iter().rposition(|b| *b == b'/').map_or(0, |slash| slash + 1);
        let before = match &file[name..] {
            b"main.rs" => 0,
            part => last_number(&mut part.strip_prefix(b"part")?.strip_suffix(b".rs")?)? + 1,
        };
        Some((before * LINES_OF_FILE + line, column))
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

    pub fn show(lines: &[(u32, u32)]) -> std::string::String {
        let mut found: Vec<([u32; 4], usize)> = Vec::new();
        let mut more = 0;
        let mut picked = None;

        for (line, column) in lines {
            let Ok(i) = CALLS.binary_search_by_key(&place_number(*line, *column), |c| place_number(c[0], c[1])) else {
                continue;
            };
            let [_, _, name, file, line, column] = CALLS[i];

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

        let mut text = std::string::String::new();

        for ([name, file, line, column], count) in &found {
            text += "\n  in `";
            text += NAMES[*name as usize];
            text += "`, called at ";
            add_place(&mut text, FILES[*file as usize], *line, *column);

            if *count > 1 {
                text += ", ";
                text += &count.to_string();
                text += " times";
            }
        }

        match more {
            0 => {}
            1 => text += "\n  and one more call",
            n => {
                text += "\n  and ";
                text += &n.to_string();
                text += " more calls";
            }
        }

        text
    }

    fn place_number(line: u32, column: u32) -> u64 {
        u64::from(line) << 32 | u64::from(column)
    }

    #[inline(never)]
    pub fn add_place(text: &mut std::string::String, file: &str, line: u32, column: u32) {
        *text += file;
        *text += ":";
        *text += &line.to_string();
        *text += ":";
        *text += &column.to_string();
    }

    /// Where the program called the Rust crate that stopped.
    pub fn from_rust(lines: &[(u32, u32)]) -> std::string::String {
        let mut text = std::string::String::new();

        for at in lines {
            let inside = FROM_RUST.iter().rfind(|c| (c[0], c[1]) <= *at && *at < (c[2], c[3]));

            if let Some(c) = inside {
                add_place(&mut text, FILES[c[4] as usize], c[5], c[6]);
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
}
/// A panic in a Rust crate stops the program like an error of its own.
fn show_panics() {
    std::panic::set_hook(Box::new(|panic| {
        let what = panic.payload();
        let text = match (what.downcast_ref::<&str>(), what.downcast_ref::<std::string::String>()) {
            (Some(text), _) => *text,
            (_, Some(text)) => text,
            _ => "",
        };
        let mut place = std::string::String::new();

        if let Some(at) = panic.location() {
            place += "\n  in Rust, at ";
            calls::add_place(&mut place, file_in_crate(at.file()), at.line(), at.column());
        }

        stop(text, &calls::from_rust(&calls::lines()), &place)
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
