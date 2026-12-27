import sys
from pathlib import Path

WIDTH = 60
# The letter on the other strand. All others stay as they are.
COMPLEMENTS = bytes.maketrans(b"ACGTUMRWSYKVHDBNacgtumrwsykvhdbn", b"TGCAAKYWSRMBDHVN" * 2)


def turned(lines):
    sequence = b"".join(lines).translate(COMPLEMENTS)[::-1]
    return [sequence[at : at + WIDTH] for at in range(0, len(sequence), WIDTH)]


def main():
    out = []
    sequence = []
    for line in Path(sys.argv[1]).read_bytes().splitlines():
        if line.startswith(b">"):
            out += turned(sequence)
            out.append(line)
            sequence = []
        else:
            sequence.append(line)
    out += turned(sequence)
    out.append(b"")
    sys.stdout.buffer.write(b"\n".join(out))


main()
