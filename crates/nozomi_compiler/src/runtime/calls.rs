
// ---- The calls that led to where a program stops

/// Rust's own backtrace says which line of `main.rs` or `part_0.rs` each call is on, and
/// `CALLS` which line of the program that is. Without its line tables, as after
/// `strip`, nothing is shown.
mod calls {
    use crate::{CALLS, FILES, FROM_RUST, NAMES};

    /// The interpreter shows as many.
    const MOST: usize = 8;
    /// Finding the lines of more takes too long.
    const DEEPEST: usize = 100_000;
    /// Line 5 of `part_0.rs` is this and 5 in `CALLS`, and line 5 of `main.rs` is 5.
    const LINES_OF_FILE: u32 = 1 << 24;

    /// The line and column of each call, from the last one.
    pub fn lines() -> Vec<(u32, u32)> {
        if cfg!(miri) || depth() > DEEPEST {
            return Vec::new();
        }

        let trace = std::backtrace::Backtrace::force_capture().to_string();
        trace.as_bytes().split(|b| *b == b'\n').filter_map(place).collect()
    }

    /// The line and column of `at /tmp/main.rs:12:5`. With bytes, a program is 2 to 3 KB smaller.
    fn place(mut text: &[u8]) -> Option<(u32, u32)> {
        let column = last_number(&mut text)?;
        let line = last_number(&mut text)?;
        let file = text.trim_ascii_start().strip_prefix(b"at ")?;
        let before = match file.rsplit(|b| *b == b'/').next()? {
            b"main.rs" => 0,
            part => last_number(&mut part.strip_prefix(b"part")?.strip_suffix(b".rs")?)? + 1,
        };
        Some((before * LINES_OF_FILE + line, column))
    }

    /// Takes a number off the end, and the character before it.
    fn last_number(text: &mut &[u8]) -> Option<u32> {
        let start = text.iter().rposition(|b| !b.is_ascii_digit())?;
        let digits = &text[start + 1..];
        *text = &text[..start];
        digits.iter().try_fold(0_u32, |n, digit| n.checked_mul(10)?.checked_add(u32::from(digit - b'0')))
    }

    pub fn show(lines: &[(u32, u32)]) -> std::string::String {
        let mut found: Vec<([u32; 4], usize)> = Vec::new();
        let mut more = 0;
        let mut picked = None;

        for (line, column) in lines {
            let Ok(i) = CALLS.binary_search_by_key(&(line, column), |c| (&c[0], &c[1])) else { continue };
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

        for ([name, file, line, column], count) in found {
            let times = if count > 1 { format!(", {count} times") } else { std::string::String::new() };
            text += &format!("\n  in `{}`, called at {}:{line}:{column}{times}", NAMES[name as usize], FILES[file as usize]);
        }

        match more {
            0 => {}
            1 => text += "\n  and one more call",
            n => text += &format!("\n  and {n} more calls"),
        }

        text
    }

    /// Where the program called the Rust crate that stopped.
    pub fn from_rust(lines: &[(u32, u32)]) -> std::string::String {
        let found = lines.iter().find_map(|at| {
            let inside = FROM_RUST.iter().filter(|c| (c[0], c[1]) <= *at && *at < (c[2], c[3]));
            inside.last().map(|c| format!("{}:{}:{}", FILES[c[4] as usize], c[5], c[6]))
        });
        found.unwrap_or_default()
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
        let text = what.downcast_ref::<&str>().map(|s| s.to_string());
        let text = text.or_else(|| what.downcast_ref::<std::string::String>().cloned()).unwrap_or_default();
        let place = panic.location().map(|at| {
            // Crates are in `registry/src/index.crates.io-…/`, and Rust's own library
            // in `rustlib/src/rust/` or `/rustc/<commit>/`.
            let file = ["/registry/src/", "/rustlib/src/", "/rustc/"].iter().find_map(|folder| {
                let (_, inside) = at.file().split_once(folder)?;
                Some(inside.split_once('/')?.1)
            });
            let file = file.unwrap_or(at.file());
            format!("\n  in Rust, at {file}:{}:{}", at.line(), at.column())
        });
        stop(&text, &calls::from_rust(&calls::lines()), &place.unwrap_or_default())
    }));
}
