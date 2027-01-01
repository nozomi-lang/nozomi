#!/usr/bin/env python3
"""Races the five tools in this folder against the same tools in Rust, C++, Go and Python.

    cargo build --release
    python3 comparisons/tools/race.py

It builds everything and makes the files to read. Then it compares what each program
prints with `wc`, `sort`, `sha256sum`, `jq`, `cut` and `awk`, byte by byte, also for
small files that are hard to get right. After that the programs take turns. At the end it
changes one line of three tools, and measures the way from there to the result: with
`nozomi run`, compiled by Nozomi and by `rustc`, and in Python. It needs
`rustc`, `go`, a C++ compiler with C++23, `jq` 1.7 and Python 3.12 or newer. What it
makes is in `target/comparisons`, and the results also go to `results.json` here.
"""

import concurrent.futures, datetime, os, pathlib, shutil, statistics, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import inputs, racing

WORK = racing.ROOT / "target/comparisons/tools"
# Without `LC_ALL=C`, `sort` and `wc` look at characters and not at bytes.
ENV = {**os.environ, "LC_ALL": "C"}

LANGUAGES = {"Nozomi": "nz", "Rust": "rs", "C++": "cpp", "Go": "go", "Python": "py"}
BUILD = {
    "Rust": ["rustc", "--edition=2024", "-Copt-level=3", "-o"],
    "C++": ["c++", "-std=c++23", "-O3", "-o"],
    "Go": ["go", "build", "-o"],
}
TOOLS = ["count", "sort_lines", "sum", "pick", "columns"]
# These use every core, unless they are told not to. The others have only one thread.
ONE_THREAD = {"sort_lines": ["--one-core"], "columns": ["--threads", "1"]}
# Python is far behind. Two runs show that, and one is enough where it takes seconds.
SELDOM, ONCE = {"Python": 2}, {"Python": 0}

SHA = ["sha256sum"] if shutil.which("sha256sum") else ["shasum", "-a", "256"]
TOTALS = """!($2 in total) { names[++n] = $2 }
{ total[$2] += $5 }
END { for (i = 1; i <= n; i++) printf "%s,%.2f\\n", names[i], total[names[i]] }"""
# `jq` keeps a number as it is written, such as 2.50. These programs calculate with it, and so does this.
AS_NUMBERS = 'walk(if type == "number" then . * 1 else . end)'

# What it does, the file, the tool with its options, and the one of the system that checks it.
RACES = [
    ("lines, words and bytes of a text", "text.txt", ["count"], ["wc"]),
    ("lines of a log", "server.log", ["count", "--lines"], ["wc", "-l"]),
    ("sort a text", "text.txt", ["sort_lines"], ["sort"]),
    ("sort a log that is in order", "server.log", ["sort_lines"], ["sort"]),
    ("sort numbers", "numbers.txt", ["sort_lines", "--numeric"], ["sort", "-n"]),
    ("SHA-256, written by hand", "part.txt", ["sum"], SHA),
    ("all names in JSON", "orders.json", ["pick", "--raw", ".items[].name"], ["jq", "-r", ".items[].name"]),
    ("all objects under a name", "orders.json", ["pick", ".items[].stock"], ["jq", ".items[].stock"]),
    ("two columns", "orders.csv", ["columns", "2,5"], ["cut", "-d,", "-f2,5"]),
    ("a total for each name", "orders.csv", ["columns", "--total", "5", "2"], ["awk", "-F,", TOTALS]),
]

# The tool, its options, the file, and the number that changes in Nozomi and in Rust.
TOTAL = ["--total", "5", "2"]
FROM_SOURCE = [
    ("count", {}, "text.txt", {"nz": ("(usize, usize, usize) = (", 0), "rs": ("(mut lines, mut words, mut bytes) = (", 0)}),
    ("columns", {"nz": ["--threads", "1", *TOTAL], "rs": TOTAL, "py": TOTAL}, "orders.csv", {"nz": ("total:.", 2), "rs": ("total:.", 2)}),
]

