"""Prints the lines of a file in the order of their bytes, as `sort` does."""

import argparse
import pathlib
import re
import sys
from decimal import Decimal

NUMBER = re.compile(rb"[ \t]*(-?[0-9]*\.?[0-9]*)")


def number(line):
    """The number at the start of a line. A line without one counts as 0."""
    digits = NUMBER.match(line)[1].decode()
    return Decimal(digits) if digits.strip("-.") else Decimal(0)


parser = argparse.ArgumentParser()
parser.add_argument("--reverse", action="store_true")
parser.add_argument("--unique", action="store_true")
parser.add_argument("--numeric", action="store_true")
parser.add_argument("path")
args = parser.parse_args()
content = pathlib.Path(args.path).read_bytes()
if not content:
    sys.exit()
lines = content.removesuffix(b"\n").split(b"\n")

if args.numeric and args.unique:
    # The first line that has a number stays.
    first = {}
    for line in lines:
        first.setdefault(number(line), line)
    lines = [line for _, line in sorted(first.items())]
elif args.numeric:
    # Lines with the same number are in the order of their bytes.
    lines.sort()
    lines.sort(key=number)
else:
    lines = sorted(set(lines) if args.unique else lines)
if args.reverse:
    lines.reverse()
sys.stdout.buffer.write(b"\n".join(lines) + b"\n")
