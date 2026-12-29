use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let nozomi = env::var_os("NOZOMI").unwrap_or_else(|| "nozomi".into());
    let depfile = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("links_check.d");
    println!("cargo::rerun-if-env-changed=NOZOMI");

    let status = Command::new(&nozomi)
        .args(["build", "--crate", "../../../lib/src/lib.nz", "-o", ".", "--depfile"])
        .arg(&depfile)
        .status()
        .unwrap_or_else(|e| {
            panic!("cannot run `{}` ({e}): install Nozomi or set NOZOMI to its path", PathBuf::from(&nozomi).display())
        });

    if let Ok(deps) = std::fs::read_to_string(&depfile) {
        emit_deps(&deps);
    }
    if !status.success() {
        panic!("`nozomi build --crate` failed");
    }
}

fn emit_deps(deps: &str) {
    let Some((_, list)) = deps.split_once(": ") else { return };
    let mut path = String::new();
    let mut chars = list.trim_end().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some(' ' | '#')) => path.push(chars.next().unwrap()),
            '$' if chars.peek() == Some(&'$') => {
                chars.next();
                path.push('$');
            }
            ' ' => {
                if !path.is_empty() {
                    println!("cargo::rerun-if-changed={path}");
                    path.clear();
                }
            }
            c => path.push(c),
        }
    }
    if !path.is_empty() {
        println!("cargo::rerun-if-changed={path}");
    }
}
