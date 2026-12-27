#!/usr/bin/env python3
"""The files that the tools in this folder read. They are the same each time.

    python3 comparisons/inputs.py <folder>

`nozomi bench` runs this for its races against real tools, and the scripts
`race.py` import it. It needs Python 3.12 or newer."""

import concurrent.futures, json, pathlib, random, sys


def write_log(path, lines):
    """The lines of a server's log, about 97 bytes each."""
    pick = random.Random(1)
    cities = ["Zagreb", "Zürich", "ZÜRICH", "München", "東京", "Oslo", "Porto", "Lyon"]
    services = ["gateway", "payments", "auth", "search", "billing", "orders", "cache", "mailer"]
    usual = ["INFO request served", "INFO cache hit", "INFO session renewed", "DEBUG pool has room"]
    rare = ["ERROR upstream timeout", "ERROR Connection lost", "WARN token expired", "ERROR connection refused"]

    with path.open("w") as file:
        for i in range(lines):
            chance = pick.random()
            what = "ERROR deadlock found" if chance < 0.0002 else pick.choice(rare if chance < 0.02 else usual)
            when = f"2026-12-{i // 86400 + 1:02}T{i // 3600 % 24:02}:{i // 60 % 60:02}:{i % 60:02}Z"
            service, city = pick.choice(services), pick.choice(cities) if chance > 0.9 else "Split"
            path = f"/api/v{'12'[chance < 0.05]}/items" if chance > 0.03 else "/node7/health"
            file.write(f"{when} {service} {what} city={city} path={path} req={i} took {pick.randrange(900)}ms\n")


def write_source(folder):
    """3,000 files of code in 100 folders, about 40 MB, and some that a search leaves out."""
    pick = random.Random(2)
    words = "order price total item user name date count index value cache event token field".split()
    name = lambda: f"{pick.choice(words)}_{pick.choice(words)}"
    lines = [
        lambda: f"let {name()} = {name()}({pick.randrange(100)}, {name()});",
        lambda: f"if {name()} > {pick.randrange(1000)} {{ return {name()}; }}",
        lambda: f"{name()}.push({name()});",
        lambda: f"// The {pick.choice(words)} of each {pick.choice(words)}, as the {pick.choice(words)} has it.",
        lambda: "}",
        lambda: "",
    ]
    rare = [
        lambda: f"let {name()} = parse_{pick.choice(words)}({name()});",
        lambda: f"{name()}({pick.randrange(100)});",
        lambda: f"// {pick.choice(['TODO', 'todo', 'Todo'])}: {name()}",
        lambda: "fix_rounding(total);",
    ]

    def code(count):
        for _ in range(count):
            chance = pick.random()
            line = rare[3] if chance < 0.0001 else pick.choice(rare[:3] if chance < 0.005 else lines)
            yield "    " * pick.randrange(4) + line() + "\n"

    for i in range(100):
        part = folder / f"{words[i % 10]}{i}" / "src"
        part.mkdir(parents=True)

        for j in range(30):
            imports = f"import {name()};\n" if j % 3 else ""
            (part / f"{pick.choice(words)}{j}.rs").write_text(imports + "".join(code(pick.randrange(20, 700))))

        (part / "bundle.min.js").write_text("segfault fix_rounding import todo\n" * 1000)
        (part / "logo.png").write_bytes(b"\x89PNG\0segfault fix_rounding import todo\n" * 100)

    (folder / ".gitignore").write_text("*.min.js\n")


def write_tree(folder):
    """50,000 files without content in 2,550 folders, and a hidden one that a search leaves out."""
    pick = random.Random(6)
    words = "order price total item user name date count index value cache event token field".split()
    endings = ["rs", "ts", "md", "json", "txt", "png"]

    for i in range(50):
        outer = folder / f"{pick.choice(words)}{i}"

        for j in range(50):
            part = outer / f"{pick.choice(words)}{j}"
            part.mkdir(parents=True)

            for k in range(20):
                name = "invoice" if pick.random() < 0.01 else pick.choice(words)
                (part / f"{name}_{pick.choice(words)}{k}.{pick.choice(endings)}").touch()

    (folder / ".old").mkdir()
    (folder / ".old" / "invoice.rs").touch()


def write_text(path):
    """Lines of up to 18 words. A few words are common and most are rare, as in real text."""
    pick = random.Random(1)
    words = some_words(pick)
    with path.open("w") as file:
        for _ in range(700_000):
            file.write(" ".join(words[int(len(words) * pick.random() ** 4)] for _ in range(pick.randint(0, 18))) + "\n")


def some_words(pick):
    return ["".join(pick.choices("etaoinshrdlu", k=pick.randint(2, 9))) for _ in range(50_000)] + ["Zürich", "東京"]


def write_numbers(path):
    pick = random.Random(2)
    with path.open("w") as file:
        for _ in range(2_000_000):
            file.write(f"{pick.randrange(-5_000_000, 90_000_000) / 100:.2f}\n")


def write_csv(path):
    pick = random.Random(3)
    words = some_words(pick)
    with path.open("w") as file:
        file.write("id,region,product,units,price,note\n")
        for i in range(1_100_000):
            price = pick.randrange(-5000, 90_000) / 100
            file.write(f"{i},{pick.choice(words[:200])},{pick.choice(words)},{pick.randrange(40)},{price:.2f},{pick.choice(words)}\n")


def write_json(path):
    pick = random.Random(4)
    names = ["lamp", "tea", "chair", "Zürich", "東京", 'a "big" cup']
    with path.open("w") as file:
        for i in range(250_000):
            stock = {"here": pick.randrange(50), "is_new": pick.random() < 0.5}
            name = json.dumps(f"{pick.choice(names)} {pick.randrange(9999)}", ensure_ascii=pick.random() < 0.1)
            item = f'"id": {i}, "name": {name}, "price": {pick.randrange(90_000) / 100:.2f}, "tags": {json.dumps(pick.sample(names[:3], 2))}'
            file.write(f'{",\n" if i else '{"items": [\n'}{{{item}, "stock": {json.dumps(stock)}}}')
        file.write("\n]}\n")


def write_part(path):
    """A few MB for SHA-256, which takes Python seconds for each of them when it is written by hand."""
    pick = random.Random(5)
    path.write_bytes(pick.randbytes(2_500_000).hex().encode())


FILES = {
    # For `tools`.
    "part.txt": write_part,
    "text.txt": write_text,
    "server.log": lambda path: write_log(path, 420_000),
    "numbers.txt": write_numbers,
    "orders.csv": write_csv,
    "orders.json": write_json,
    # For `search` and `find_files`.
    "log": lambda path: write_log(path, 600_000),
    "source": write_source,
    "tree": write_tree,
}


def write(folder, name):
    FILES[name](folder / name)


if __name__ == "__main__":
    folder = pathlib.Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=True)

    with concurrent.futures.ProcessPoolExecutor(4) as pool:
        list(pool.map(write, [folder] * len(FILES), FILES))
