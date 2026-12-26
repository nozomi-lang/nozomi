//! Downloads the C++ libraries and compiles what the benchmarks use of them.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=cpp");
    println!("cargo:rerun-if-changed=build.rs");
    let dense = download(
        "martinus/unordered_dense",
        "v4.8.1",
        "9f7202ec6d8353932ef865d33f5872e4b7a1356e9032da7cd09c3a0c5bb2b7de",
    );
    let highway =
        download("google/highway", "1.4.0", "e72241ac9524bb653ae52ced768b508045d4438726a303f10181a38f764a453c");
    let simdjson =
        download("simdjson/simdjson", "v3.12.3", "d0af071f2f4187d8b26b556e83ef832b634bd5feb4e2f537b9dabbd334d4e334");
    let parts =
        ["abort", "aligned_allocator", "per_target", "targets", "contrib/sort/vqsort", "contrib/sort/vqsort_u64a"];
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .opt_level(3)
        .warnings(false)
        .include(dense.join("include"))
        .include(&highway)
        .include(simdjson.join("singleheader"))
        .files(["cpp/lists.cpp", "cpp/maps.cpp", "cpp/sort.cpp", "cpp/flagship.cpp"])
        .file(simdjson.join("singleheader/simdjson.cpp"))
        .files(parts.map(|part| highway.join(format!("hwy/{part}.cc"))))
        .compile("rivals_cpp");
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
