//! Rust's `core` has a function for each instruction of every processor. A program sees only those
//! of its own processor, but `rustdoc` always reads all of them, for Rust's website. That is a third
//! of its work, and `rustdoc.rs` leaves all of them out. So `rustdoc` gets a folder where `core` is as
//! in the toolchain, except for the one file that says when to read them.

use std::fs;
use std::path::{Path, PathBuf};

/// The file, in the folder of Rust's library.
const FILE: &str = "stdarch/crates/core_arch/src/mod.rs";

/// The folders on the way to `lib.rs` and to that file. Rust finds one from the other.
const FOLDERS: [&str; 7] =
    ["", "core", "core/src", "stdarch", "stdarch/crates", "stdarch/crates/core_arch", "stdarch/crates/core_arch/src"];

/// The `lib.rs` of a `core` in `folder` that has the functions of one processor. All but the one
/// file are links. There is none if the file isn't as expected, or if there can't be links here.
pub fn core_in(folder: &Path, library: &Path) -> Option<PathBuf> {
    let text = with_one(&fs::read_to_string(library.join(FILE)).ok()?)?;

    for way in FOLDERS {
        fs::create_dir_all(folder.join(way)).ok()?;

        for entry in fs::read_dir(library.join(way)).ok()? {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let path = if way.is_empty() { name } else { format!("{way}/{name}") };

            if path != FILE && !FOLDERS.contains(&path.as_str()) {
                link(&library.join(&path), &folder.join(&path)).ok()?;
            }
        }
    }

    fs::write(folder.join(FILE), text).ok()?;
    Some(folder.join("core/src/lib.rs"))
}

#[cfg(unix)]
fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}
/// Windows lets only some people do this.
#[cfg(windows)]
fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    if from.is_dir() {
        symlink_dir(from, to)
    } else {
        symlink_file(from, to)
    }
}

/// A web page has no files.
#[cfg(not(any(unix, windows)))]
fn link(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// The file with `#[cfg(any(target_arch = "x86"))]` for `#[cfg(any(target_arch = "x86", doc))]`.
/// If it asks for `doc` in any other way, this doesn't know what it means.
fn with_one(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut parts = text.split("#[cfg(");
    out.push_str(parts.next()?);

    for part in parts {
        let (asked, rest) = part.split_once(")]")?;
        let words = |text: &str| text.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == "doc");
        let own = match asked.strip_prefix("any(").and_then(|all| all.trim_end().strip_suffix(')')) {
            Some(all) if words(all) => {
                let all = all.trim_end().trim_end_matches(',').strip_suffix("doc")?.trim_end().strip_suffix(',')?;
                format!("any({all})")
            }
            _ => asked.to_string(),
        };

        if words(&own) || own == "any()" {
            return None;
        }

        out.push_str(&format!("#[cfg({own})]{rest}"));
    }

    (out != text && !out.contains("cfg!(doc") && !out.contains("cfg_attr(doc")).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT: &str = "mod simd;\n\n#[cfg(test)]\nmod test;\n\n/// `doc` is a word here.\n\
        #[cfg(any(target_arch = \"x86\", doc))]\n#[doc(cfg(target_arch = \"x86\"))]\npub mod x86 {}\n\n\
        #[cfg(any(\n    target_arch = \"arm\",\n    target_arch = \"aarch64\",\n    doc\n))]\nmod arm_shared;\n";

    #[test]
    fn only_one_processor_is_asked_for() {
        let one = with_one(RIGHT).unwrap();
        assert_eq!(
            one,
            "mod simd;\n\n#[cfg(test)]\nmod test;\n\n/// `doc` is a word here.\n\
             #[cfg(any(target_arch = \"x86\"))]\n#[doc(cfg(target_arch = \"x86\"))]\npub mod x86 {}\n\n\
             #[cfg(any(\n    target_arch = \"arm\",\n    target_arch = \"aarch64\"))]\nmod arm_shared;\n"
        );
    }

    #[test]
    fn another_file_than_expected_is_not_changed() {
        let others = [
            "mod simd;\n",
            "#[cfg(doc)]\nmod x86;\n",
            "#[cfg(not(doc))]\nmod x86;\n",
            "#[cfg(any(doc, target_arch = \"x86\"))]\nmod x86;\n",
            "#[cfg(any(doc))]\nmod x86;\n",
            "#[cfg(all(any(target_arch = \"x86\", doc), unix))]\nmod x86;\n",
            "#[cfg(any(all(unix, doc), doc))]\nmod x86;\n",
            "#[cfg(any(target_arch = \"x86\", doc)",
        ];

        for other in others {
            assert_eq!(with_one(other), None, "{other}");
            assert_eq!(with_one(&format!("{RIGHT}{other}")).is_some(), other == others[0], "{other}");
        }

        for other in ["#[cfg_attr(doc, path = \"all.rs\")]\nmod x86;\n", "const ALL: bool = cfg!(doc);\n"] {
            assert_eq!(with_one(&format!("{RIGHT}{other}")), None, "{other}");
        }
    }

    #[test]
    fn a_core_without_that_file_is_read_as_it_is() {
        let folder = crate::disk::for_test("one-processor");
        let library = folder.join("library");
        fs::create_dir_all(library.join("core/src/num")).unwrap();
        fs::write(library.join("core/src/lib.rs"), "mod num;\n").unwrap();
        assert_eq!(core_in(&folder.join("a"), &library), None);

        fs::create_dir_all(library.join("stdarch/crates/core_arch/src/x86")).unwrap();
        fs::write(library.join(FILE), "#[cfg(doc)]\nmod x86;\n").unwrap();
        assert_eq!(core_in(&folder.join("b"), &library), None);

        fs::write(library.join(FILE), RIGHT).unwrap();
        let made = core_in(&folder.join("c"), &library);

        // Not everybody on Windows may make links.
        if cfg!(windows) && made.is_none() {
            return;
        }

        assert_eq!(fs::read_to_string(made.unwrap()).unwrap(), "mod num;\n");
        assert!(folder.join("c/core/src/num").is_dir());
        assert!(folder.join("c/stdarch/crates/core_arch/src/x86").is_dir());
        assert_eq!(fs::read_to_string(library.join(FILE)).unwrap(), RIGHT);
        assert_ne!(fs::read_to_string(folder.join("c").join(FILE)).unwrap(), RIGHT);

        fs::remove_dir_all(folder.join("c")).unwrap();
        assert_eq!(fs::read_to_string(library.join("core/src/lib.rs")).unwrap(), "mod num;\n");
        fs::remove_dir_all(folder).unwrap();
    }
}
