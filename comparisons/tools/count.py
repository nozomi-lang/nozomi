"""Counts the lines, words and bytes of a file, as `wc` does."""

import argparse
import pathlib

parser = argparse.ArgumentParser()
parser.add_argument("--lines", action="store_true")
parser.add_argument("--words", action="store_true")
parser.add_argument("--bytes", action="store_true")
parser.add_argument("path")
args = parser.parse_args()
content = pathlib.Path(args.path).read_bytes()
every = not (args.lines or args.words or args.bytes)

if args.lines or every:
    print(f" {content.count(b'\n'):>7}", end="")
if args.words or every:
    print(f" {len(content.split()):>7}", end="")
if args.bytes or every:
    print(f" {len(content):>7}", end="")
print(f" {args.path}")