# These are only compared, with files that are hard to get right.
CHECKS = [
    *((mine, system) for _, _, mine, system in RACES if mine[0] != "pick"),
    (["count", "--words"], ["wc", "-w"]),
    (["count", "--bytes"], ["wc", "-c"]),
    (["sort_lines", "--reverse"], ["sort", "-r"]),
    (["sort_lines", "--reverse", "--unique"], ["sort", "-r", "-u"]),
    (["sort_lines", "--numeric", "--reverse"], ["sort", "-n", "-r"]),
    (["sort_lines", "--numeric", "--unique"], ["sort", "-n", "-u"]),
    (["columns", "1"], ["cut", "-d,", "-f1"]),
    (["columns", "3,2,9"], ["cut", "-d,", "-f3,2,9"]),
]
HARD = {
    "empty": "",
    "one_line_break": "\n",
    "line_breaks": "\n\n\n",
    "no_end": "b,2,3\na",
    "windows": "b\r\na,x,1.5\r\n\r\na\r\n",
    "spaces": " b\t c \v\f d\n\t\n  ,  , ,, 7 \nend  ",
    "long_lines": "x,y" * 300_000 + "\n" + "word " * 100_000 + "\n" + "7" * 300_000 + "\nshort",
    "not_ascii": "Zürich,東京,é\nZurich,Zürich,ü,,-1.5\n\u00a0a\u3000b\u0085c\né,東京,,,2.25\n😀 x\n\u00a07\n",
    "numbers": "10\n9\n-1\n-1.5\n-1.50\n+5\n0\n-0\n-0.0\n.5\n0.5\n00.5\n1.\n1,000\n1e3\n 2\n\t7\n007\n7.00\nabc\n\n-\n--5\n"
    "1.5.2\n.-5\n0.05\n100\n99999999999999999999\n99999999999999999998\n-99999999999999999999\n-99999999999999999998\n",
    "amounts": "1,a,x,y,1.5\n2,b,,,+2\n3,a,,,-3.25\n4,b,,, 7 \n5,b,,,1e2\n6,c,,,x\n7,c,,,.5\n8,c\n,\n\nnone\n9,d,,,5.,\n10,e,,,-0.001",
    **{f"{size}_bytes": "a" * size for size in (55, 56, 63, 64, 65, 119, 120)},
}
PLACES = [".", ".numbers[]", ".numbers[1]", ".numbers[99]", ".texts[]", ".same[]", ".deep[].a[0].b", ".empty[]"]
PLACES += [".nothing", ".nothing.a[0]", ".東京"]
# Go sorts the names in an object, so here they are in order.
JSON = """{"deep": [{"a": [{"b": {"c": [[], {}, [1, [2]]]}}]}, {"a": []}, {}], "empty": {}, "nothing": null,
"numbers": [0, 7, -2.25, 0.001, -0.10], "same": {"x": 1, "y": true}, "texts": ["", "é\\u00e9 \\"\\\\\\n", "東京 <&>'"], "東京": 1}"""
# What the languages write in different ways. Only Nozomi has to do this as `jq` does.
HARD_JSON = r"""{"numbers": [0, -0, 1.0, 1.50, -2.25, 12345678901234567890, 3.14159265358979323846, 0.001, 1e2],
"texts": ["", "é\u00e9\ud83d\ude00", "\"\\\/\b\f\n\r\t\u0001\u001f", "東京 <&>'", "\u2028"], "same": {"x": 1, "b": 2, "x": 3},
"deep": [{"z": 1, "a": [{"b": {"c": [[], {}, [1, [2]]]}}]}, {"a": []}, {}], "nothing": null, "empty": {}, "東京": true}"""


def build(tool, language):
    """The start of the command that runs a program, or nothing if there is no such program."""
    source, program = HERE / f"{tool}.{LANGUAGES[language]}", str(WORK / f"{tool}-{language}")
    if not source.exists():
        return None
    if language == "Python":
        return [sys.executable, str(source)]
    command = BUILD[language] if language in BUILD else [racing.NOZOMI, "build", "-o"]
    subprocess.run([*command, program, source], check=True)
    return [program]


def as_same(system):
    """What to change before two outputs are compared, because the systems don't agree."""
    if system == "wc" and "GNU" in racing.version("wc"):
        # Other spaces between the numbers.
        return bytes.split
    if system == "cut":
        # If the file doesn't end with a line break, macOS leaves it out after a line without a comma.
        return lambda printed: printed + b"\n" if printed and not printed.endswith(b"\n") else printed
    return bytes


def expected(system, file):
    if system[0] == "jq":
        # `jq` wants quotes around a name that isn't ASCII.
        place = system[-1] if system[-1].isascii() else f'."{system[-1][1:]}"'
        system = [*system[:-1], f"{place} | {AS_NUMBERS}"]
    return racing.run([*system, file], WORK, ENV)[2]


def check_small_files(programs):
    """Every program has to print what the tool of the system prints."""
    checks = [(mine, system, file, LANGUAGES) for file in HARD for mine, system in CHECKS]
    for file, languages in [("simple.json", LANGUAGES), ("hard.json", ["Nozomi"]), ("empty", LANGUAGES)]:
        for place in PLACES if file != "empty" else ["."]:
            checks.append((["pick", place], ["jq", place], file, languages))
            checks.append((["pick", "--raw", place], ["jq", "-r", place], file, languages))

    def check(mine, system, file, languages):
        same, right = as_same(system[0]), expected(system, file)
        commands = [programs[mine[0]][language] for language in languages if language in programs[mine[0]]]
        for command in commands:
            command = [*command, *mine[1:], file]
            assert same(racing.run(command, WORK, ENV)[2]) == same(right), f"not what {system[0]} prints: {command}"
        return len(commands)

    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        return sum(pool.map(lambda one: check(*one), checks))


