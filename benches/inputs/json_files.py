#!/usr/bin/env python3
"""Downloads the JSON files that everybody measures with, and checks that they are the same.

    python3 benches/inputs/json_files.py <folder> [name…]

`nozomi bench` runs this for `json_twitter`, `json_citm`, `json_canada` and `json_gsoc`. They
aren't ours, so they aren't in this repository. It needs `curl`."""

import hashlib, pathlib, subprocess, sys

COMMIT = "4197c425e857f0ec38e89822fdd0bd9ea21f4daf"
SOURCE = f"https://raw.githubusercontent.com/simdjson/simdjson-data/{COMMIT}/jsonexamples"
FILES = {
    "twitter.json": "30721e496a8d73cfc50658923c34eb2c0fbe15ee6835005e43ee624d8dedf200",
    "citm_catalog.json": "a73e7a883f6ea8de113dff59702975e60119b4b58d451d518a929f31c92e2059",
    "canada.json": "f83b3b354030d5dd58740c68ac4fecef64cb730a0d12a90362a7f23077f50d78",
    "gsoc-2018.json": "72f1ef4898d88049da856c2ab8f4ec3e2c968ce209b2bbfd16cef842eb2e185f",
}


def is_right(path):
    return path.exists() and hashlib.sha256(path.read_bytes()).hexdigest() == FILES[path.name]


def main():
    folder = pathlib.Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=True)

    for name in sys.argv[2:] or FILES:
        path = folder / name

        if is_right(path):
            continue

        part = folder / f"{name}.part"
        subprocess.run(["curl", "-sSfL", f"{SOURCE}/{name}", "-o", part], check=True)
        sum = hashlib.sha256(part.read_bytes()).hexdigest()

        if sum != FILES[name]:
            part.unlink()
            sys.exit(f"{SOURCE}/{name} isn't the file it was: {sum}")

        part.rename(path)


if __name__ == "__main__":
    main()
