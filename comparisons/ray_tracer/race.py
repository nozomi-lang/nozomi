#!/usr/bin/env python3
"""Draws a train at dusk with the ray tracer in Nozomi, Rust, C++ and Go, and times them.

    cargo build --release
    python3 comparisons/ray_tracer/race.py

It builds everything and writes the scene with `train.nz`. Every program has to draw the
same picture, byte by byte, with one thread and with all. After that the programs take
turns. It needs `rustc`, `go`, a C++ compiler with C++23 and Python 3.12 or newer. What it
makes is in `target/comparisons/ray_tracer`. `--draw` only draws the picture of the README.
"""

import concurrent.futures, os, pathlib, statistics, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import racing

WORK = racing.ROOT / "target/comparisons/ray_tracer"
BUILD = {
    "Nozomi": ([racing.NOZOMI, "build", "-o"], "main.nz"),
    "Rust": (["rustc", "--edition=2024", "-Copt-level=3", "-o"], "main.rs"),
    # Without the last option, some C++ compilers round `a * b + c` once instead of twice.
    "C++": (["c++", "-std=c++23", "-O3", "-ffp-contract=off", "-o"], "main.cpp"),
    "Go": (["go", "build", "-o"], "main.go"),
}
# With one thread, a smaller picture takes about as long as the large one with all.
RACES = {
    "one thread": ["--one-thread", "--width", "400", "--samples", "20"],
    f"{racing.CORES} threads": ["--width", "1200", "--samples", "20"],
}


def build(language):
    command, source = BUILD[language]
    subprocess.run([*command, WORK / language, HERE / source], check=True)


def write_scene():
    program = WORK / "train"
    subprocess.run([racing.NOZOMI, "build", HERE / "train.nz", "-o", program], check=True)
    (WORK / "train.txt").write_bytes(subprocess.run([program], check=True, capture_output=True).stdout)


def command(program, size):
    language, *options = program.split()
    return [str(WORK / language), *options, *size, "train.txt"]


def check(size):
    """Every program draws the same picture, also with lanes. How many rays did it follow?"""
    programs = [*BUILD, "Nozomi --lanes", "Rust --lanes"]
    drawn = [subprocess.run(command(one, size), check=True, capture_output=True, cwd=WORK) for one in programs]
    for name, one in zip(programs, drawn):
        assert (one.stdout, one.stderr) == (drawn[0].stdout, drawn[0].stderr), f"another picture: {name} {size}"
    return int(drawn[0].stderr.split()[0])


def table(languages, rays, option=""):
    print(racing.head(["", *languages, "against the fastest other"]))

    for name, size in RACES.items():
        tools = {language: command(f"{language} {option}", size) for language in languages}
        times, _, _ = racing.race(tools, WORK, os.environ)
        medians = {language: statistics.median(times[language]) for language in languages}
        cells = [f"{medians[one]:.0f} ms, {rays[name] / medians[one] / 1000:.1f}" for one in languages]
        best = min((one for one in languages if one != "Nozomi"), key=medians.get)
        print(racing.line([name, *cells, f"{best}: {racing.verdict(times['Nozomi'], times[best])}"]), flush=True)


def main():
    racing.need("rustc", "c++", "go")
    WORK.mkdir(parents=True, exist_ok=True)

    with concurrent.futures.ThreadPoolExecutor() as pool:
        for one in [pool.submit(write_scene), *(pool.submit(build, language) for language in BUILD)]:
            one.result()

    if "--draw" in sys.argv:
        picture = WORK / "train.ppm"
        with picture.open("wb") as file:
            subprocess.run([WORK / "Nozomi", "--lanes", "--samples", "1000", WORK / "train.txt"], check=True, stdout=file)
        return print(picture)

    rays = {name: check(size) for name, size in RACES.items()}
    print("The time, and millions of rays in a second. All pictures are the same, byte by byte.\n")
    table(list(BUILD), rays)
    print("\nWith eight boxes at once, in `f32x8` and in `[f32; 8]`:\n")
    table(["Nozomi", "Rust"], rays, "--lanes")

    versions = [racing.version("rustc"), racing.version("c++"), racing.said("go", "version")]
    print(f"\n{racing.computer()}, load {os.getloadavg()[0]:.1f} at the end; {'; '.join(versions)}")


main()
