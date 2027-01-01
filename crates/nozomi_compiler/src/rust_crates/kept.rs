//! The files that keep what `rustdoc` says about each crate. A file is there whole or not at all,
//! and one that is damaged, or made from something else, counts as none.

use nozomi_syntax::table::Quick;
use std::fs;
use std::hash::Hasher;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Goes up when `rustdoc.rs` writes something else, so that what older versions wrote isn't used.
pub const VERSION: u32 = 17;

/// The text in this file, if it was made from this.
pub fn read(file: &Path, made_from: &str) -> Option<String> {
    let mut bytes = fs::read(file).ok()?;
    let end = bytes.iter().rposition(|byte| *byte == b'\n')? + 1;

    if bytes[end..] != *last_line(&bytes[..end], made_from).as_bytes() {
        return None;
    }

    bytes.truncate(end);
    String::from_utf8(bytes).ok()
}

/// Another command may write the same file, or read it: it never sees a half of it.
pub fn write(file: &Path, text: &str, made_from: &str) -> std::io::Result<()> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let new = format!("new-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let new = file.with_extension(new);
    let last = last_line(text.as_bytes(), made_from);
    let done = fs::write(&new, [text, &last].concat()).and_then(|_| fs::rename(&new, file));

    if done.is_err() {
        _ = fs::remove_file(new);
    }

    done
}

fn last_line(text: &[u8], made_from: &str) -> String {
    let hash = |bytes: &[u8]| {
        let mut hasher = Quick::default();
        hasher.write(bytes);
        hasher.finish()
    };
    format!("nozomi docs {VERSION} {:016x} {:016x}", hash(text), hash(made_from.as_bytes()))
}

#[test]
fn only_a_whole_file_made_from_the_same_is_read() {
    let folder = crate::disk::for_test("kept-docs");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("shop.docs");
    let text = "one line\nanother one, which is longer\n";
    assert_eq!(read(&file, "shop 1.0"), None);
    write(&file, text, "shop 1.0").unwrap();
    assert_eq!(read(&file, "shop 1.0").as_deref(), Some(text));
    assert_eq!(read(&file, "shop 1.1"), None);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

    let whole = fs::read(&file).unwrap();

    for at in 0..whole.len() {
        fs::write(&file, &whole[..at]).unwrap();
        assert_eq!(read(&file, "shop 1.0"), None, "only {at} bytes");
        let mut other = whole.clone();
        other[at] ^= 1;
        fs::write(&file, &other).unwrap();
        assert_eq!(read(&file, "shop 1.0"), None, "byte {at} is another one");
    }
}