def main():
    racing.need("rustc", "c++", "go", "wc", "sort", SHA[0], "jq", "awk", "cut")
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)

    with concurrent.futures.ProcessPoolExecutor(8) as pool:
        written = [pool.submit(inputs.write, WORK, file) for file in {file for _, file, _, _ in RACES}]
        built = {(tool, language): pool.submit(build, tool, language) for tool in TOOLS for language in LANGUAGES}
        built = {names: one.result() for names, one in built.items()}
        for one in written:
            one.result()
    programs = {tool: {language: built[tool, language] for language in LANGUAGES if built[tool, language]} for tool in TOOLS}

    rows = [[str(racing.lines(HERE / f"{tool}.{ending}")) if language in programs[tool] else "" for language, ending in LANGUAGES.items()] for tool in TOOLS]
    print(racing.head(["Lines", *LANGUAGES]))
    print("\n".join(racing.line([f"`{tool}`", *row]) for tool, row in zip(TOOLS, rows)))

    for name, text in {**HARD, "simple.json": JSON, "hard.json": HARD_JSON}.items():
        (WORK / name).write_bytes(text.encode())
    print(f"\n{check_small_files(programs)} checks with small files: all print what the system's tools print\n")

    print(racing.head(["", *LANGUAGES, "against the fastest other"]))
    benchmarks, memories = [], []
    for what, file, mine, system in RACES:
        tools = {language: [*start, *mine[1:], file] for language, start in programs[mine[0]].items()}
        tools["Nozomi"] += ONE_THREAD.get(mine[0], [])
        times, memory, first = racing.race(tools, WORK, ENV, seldom=ONCE if mine[0] == "sum" else SELDOM)
        same = as_same(system[0])
        assert same(first["Nozomi"][2]) == same(expected(system, file)), f"not what {system[0]} prints: {mine}"

        others = [language for language in tools if language != "Nozomi"]
        best = min(others, key=lambda language: statistics.median(times[language]))
        cells = [racing.ms(times[language]) if language in times else "" for language in LANGUAGES]
        print(racing.line([f"`{mine[0]}`: {what}", *cells, f"{best}: {racing.verdict(times['Nozomi'], times[best])}"]), flush=True)
        memories.append([f"`{mine[0]}`: {what}", *(f"{memory[language]:.0f} MB" if language in memory else "" for language in LANGUAGES)])

        def measured(language):
            median = round(statistics.median(times[language]), 1)
            return {"median": median, "unit": "ms", "memory_mb": round(memory[language], 1), "samples": [round(ms, 2) for ms in times[language]]}

        rivals = {other: {**measured(other), "verdict": racing.verdict(times["Nozomi"], times[other])} for other in others}
        size = round((WORK / file).stat().st_size / 1e6, 1)
        about = {"name": mine[0], "title": what, "options": mine[1:], "input": file, "input_mb": size}
        benchmarks.append({**about, "nozomi": measured("Nozomi"), "rivals": rivals})

    print("\n" + racing.head(["The most memory", *LANGUAGES]))
    print("\n".join(racing.line(row) for row in memories))

    print("\n" + racing.head(["From a change to the result", *racing.FROM_SOURCE]))
    for tool, options, file, changes in FROM_SOURCE:
        sources = {ending: HERE / f"{tool}.{ending}" for ending in ("nz", "rs", "py")}
        for row in racing.from_source(tool, sources, changes, WORK / file, options, WORK, ENV):
            print(racing.line(row), flush=True)

    versions = {"Rust": racing.version("rustc"), "C++": racing.version("c++"), "Go": racing.said("go", "version"), "Python": racing.version(sys.executable)}
    checked = [racing.version(tool) for tool in ("wc", "sort", SHA[0], "jq", "cut", "awk")]
    print(f"\n{racing.computer()}, load {os.getloadavg()[0]:.1f} at the end; {'; '.join(versions.values())}")
    print("Checked with " + "; ".join(checked))
    about = {"group": "Tools", "measured": str(datetime.date.today()), "hardware": racing.computer()}
    racing.save(HERE / "results.json", {**about, "versions": versions, "checked_with": checked, "benchmarks": benchmarks})


# The processes that write the inputs read this file too.
if __name__ == "__main__":
    main()
