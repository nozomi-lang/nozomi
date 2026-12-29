//! `Test.record` and `nozomi test --promote`.

use nozomi_compiler::disk::for_test;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn run(program: &Path, args: &[&str], folder: &Path) -> (Option<i32>, String) {
    let mut child = Command::new(program)
        .args(args)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("command timed out after 20s: {} {:?}", program.display(), args);
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut out = String::new();
    let mut err = String::new();
    let _ = child.stdout.take().unwrap().read_to_string(&mut out);
    let _ = child.stderr.take().unwrap().read_to_string(&mut err);
    (status.code(), out + &err)
}

fn nozomi(args: &[&str], folder: &Path) -> (Option<i32>, String) {
    run(Path::new(env!("CARGO_BIN_EXE_nozomi")), args, folder)
}

#[test]
fn matching_record_passes() {
    let folder = for_test("record-match");
    let source = "\
use Nozomi.Test

#[test]
let greets () =
  Test.record \"hello, world\" \"hello, world\"

let main () = ()
";
    std::fs::write(folder.join("main.nz"), source).unwrap();
    assert_eq!(nozomi(&["test", "main.nz"], &folder), (Some(0), "1 test passed\n".into()));
}

#[test]
fn failing_record_shows_context_diff_and_promote_hint() {
    let folder = for_test("record-diff");
    let source = "\
use Nozomi.Test

#[test]
let many_lines () =
  let actual = \"line 1\\nline 2\\nline 3\\nnew 4\\nline 5\\nline 6\\nline 7\\nline 8\\nline 9\\nnew 10\\nline 11\"
  Test.record actual \"
    line 1
    line 2
    line 3
    old 4
    line 5
    line 6
    line 7
    line 8
    line 9
    old 10
    line 11
    \"

let main () = ()
";
    std::fs::write(folder.join("main.nz"), source).unwrap();
    let expected = "\
`many_lines` failed, main.nz:4:1
error: the recorded output changed
 --> main.nz:6:3
  line 2
  line 3
- old 4
+ new 4
  line 5
  line 6
...
  line 8
  line 9
- old 10
+ new 10
  line 11
run `nozomi test --promote` to accept the new output

1 test failed, 0 passed
";
    assert_eq!(nozomi(&["test", "main.nz"], &folder), (Some(1), expected.into()));
}

#[test]
fn promote_fills_empty_and_keeps_rest_byte_for_byte() {
    let folder = for_test("record-promote-basic");
    let before = "\
use Nozomi.Test

// keep this comment and   spacing  as is!
#[test]
let formats () =
  Test.record \"hello\\nworld\" \"\"

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("promoted main.nz:6:3\n"), "{said}");
    assert!(said.contains("1 test passed\n"), "{said}");

    let after = std::fs::read_to_string(&path).unwrap();
    let expected_file = "\
use Nozomi.Test

// keep this comment and   spacing  as is!
#[test]
let formats () =
  Test.record \"hello\\nworld\" \"
    hello
    world
    \"

let main () = ()
";
    assert_eq!(after, expected_file);

    // Running --promote a second time changes nothing and prints no promotions.
    let (code2, said2) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!((code2, said2), (Some(0), "1 test passed\n".into()));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected_file);

    // Normal test now passes.
    assert_eq!(nozomi(&["test", "main.nz"], &folder), (Some(0), "1 test passed\n".into()));
}

#[test]
fn promote_hard_cases_round_trip() {
    let folder = for_test("record-hard-cases");
    let before = "\
use Nozomi.Test

#[test]
let quotes_and_escapes () =
  let text = \"say \\\"hi\\\"\\\\path \\#{x} \\t tab éßıİ漢😀\"
  Test.record text \"\"

#[test]
let empty_text () =
  Test.record \"\" \"not empty\"

#[test]
let trailing_newline_single () =
  Test.record \"only one\\n\" \"\"

#[test]
let trailing_newline_multi () =
  Test.record \"first\\nsecond\\n\" \"\"

#[test]
let multi_with_escapes_and_blank () =
  Test.record \"  indented \\\"q\\\"\\\\\\n\\n\\t\\#{hole} 漢\" \"\"

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("5 tests passed\n"), "{said}");

    // Running normal tests proves every promoted literal parses back to the exact value.
    assert_eq!(nozomi(&["test", "main.nz"], &folder), (Some(0), "5 tests passed\n".into()));

    // Second --promote is a no-op.
    let promoted = std::fs::read_to_string(&path).unwrap();
    assert_eq!(nozomi(&["test", "--promote", "main.nz"], &folder), (Some(0), "5 tests passed\n".into()));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), promoted);
}

#[test]
fn two_records_in_one_test_promote_together() {
    let folder = for_test("record-two-in-one");
    let before = "\
use Nozomi.Test

#[test]
let both () =
  Test.record \"first\" \"\"
  Test.record \"second\" \"\"

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("promoted main.nz:5:3\n"), "{said}");
    assert!(said.contains("promoted main.nz:6:3\n"), "{said}");
    assert_eq!(nozomi(&["test", "main.nz"], &folder), (Some(0), "1 test passed\n".into()));
}

