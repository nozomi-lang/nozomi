"""Counts the lines, words and bytes of a file, as `wc` does."""

import argparse

# How much of the file it reads at a time.
PART = 1 << 17

parser = argparse.ArgumentParser()
parser.add_argument("--lines", action="store_true")
parser.add_argument("--words", action="store_true")
parser.add_argument("--bytes", action="store_true")
parser.add_argument("path")
args = parser.parse_args()
every = not (args.lines or args.words or args.bytes)

lines = words = size = 0
in_word = False
with open(args.path, "rb") as file:
    while part := file.read(PART):
        if args.lines or every:
            lines += part.count(b"\n")
        if args.words or every:
            # A word can start in one part and end in the next.
            words += len(part.split()) - (in_word and not part[:1].isspace())
            in_word = not part[-1:].isspace()
        size += len(part)

if args.lines or every:
    print(f" {lines:>7}", end="")
if args.words or every:
    print(f" {words:>7}", end="")
if args.bytes or every:
    print(f" {size:>7}", end="")
print(f" {args.path}")
