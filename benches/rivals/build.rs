//! Downloads the C and C++ libraries and compiles what the benchmarks use of them.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The C and C++ libraries: a repository on GitHub, a release, and the SHA-256 of it.
const CPP: [(&str, &str, &str); 4] = [
    ("martinus/unordered_dense", "v4.8.1", "9f7202ec6d8353932ef865d33f5872e4b7a1356e9032da7cd09c3a0c5bb2b7de"),
    ("google/highway", "1.4.0", "e72241ac9524bb653ae52ced768b508045d4438726a303f10181a38f764a453c"),
    ("simdjson/simdjson", "v5.5.0", "303efabe8349b54ff0cb01e2b90d95a5df818680aaa203961d71b0d99a4673ea"),
    ("ibireme/yyjson", "0.13.0", "34e0f62a2bc11ab20d601e8ca1cc2b2079503aa45119a19133d89d19b94a0fae"),
];

fn main() {
    println!("cargo:rerun-if-changed=cpp");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rustc-env=VERSIONS={}", versions().join(","));
    let [dense, highway, simdjson, yyjson] = CPP.map(|(repository, tag, sha256)| download(repository, tag, sha256));
    let parts =
        ["abort", "aligned_allocator", "per_target", "targets", "contrib/sort/vqsort", "contrib/sort/vqsort_u64a"];
    cc::Build::new().opt_level(3).warnings(false).file(yyjson.join("src/yyjson.c")).compile("rivals_c");
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .opt_level(3)
        .warnings(false)
        .include(dense.join("include"))
        .include(&highway)
        .include(simdjson.join("singleheader"))
        .include(yyjson.join("src"))
        .files(["cpp/maps.cpp", "cpp/sort.cpp", "cpp/flagship.cpp", "cpp/json.cpp", "cpp/json_files.cpp"])
        .file(simdjson.join("singleheader/simdjson.cpp"))
        .files(parts.map(|part| highway.join(format!("hwy/{part}.cc"))))
        .compile("rivals_cpp");
}

/// The libraries that `Cargo.toml` and `CPP` name, such as `regex 1.12.2`.
fn versions() -> Vec<String> {
    let manifest = std::fs::read_to_string("Cargo.toml").unwrap();
    let lock = std::fs::read_to_string("Cargo.lock").unwrap();
    let wanted = manifest.split("[dependencies]\n").nth(1).unwrap().lines();
    let wanted = wanted.take_while(|l| !l.is_empty()).filter(|l| !l.starts_with('#'));
    let version = |line: &str| {
        let name = line.split(' ').next().unwrap();
        let version = lock.split(&format!("name = \"{name}\"\nversion = \"")).nth(1).unwrap();
        format!("{name} {}", version.split('"').next().unwrap())
    };
    let cpp = CPP.map(|(repository, tag, _)| {
        format!("{} {}", repository.split('/').nth(1).unwrap(), tag.trim_start_matches('v'))
    });
    let mut all: Vec<String> = wanted.map(version).chain(cpp).collect();
    all.sort();
    all
}

/// The files of a GitHub release, checked to be the ones we know.
fn download(repository: &str, tag: &str, sha256: &str) -> PathBuf {
    let folder = Path::new(&std::env::var("OUT_DIR").unwrap()).join(sha256);
    let done = folder.join(".unpacked");

    if done.exists() {
        return folder;
    }

    let archive = folder.join("files.tar.gz");
    std::fs::create_dir_all(&folder).unwrap();
    let url = format!("https://github.com/{repository}/archive/refs/tags/{tag}.tar.gz");
    run(Command::new("curl").args(["-sSfL", &url, "-o"]).arg(&archive));
    let sum = run(Command::new("shasum").args(["-a", "256"]).arg(&archive));
    assert!(sum.starts_with(sha256), "{url} isn't the file it was: {sum}");
    run(Command::new("tar").arg("-xzf").arg(&archive).arg("-C").arg(&folder).arg("--strip-components=1"));
    std::fs::write(&done, sha256).unwrap();
    folder
}

fn run(command: &mut Command) -> String {
    let out = command.output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}
