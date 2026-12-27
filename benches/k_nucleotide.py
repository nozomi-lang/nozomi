import sys
from collections import defaultdict
from pathlib import Path

LETTERS = "ACTG"
# The number of a letter in `LETTERS`: two of its bits, also of a small letter.
NUMBERS = bytes(letter >> 1 & 3 for letter in range(256))


def sequence_of(text):
    """The letters of the sequence `THREE`, as numbers."""
    out = []
    is_inside = False
    for line in text.splitlines():
        if line.startswith(b">"):
            is_inside = line.startswith(b">THREE")
        elif is_inside:
            out.append(line)
    return b"".join(out).translate(NUMBERS)


def count(sequence, size):
    """How often each part of so many letters is there. A key has two bits for each letter."""
    counts = defaultdict(int)
    mask = (1 << (2 * size)) - 1
    key = 0
    for letter in sequence[: size - 1]:
        key = key << 2 | letter
    for letter in sequence[size - 1 :]:
        key = (key << 2 | letter) & mask
        counts[key] += 1
    return counts


def name(key, size):
    return "".join(LETTERS[key >> (2 * (size - 1 - i)) & 3] for i in range(size))


def print_all(sequence, size):
    rows = [(name(key, size), n) for key, n in count(sequence, size).items()]
    rows.sort(key=lambda row: (-row[1], row[0]))
    total = len(sequence) + 1 - size
    for text, n in rows:
        print(f"{text} {100 * n / total:.3f}")
    print()


def print_one(sequence, part):
    key = 0
    for letter in part.encode().translate(NUMBERS):
        key = key << 2 | letter
    print(f"{count(sequence, len(part)).get(key, 0)}\t{part}")


def main():
    sequence = sequence_of(Path(sys.argv[1]).read_bytes())
    print_all(sequence, 1)
    print_all(sequence, 2)
    for part in ["GGT", "GGTA", "GGTATT", "GGTATTTTAATT", "GGTATTTTAATTTATAGT"]:
        print_one(sequence, part)


main()
