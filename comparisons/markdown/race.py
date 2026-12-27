#!/usr/bin/env python3
"""Races the Markdown program in this folder against pulldown-cmark, comrak and md4c.

    cargo build --release
    python3 comparisons/markdown/race.py

It builds all four, fetches the documents, compares the HTML, and lets the four take turns.
It needs `cargo`, `cmake`, `git` and the network the first time. What it makes is in
`target/comparisons`.
"""

import html.parser, os, pathlib, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import racing
from racing import ms, verdict

WORK = racing.ROOT / "target/comparisons/markdown"
RIVALS = ["pulldown-cmark", "comrak", "md4c"]

# Always the same commits. What is under `folder` is put together into one document.
REPOSITORIES = {
    "node": ("https://github.com/nodejs/node", "c5349f43cd66d2aa02d86414c9ed426f71d3ae48", "doc/api"),
    "book": ("https://github.com/rust-lang/book", "0dc9b6b273e51160f839868c1b8287a4e4221cec", "src"),
    "japanese": ("https://github.com/rust-lang-ja/book-ja", "5092e5395bf32a65b277c3b1cc1a81ba288c7d46", "src"),
    "md4c": ("https://github.com/mity/md4c", "7fc1815a5eeba2af7d6120a76202bf59f3b6e6e4", None),
}
DOCUMENTS = {
    "node.md": "the documentation of Node.js",
    "book.md": "the Rust book",
    "japanese.md": "the Rust book in Japanese",
    "spec.txt": "the specification of CommonMark",
    "note.md": "a note of ten lines",
}


def fetch(name):
    """The folder with one commit of a repository, without its history."""
    address, commit, part = REPOSITORIES[name]
    folder = WORK / "fetched" / name
    if (folder / commit).exists():
        return folder
    git = lambda *args: subprocess.run(["git", "-C", folder, *args], check=True)
    folder.mkdir(parents=True, exist_ok=True)
    git("init", "-q")
    if part:
        git("sparse-checkout", "set", part)
    git("fetch", "-q", "--depth", "1", "--filter=blob:none", address, commit)
    git("-c", "advice.detachedHead=false", "checkout", "-q", "FETCH_HEAD")
    (folder / commit).touch()
    return folder


def documents():
    for name in ("node", "book", "japanese"):
        files = sorted((fetch(name) / REPOSITORIES[name][2]).glob("*.md"))
        (WORK / f"{name}.md").write_bytes(b"".join(file.read_bytes() for file in files))
    for file, name in (("spec.txt", "spec.txt"), ("README.md", "note.md")):
        (WORK / name).write_bytes((HERE / "spec" / file).read_bytes())


def programs():
    quiet = lambda *command: subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    ours, rust, c = WORK / "markdown", WORK / "rust", WORK / "md4c"
    quiet(racing.NOZOMI, "build", HERE / "src/main.nz", "-o", ours)
    quiet("cargo", "build", "-q", "--release", "--locked", "--manifest-path", HERE / "race/Cargo.toml", "--target-dir", rust)
    options = ["-DCMAKE_BUILD_TYPE=Release", "-DBUILD_SHARED_LIBS=OFF"]
    quiet("cmake", "-S", fetch("md4c"), "-B", c, *options)
    quiet("cmake", "--build", c)
    return {
        "Nozomi": [str(ours)],
        "pulldown-cmark": [str(rust / "release/pulldown-cmark")],
        "comrak": [str(rust / "release/comrak")],
        "md4c": [str(c / "md2html/md2html"), "--xhtml"],
    }


class Parts(html.parser.HTMLParser):
    """The tags and texts of a page. One program writes `&quot;` where another writes `"`, and
    outside of code, spaces and line breaks are the same. Neither changes what one sees."""

    def __init__(self, page):
        super().__init__()
        self.found, self.is_code = [], False
        self.feed(page.decode())
        self.close()

    def handle_starttag(self, tag, attributes):
        self.found.append((tag, *attributes))
        self.is_code |= tag == "pre"

    def handle_startendtag(self, tag, attributes):
        self.found.append((tag, *attributes))

    def handle_endtag(self, tag):
        self.found.append("/" + tag)
        self.is_code &= tag != "pre"

    def handle_data(self, text):
        text = text if self.is_code else " ".join(text.split())
        if text:
            self.found.append(text)

    def handle_comment(self, text):
        self.found.append(("!", text))


def differences(ours, theirs):
    """The number of places where two pages aren't the same."""
    pages = [WORK / "ours.txt", WORK / "theirs.txt"]
    for page, printed in zip(pages, (ours, theirs)):
        page.write_text("\n".join(repr(part) for part in Parts(printed).found))
    found = subprocess.run(["diff", *pages], stdout=subprocess.PIPE, text=True).stdout
    return sum(line[0].isdigit() for line in found.splitlines())


racing.need("cargo", "cmake", "git")
WORK.mkdir(parents=True, exist_ok=True)
tools = programs()
documents()

used, same = {}, []
print("\n" + racing.head(["", "size", *tools, *(f"against {rival}" for rival in RIVALS)]))
for file, what in DOCUMENTS.items():
    commands = {tool: [*command, file] for tool, command in tools.items()}
    # They write the same thing in different ways, so that is compared below.
    times, memory, first = racing.race(commands, WORK, os.environ, lambda printed: None)
    against = [verdict(times["Nozomi"], times[rival]) for rival in RIVALS]
    size = f"{max(1, round((WORK / file).stat().st_size / 1e3)):,} KB"
    print(racing.line([what, size, *(ms(times[tool]) for tool in tools), *against]), flush=True)
    used = {tool: max(used.get(tool, 0), most) for tool, most in memory.items()}
    same += [(what, rival, differences(first["Nozomi"][2], first[rival][2])) for rival in RIVALS]

print("\nThe most memory: " + ", ".join(f"{tool} {most:.0f} MB" for tool, most in used.items()))
for what, rival, places in same:
    if places:
        print(f"{rival} writes something else in {places} place{'s' * (places > 1)} of {what}")
print(f"{racing.computer()}, load {os.getloadavg()[0]:.1f} at the end")
