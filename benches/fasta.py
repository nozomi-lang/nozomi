import sys

WIDTH = 60
N = 1_000_000
ALU = "GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGGGAGGCCGAGGCGGGCGGATCACCTGAGGTCAGGAGTTCGAGACCAGCCTGGCCAACATGGTGAAACCCCGTCTCTACTAAAAATACAAAAATTAGCCGGGCGTGGTGGCGCGCGCCTGTAATCCCAGCTACTCGGGAGGCTGAGGCAGGAGAATCGCTTGAACCCGGGAGGCGGAGGTTGCAGTGAGCCGAGATCGCGCCACTGCACTCCAGCCTGGGCGACAGAGCGAGACTCCGTCTCAAAAA"
CODES = [
    ("a", 0.27), ("c", 0.12), ("g", 0.12), ("t", 0.27), ("B", 0.02), ("D", 0.02), ("H", 0.02), ("K", 0.02),
    ("M", 0.02), ("N", 0.02), ("R", 0.02), ("S", 0.02), ("V", 0.02), ("W", 0.02), ("Y", 0.02),
]  # fmt: skip
HUMAN = [("a", 0.302954942668), ("c", 0.1979883004921), ("g", 0.1975473066391), ("t", 0.3015094502008)]

write = sys.stdout.write


def with_limits(chances):
    """Each letter, and how likely it or one before it is."""
    out = []
    limit = 0.0
    for letter, chance in chances:
        limit += chance
        out.append((letter, limit))
    return out


def write_repeated(text, count):
    twice = text * 2
    at = 0
    while count > 0:
        size = min(count, WIDTH)
        write(twice[at : at + size] + "\n")
        at = (at + size) % len(text)
        count -= size


def write_random(letters, count, seed):
    last = letters[-1][0]
    while count > 0:
        size = min(count, WIDTH)
        line = []
        for _ in range(size):
            seed = (seed * 3877 + 29573) % 139968
            at = seed / 139968
            for letter, limit in letters:
                if at < limit:
                    line.append(letter)
                    break
            else:
                line.append(last)
        write("".join(line) + "\n")
        count -= size
    return seed


def main():
    write(">ONE Homo sapiens alu\n")
    write_repeated(ALU, N * 2)
    write(">TWO IUB ambiguity codes\n")
    seed = write_random(with_limits(CODES), N * 3, 42)
    write(">THREE Homo sapiens frequency\n")
    write_random(with_limits(HUMAN), N * 5, seed)


main()
