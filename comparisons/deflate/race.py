#!/usr/bin/env python3
"""Compresses and decompresses the Silesia corpus with Nozomi, Go and Python, and with libraries.

    cargo build --release
    python3 comparisons/deflate/race.py

It downloads the corpus (68 MB) and the sources of `libdeflate` and `zlib`, checks their SHA-256,
and builds everything. Every program has to make the same of each file as `zlib`, and `zlib`
has to read what they compress. They take turns. It needs `go`, `cargo`, a C compiler and Python 3.12 or newer. What it makes is in
`target/comparisons/deflate`, and takes 360 MB. `--delete` removes that again.
"""

import concurrent.futures, gzip, hashlib, os, pathlib, shutil, statistics, subprocess, sys, tarfile, urllib.request, zipfile, zlib

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import racing

WORK = racing.ROOT / "target/comparisons/deflate"
GITHUB = "https://github.com"
DOWNLOADS = {
    "silesia.zip": (
        "https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip",
        "0626e25f45c0ffb5dc801f13b7c82a3b75743ba07e3a71835a41e3d9f63c77af",
    ),
    "libdeflate.tar.gz": (
        f"{GITHUB}/ebiggers/libdeflate/releases/download/v1.24/libdeflate-1.24.tar.gz",
        "a0dda1c4b804742066db07b9510876edd09cc0ca06cdc32c5dfe1b2016a26463",
    ),
    "zlib.tar.gz": (
        f"{GITHUB}/madler/zlib/releases/download/v1.3.1/zlib-1.3.1.tar.gz",
        "9a93b2b7dfdac77ceba5a558a580e74667dd6fede4585b91eefb60f03b72df23",
    ),
}
LIBDEFLATE, ZLIB = WORK / "libdeflate-1.24", WORK / "zlib-1.3.1"
ZLIB_FILES = ["adler32", "crc32", "deflate", "trees", "inflate", "inftrees", "inffast", "zutil"]
LANGUAGES = ["Nozomi", "Go", "Python"]
LIBRARIES = ["libdeflate", "zlib", "miniz_oxide"]
NAMES = LANGUAGES + LIBRARIES
# How often each program gets its turn, and how often it then does its work. Compressing takes long,
# so once is enough there.
TURNS, ROUNDS = 5, 3
# Our two levels, and for each program the level that comes closest to the size of ours.
LEVELS = {
    "fast": dict(zip(NAMES, [1, 4, 3, 1, 3, 2])),
    "ordinary": dict(zip(NAMES, [2, 9, 6, 5, 6, 6])),
}


def download(name):
    url, sha256 = DOWNLOADS[name]
    path = WORK / name
    if not path.exists():
        with urllib.request.urlopen(url) as answer:
            path.write_bytes(answer.read())
    if hashlib.sha256(path.read_bytes()).hexdigest() != sha256:
        path.unlink()
        sys.exit(f"{url} isn't what it was, so it is deleted again")

    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as files:
            files.extractall(WORK / "silesia")
    else:
        with tarfile.open(path) as files:
            files.extractall(WORK, filter="data")


def build(name):
    c = ["cc", "-O3", "-DNDEBUG", "-o", WORK / name, HERE / "timed.c"]
    commands = {
        "Nozomi": [racing.NOZOMI, "build", HERE / "src/timed.nz", "-o", WORK / name],
        "Go": ["go", "build", "-o", WORK / name, HERE / "timed.go"],
        "libdeflate": [*c, f"-I{LIBDEFLATE}", *LIBDEFLATE.glob("lib/*.c"), *LIBDEFLATE.glob("lib/*/*.c")],
        "zlib": [*c, "-DZLIB", f"-I{ZLIB}", *(ZLIB / f"{file}.c" for file in ZLIB_FILES)],
        "miniz_oxide": ["cargo", "build", "--release", "--quiet", "--target-dir", WORK / "rust"],
    }
    subprocess.run(commands[name], check=True, cwd=HERE / "rust" if name == "miniz_oxide" else HERE)


def command(name, file, level, rounds):
    program = {
        "Python": [sys.executable, "-I", str(HERE / "timed.py")],
        "miniz_oxide": [str(WORK / "rust/release/timed")],
    }.get(name, [str(WORK / name)])
    return [*program, f"silesia/{file.name}", str(rounds), str(level), "packed.gz"]


def pack(file):
    """Compresses a file as `gzip` does, and says what has to come out again."""
    data = file.read_bytes()
    packed = file.with_name(f"{file.name}.gz")
    packed.write_bytes(gzip.compress(data, 6, mtime=0))
    return f"{len(data)} {zlib.crc32(data)}"


