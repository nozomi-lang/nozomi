//! `packages/http` and `examples/links`, against servers on this computer that their tests start.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();

    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (path, name) = (entry.path(), entry.file_name());

        match entry.file_type().unwrap().is_dir() {
            true if name == "target" => {}
            true => copy(&path, &to.join(name)),
            false => _ = fs::copy(&path, to.join(name)).unwrap(),
        }
    }
}

/// Did it end well, and what did it print?
fn nozomi(folder: &Path, args: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    command.args(args).current_dir(folder);
    command.env("SSL_CERT_FILE", folder.join("tests/certificates/trusted.pem"));
    let out = command.output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

/// A copy of the package. The crates stay in its `target`, so they are built only once.
fn package(copy_to: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let folder = root.join(copy_to);
    copy(&root.join("packages/http"), &folder);
    folder
}

/// `examples/links`, with the package that it uses where it looks for it.
fn link_checker() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let folder = root.join("target/links-example");
    copy(&root.join("packages/http"), &folder.join("packages/http"));
    copy(&root.join("examples/links"), &folder.join("examples/links"));
    folder.join("examples/links")
}

#[test]
fn the_http_package_works_with_good_and_bad_servers() {
    let package = package("target/http-package");
    // It also runs those of the program in `tests`.
    let (is_good, out) = nozomi(&package, &["test"]);
    assert!(is_good && out.ends_with(" tests passed\n"), "{out}");

    // As a release build, too.
    let tests = package.join("tests");
    let (is_built, out) = nozomi(&tests, &["build", "-o", "target/read"]);
    assert!(is_built, "{out}");
    let run = Command::new(tests.join("target/read")).arg("http://127.0.0.1:1/").output().unwrap();
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("error: Net Refused"), "{run:?}");
}

/// The first `fsharp` block of the README's part about the server.
fn server_of_the_readme(package: &Path) -> String {
    let readme = fs::read_to_string(package.join("README.md")).unwrap();
    let server = readme.split("## A Server").nth(1).unwrap();
    let program = server.split("```fsharp\n").nth(1).unwrap().split("```").next().unwrap();
    assert!(program.contains("127.0.0.1:8080"));
    program.replace("127.0.0.1:8080", "127.0.0.1:0").replace("  par for", "  print listener.address\n  par for")
}

/// Ends the server also if a test fails.
struct Server(std::process::Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_server_says_what_failed_and_ends_only_with_a_crash() {
    let package = package("target/http-server");
    let folder = package.join("tests/server");
    fs::create_dir_all(folder.join("src")).unwrap();
    fs::write(
        folder.join("package.toml"),
        "[package]\nname = \"server\"\n\n[dependencies]\nhttp = { path = \"../..\" }\n",
    )
    .unwrap();
    let failing = r#"    | (_, "/fails") -> Err "first\nsecond"
    | (_, "/crashes") -> Ok (Response.new 200 shop.names[7].clone)
    | _ ->"#;
    let program = server_of_the_readme(&package).replacen("    | _ ->", failing, 1);
    fs::write(folder.join("src/main.nz"), program).unwrap();
    let (is_built, out) = nozomi(&folder, &["build", "-o", "target/server"]);
    assert!(is_built, "{out}");

    let mut command = Command::new(folder.join("target/server"));
    let mut server = Server(command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap());
    let mut address = String::new();
    BufReader::new(server.0.stdout.take().unwrap()).read_line(&mut address).unwrap();
    let ask = |path: &str| {
        let mut socket = TcpStream::connect(address.trim()).unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let request = format!("GET {path} HTTP/1.1\r\nHost: a\r\nCookie: secret\r\nConnection: close\r\n\r\n");
        socket.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        let _ = socket.read_to_string(&mut answer);
        answer
    };

    assert!(ask("/names/1").ends_with("\r\n\r\n{\"name\":\"Bo\"}"));
    assert!(ask("/names/7").starts_with("HTTP/1.1 404 "));
    assert!(ask("/names/x").starts_with("HTTP/1.1 400 "));
    assert!(ask("/fails?token=secret").starts_with("HTTP/1.1 500 "));
    assert!(ask("/").ends_with("\r\n\r\nhello"));

    assert_eq!(ask("/crashes"), "");
    let mut errors = String::new();
    server.0.stderr.take().unwrap().read_to_string(&mut errors).unwrap();
    assert!(!server.0.wait().unwrap().success());
    assert!(errors.starts_with("http: 500 for GET /fails: first second\nerror: index 7 is out of bounds"), "{errors}");
    assert!(!errors.contains("secret"), "{errors}");
}

#[test]
fn the_link_checker_finds_dead_links() {
    let links = link_checker();
    let (is_good, out) = nozomi(&links, &["test"]);
    assert!(is_good && out.ends_with(" tests passed\n"), "{out}");

    let pages = links.join("target/pages");
    fs::create_dir_all(&pages).unwrap();
    fs::write(pages.join("a.md"), "# One\n\n[good](a.md#one) [gone](b.md)\n\n`[code](c.md)`\n").unwrap();
    let said = "checked 2 links in 1 files, 1 broken\n";

    let (is_good, out) = nozomi(&links, &["run", "--", "target/pages"]);
    assert!(!is_good && out.contains(":3: b.md: ") && out.contains(said), "{out}");

    // The same library, called from Rust. `build.rs` asks `nozomi` for the crate.
    let mut cargo = Command::new("cargo");
    cargo.args(["run", "--offline", "--quiet", "--", "../target/pages"]).current_dir(links.join("caller"));
    let out = cargo.env("NOZOMI", env!("CARGO_BIN_EXE_nozomi")).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success() && text.contains(":3: b.md: ") && text.contains(said), "{out:?}");
}
