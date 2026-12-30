//! `nozomi build` skips `rustc` when nothing changed, and still rebuilds or restores
//! the output whenever anything relevant changes (issue #445).

use nozomi_compiler::build::{build_changes, build_release};
use nozomi_compiler::disk::run_new;
use nozomi_compiler::release::{Lto, Release};
use nozomi_compiler::steps::STEPS;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);

fn temp_dir(tag: &str) -> PathBuf {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("nozomi-build-cache-{tag}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_stepped<T>(steps_file: &Path, work: impl FnOnce() -> T) -> (T, bool) {
    let _ = std::fs::remove_file(steps_file);
    unsafe {
        std::env::set_var(STEPS, steps_file);
    }
    let result = work();
    unsafe {
        std::env::remove_var(STEPS);
    }
    let text = std::fs::read_to_string(steps_file).unwrap_or_default();
    let ran_rustc = text.lines().any(|line| line.starts_with("rustc "));
    (result, ran_rustc)
}

fn run_program(bin: &Path) -> String {
    let out = run_new(&mut Command::new(bin)).unwrap_or_else(|e| panic!("cannot run {}: {e}", bin.display()));
    assert!(out.status.success(), "program failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn build_skips_rustc_when_unchanged_and_rebuilds_or_restores_on_changes() {
    let dir = temp_dir("all");
    let pkg = dir.join("helper");
    std::fs::create_dir_all(pkg.join("src")).unwrap();
    std::fs::write(pkg.join("package.toml"), "[package]\nname = \"helper\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(pkg.join("src/lib.nz"), "let greeting () : String = \"v1\"\n").unwrap();
    std::fs::write(pkg.join("src/lib.nzi"), "val greeting : () -> String\n").unwrap();

    let app = dir.join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("package.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nhelper = { path = \"../helper\" }\n",
    )
    .unwrap();
    let main_path = app.join("src/main.nz");
    // Include a unique nonce so a previous test run's cache doesn't mask the first build.
    let nonce = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let source = format!("use Helper.*\nlet main () = print \"#{{greeting}}-{nonce}\"\n");
    std::fs::write(&main_path, &source).unwrap();

    let main_str = main_path.to_string_lossy().into_owned();
    let work = dir.join("work");
    let steps = dir.join("steps.txt");
    let out1 = dir.join("out1");
    let out2 = dir.join("out2");
    let release = Release::default();

    // 1. First release build invokes rustc.
    let (res, ran) = run_stepped(&steps, || build_release(&main_str, &source, &work, &out1, &release));
    if let Err(e) = res {
        match e {
            nozomi_compiler::build::BuildError::Program(es, _) => panic!("first build errors: {es:?}"),
            nozomi_compiler::build::BuildError::Tool(t) | nozomi_compiler::build::BuildError::Elsewhere(t) => {
                panic!("first build tool error: {t}")
            }
        }
    }
    assert!(ran, "first build should invoke rustc");
    assert_eq!(run_program(&out1), format!("v1-{nonce}\n"));
    let mtime_before = std::fs::metadata(&out1).unwrap().modified().unwrap();

    // 2. Second release build with nothing changed skips rustc and leaves out1 untouched.
    let (res, ran) = run_stepped(&steps, || build_release(&main_str, &source, &work, &out1, &release));
    assert!(res.is_ok(), "second build failed");
    assert!(!ran, "unchanged second build should skip rustc");
    let mtime_after = std::fs::metadata(&out1).unwrap().modified().unwrap();
    assert_eq!(mtime_before, mtime_after, "unchanged output file should be left alone");

    // 3. Another `-o` path copies from the cache without invoking rustc.
    let (res, ran) = run_stepped(&steps, || build_release(&main_str, &source, &work, &out2, &release));
    assert!(res.is_ok(), "build to another -o failed");
    assert!(!ran, "another -o for the same build should copy from cache");
    assert_eq!(run_program(&out2), format!("v1-{nonce}\n"));

    // 4. Deleted output is restored.
    std::fs::remove_file(&out1).unwrap();
    let (res, _) = run_stepped(&steps, || build_release(&main_str, &source, &work, &out1, &release));
    assert!(res.is_ok(), "build after deleting output failed");
    assert!(out1.exists(), "deleted output must be restored");
    assert_eq!(run_program(&out1), format!("v1-{nonce}\n"));

    // 5. Output changed by hand is replaced with the real program.
    std::fs::write(&out1, b"not a real binary").unwrap();
    let (res, _) = run_stepped(&steps, || build_release(&main_str, &source, &work, &out1, &release));
    assert!(res.is_ok(), "build after tampering output failed");
    assert_eq!(run_program(&out1), format!("v1-{nonce}\n"));

    // 6. Another option (`--debug` vs release, and `--lto=fat`) invokes rustc.
    let (res, ran) = run_stepped(&steps, || build_changes(&main_str, &source, &work, &out1));
    assert!(res.is_ok(), "debug build failed");
    assert!(ran, "switching to --debug must invoke rustc");
    assert_eq!(run_program(&out1), format!("v1-{nonce}\n"));

    let fat = Release { lto: Some(Lto::Fat), ..Release::default() };
    let (res, ran) = run_stepped(&steps, || build_release(&main_str, &source, &work, &out1, &fat));
    assert!(res.is_ok(), "fat LTO build failed");
    assert!(ran, "switching to --lto=fat must invoke rustc");
    assert_eq!(run_program(&out1), format!("v1-{nonce}\n"));

    // 7. A changed file of a package in a folder invokes rustc and updates the binary.
    std::fs::write(pkg.join("src/lib.nz"), "let greeting () : String = \"v2\"\n").unwrap();
    let (res, ran) = run_stepped(&steps, || build_release(&main_str, &source, &work, &out1, &release));
    assert!(res.is_ok(), "build after folder package edit failed");
    assert!(ran, "editing a folder package must invoke rustc");
    assert_eq!(run_program(&out1), format!("v2-{nonce}\n"));

    let _ = std::fs::remove_dir_all(&dir);
}