def race(file, levels, check):
    """The milliseconds of each round, and the memory that one round takes, for all programs."""
    times = {name: [] for name in NAMES}
    memory = {name: racing.run(command(name, file, levels[name], 1), WORK, os.environ)[1] for name in NAMES}

    # There and back, so that a busy moment hurts all of them.
    for turn in range(TURNS):
        for name in NAMES[:: -1 if turn % 2 else 1]:
            _, _, printed = racing.run(command(name, file, levels[name], 1 if levels[name] else ROUNDS), WORK, os.environ)
            result, *took = printed.decode().splitlines()
            check(name, result)
            times[name] += [int(one) / 1e6 for one in took]

    return {name: statistics.median(times[name]) for name in NAMES}, memory


def heads(levels=None):
    kind = {name: " (library)" if name in LIBRARIES else "" for name in NAMES}
    return [f"{name}{kind[name]}{f', level {levels[name]}' if levels and name != 'Nozomi' else ''}" for name in NAMES]


def ending(size, times, memory, empty):
    """The last lines of a table, for all files together."""
    total = {name: sum(one[name] for one in times.values()) for name in NAMES}
    print(racing.line(["GB in a second", *empty, *(f"{size / 1e6 / total[name]:.2f}" for name in NAMES)]))
    print(racing.line(["its time by ours", *empty, *(f"{total[name] / total['Nozomi']:.2f}" for name in NAMES)]))
    print(racing.line(["most memory", *empty, *(f"{max(one[name] for one in memory.values()):.0f} MB" for name in NAMES)]))


def decompressing(files, expected):
    times, memory = {}, {}

    for file, wanted in zip(files, expected):

        def check(name, result):
            assert result == wanted, f"{name} makes something else of {file.name}"

        times[file], memory[file] = race(file.with_name(f"{file.name}.gz"), dict.fromkeys(NAMES, 0), check)

    size = sum(file.stat().st_size for file in files)
    print("\nDecompressing, the time in ms. All results are the same.\n")
    print(racing.head(["", "MB", "packed", *heads()]))

    for file in files:
        cells = [f"{one.stat().st_size / 1e6:.1f}" for one in (file, file.with_name(f"{file.name}.gz"))]
        print(racing.line([file.name, *cells, *(f"{times[file][name]:.1f}" for name in NAMES)]))

    total = [f"{sum(times[file][name] for file in files):.0f}" for name in NAMES]
    print(racing.line(["all", f"{size / 1e6:.1f}", "", *total]))
    ending(size, times, memory, ["", ""])


def compressing(files, expected, kind):
    levels = LEVELS[kind]
    times, memory, sizes = {}, {}, {}

    for file, wanted in zip(files, expected):
        sizes[file] = {}

        def check(name, result):
            out = (WORK / "packed.gz").read_bytes()
            assert result == f"{len(out)} {zlib.crc32(out)}", f"{name} writes something else than it says"
            # Each program makes the same in each turn, so once is enough.
            if name not in sizes[file]:
                back = zlib.decompress(out, 31)
                assert f"{len(back)} {zlib.crc32(back)}" == wanted, f"{name} loses a part of {file.name}"
                sizes[file][name] = len(out)
            assert sizes[file][name] == len(out)

        times[file], memory[file] = race(file, levels, check)

    size = sum(file.stat().st_size for file in files)
    print(f"\nCompressing, {kind}: the time in ms, and the size in % of the file.\n")
    print(racing.head(["", "MB", *heads(levels)]))

    for file in files:
        whole = file.stat().st_size
        cells = [f"{times[file][name]:.0f} / {100 * sizes[file][name] / whole:.1f} %" for name in NAMES]
        print(racing.line([file.name, f"{whole / 1e6:.1f}", *cells]))

    share = {name: 100 * sum(sizes[file][name] for file in files) / size for name in NAMES}
    total = {name: sum(times[file][name] for file in files) for name in NAMES}
    print(racing.line(["all", f"{size / 1e6:.1f}", *(f"{total[name]:.0f} / {share[name]:.2f} %" for name in NAMES)]))
    ending(size, times, memory, [""])


def main():
    if "--delete" in sys.argv:
        return shutil.rmtree(WORK, ignore_errors=True)

    racing.need("go", "cargo", "cc")
    WORK.mkdir(parents=True, exist_ok=True)

    with concurrent.futures.ThreadPoolExecutor() as pool:
        list(pool.map(download, DOWNLOADS))
        files = sorted(file for file in (WORK / "silesia").iterdir() if file.suffix != ".gz")
        expected = list(pool.map(pack, files))
        list(pool.map(build, [name for name in NAMES if name != "Python"]))

    decompressing(files, expected)

    for kind in LEVELS:
        compressing(files, expected, kind)

    (WORK / "packed.gz").unlink()
    print(f"\n{racing.computer()}, load {os.getloadavg()[0]:.1f} at the end")
    print("; ".join([racing.said("go", "version"), f"Python {sys.version.split()[0]} with zlib {zlib.ZLIB_RUNTIME_VERSION}"]))


main()