#[test]
fn same_record_in_loop_same_value_is_fine() {
    let folder = for_test("record-loop-same");
    let before = "\
use Nozomi.Test

#[test]
let repeated () =
  for _ in 0..3
    Test.record \"same\" \"\"

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("promoted main.nz:6:5\n"), "{said}");
    assert_eq!(nozomi(&["test", "main.nz"], &folder), (Some(0), "1 test passed\n".into()));
}

#[test]
fn same_record_with_different_values_is_refused() {
    let folder = for_test("record-loop-conflict");
    let before = "\
use Nozomi.Test

#[test]
let conflicting () =
  for x in [\"a\", \"b\"]
    Test.record x \"a\"

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("main.nz:6:5") && said.contains("different values"), "{said}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn same_record_in_helper_across_tests_conflict_is_refused() {
    let folder = for_test("record-helper-conflict");
    let before = "\
use Nozomi.Test

let check_it (x: &String) =
  Test.record x \"\"

#[test]
let one () = check_it \"a\"

#[test]
let two () = check_it \"b\"

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("main.nz:4:3") && said.contains("different values"), "{said}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn non_literal_expected_cannot_be_promoted() {
    let folder = for_test("record-non-literal");
    let before = "\
use Nozomi.Test

#[test]
let dynamic () =
  let expected = \"old\"
  Test.record \"new\" expected

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("main.nz:6:3") && said.contains("written text"), "{said}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn interpolated_expected_cannot_be_promoted() {
    let folder = for_test("record-interpolated");
    let before = "\
use Nozomi.Test

#[test]
let hole () =
  let who = \"world\"
  Test.record \"new\" \"hello #{who}\"

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("main.nz:6:3") && said.contains("written text"), "{said}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn file_changed_during_test_is_not_overwritten() {
    let folder = for_test("record-changed-on-disk");
    let before = "\
use Nozomi.Test

#[test]
let mutates_source () =
  try Fs.append \"main.nz\" \"\\n// changed\\n\"
  Test.record \"new\" \"\"

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("main.nz") && said.contains("changed"), "{said}");
    assert!(std::fs::read_to_string(&path).unwrap().ends_with("// changed\n"));
}

#[test]
fn filter_by_name_promotes_only_what_ran() {
    let folder = for_test("record-filter");
    let before = "\
use Nozomi.Test

#[test]
let first () =
  Test.record \"one\" \"\"

#[test]
let second () =
  Test.record \"two\" \"\"

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz", "first"], &folder);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("promoted main.nz:5:3\n"), "{said}");
    assert!(!said.contains("main.nz:9:3"), "{said}");

    let after = std::fs::read_to_string(&path).unwrap();
    assert!(after.contains("Test.record \"one\" \"one\""), "{after}");
    assert!(after.contains("Test.record \"two\" \"\""), "{after}");
}

#[test]
fn other_failure_is_not_hidden_by_promote() {
    let folder = for_test("record-other-failure");
    let before = "\
use Nozomi.Test

#[test]
let also_fails () =
  Test.record \"hello\" \"\"
  assert 1u32 == 2

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("`also_fails` failed"), "{said}");
    assert!(said.contains("this isn't true"), "{said}");
    assert!(said.contains("1 test failed, 0 passed"), "{said}");
}

#[test]
fn promote_with_watch_is_an_error() {
    let folder = for_test("record-watch");
    let (code, said) = nozomi(&["test", "--watch", "--promote"], &folder);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("--promote") && said.contains("--watch"), "{said}");
}

#[cfg(unix)]
#[test]
fn promote_preserves_file_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let folder = for_test("record-perms");
    let before = "\
use Nozomi.Test

#[test]
let perms () =
  Test.record \"ok\" \"\"

let main () = ()
";
    let path = folder.join("main.nz");
    std::fs::write(&path, before).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();

    let (code, said) = nozomi(&["test", "--promote", "main.nz"], &folder);
    assert_eq!(code, Some(0), "{said}");
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755);
}

#[test]
fn run_and_build_behave_the_same() {
    let folder = for_test("record-run-build");
    let ok_src = "\
use Nozomi.Test

let main () =
  Test.record \"same\" \"same\"
  print \"done\"
";
    std::fs::write(folder.join("ok.nz"), ok_src).unwrap();
    assert_eq!(nozomi(&["run", "ok.nz"], &folder), (Some(0), "done\n".into()));
    assert_eq!(nozomi(&["build", "ok.nz", "-o", "ok_bin"], &folder).0, Some(0));
    assert_eq!(run(&folder.join("ok_bin"), &[], &folder), (Some(0), "done\n".into()));

    let bad_src = "\
use Nozomi.Test

let main () =
  Test.record \"got\" \"want\"
";
    std::fs::write(folder.join("bad.nz"), bad_src).unwrap();
    let (run_code, run_out) = nozomi(&["run", "bad.nz"], &folder);
    assert_eq!(nozomi(&["build", "bad.nz", "-o", "bad_bin"], &folder).0, Some(0));
    let (build_code, build_out) = run(&folder.join("bad_bin"), &[], &folder);
    assert_eq!(run_code, Some(1));
    assert_eq!(build_code, Some(1));
    assert_eq!(run_out, build_out);
    assert!(run_out.contains("the recorded output changed"), "{run_out}");
}
