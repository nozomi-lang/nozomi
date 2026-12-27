"""Finds every TODO in the files under a folder."""

import argparse
from pathlib import Path


def show(path: Path, mark: str) -> int:
    try:
        lines = path.read_text(encoding="utf-8").splitlines()
    except (UnicodeDecodeError, OSError):
        return 0  # A picture isn't text, so it has none.
    count = 0
    for i, line in enumerate(lines, start=1):
        _, found, todo = line.partition(mark)
        if found:
            print(f"{path}:{i}: {todo}")
            count += 1
    return count


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("folder", type=Path, help="where to look, in the folders inside it too")
parser.add_argument("--word", default="TODO", help="what to look for, with a `:` after it")
args = parser.parse_args()

files = sorted(path for path in args.folder.rglob("*") if path.is_file())
print(sum(show(path, f"{args.word}: ") for path in files), "found")
