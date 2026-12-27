#!/usr/bin/env python3
"""Checks with many small files at random that our program and `zlib` agree.

    cargo build --release
    python3 comparisons/deflate/fuzz.py [HOW_MANY]

First it damages compressed files. Both have to refuse the same ones, and make the same of the
others. Then our program compresses files, and `zlib`, `gzip` and our program have to read them.
The files are the same each time. What it makes is in `target/comparisons/deflate`.
"""

import collections, pathlib, random, struct, subprocess, sys, time, zlib

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import racing

WORK = racing.ROOT / "target/comparisons/deflate"
LIMIT = 1 << 20
RAW, ZLIB, GZIP = -15, 15, 31


def content(chance):
    """Bytes of very different kinds, so that all kinds of blocks and codes come up."""
    size = int(2 ** chance.uniform(0, 14))
    letters = [chance.randrange(256) for _ in range(chance.choice([1, 2, 5, 30, 256]))]
    # Some are a lot more common than others, which makes long codes.
    weights = [chance.choice([1, 1.3, 2]) ** -i for i in range(len(letters))]
    made = bytearray(chance.choices(letters, weights, k=size))

    for _ in range(chance.choice([0, 0, 3, 40])):
        start, end = sorted(chance.randrange(len(made)) for _ in range(2))
        made += made[start : min(end, start + 3000)]

    return bytes(made)


def compress(data, bits, chance):
    strategy = chance.choice([zlib.Z_DEFAULT_STRATEGY, zlib.Z_FIXED, zlib.Z_HUFFMAN_ONLY, zlib.Z_RLE, zlib.Z_FILTERED])
    maker = zlib.compressobj(chance.randrange(10), zlib.DEFLATED, bits, chance.randint(1, 9), strategy)
    cut = chance.randrange(len(data) + 1)
    # A full flush ends a block, and puts an empty one after it.
    return maker.compress(data[:cut]) + maker.flush(chance.choice([zlib.Z_NO_FLUSH, zlib.Z_FULL_FLUSH])) + maker.compress(data[cut:]) + maker.flush()


def change(data, chance):
    data = bytearray(data)

    for _ in range(chance.choice([0, 1, 1, 1, 2, 5])):
        at = chance.randrange(len(data) + 1)
        # The start is where the codes are, so it gets more than its part.
        at = chance.choice([at, min(at, chance.randrange(80))])

        match chance.randrange(6):
            case 0:
                del data[at:]
            case 1:
                del data[at : at + chance.randint(1, 4)]
            case 2:
                data[at:at] = chance.randbytes(chance.randint(1, 4))
            case _ if at < len(data):
                data[at] ^= 1 << chance.randrange(8)

    return bytes(data)


def expected(data, bits):
    """What `zlib` says: the size and the CRC-32, or nothing if the file is wrong."""
    if bits != RAW:
        bits = GZIP if data[:2] == b"\x1f\x8b" else ZLIB
    out = b""

    while True:
        reader = zlib.decompressobj(bits)
        try:
            out += reader.decompress(data, LIMIT + 1)
        except zlib.error:
            return None
        if not reader.eof or len(out) > LIMIT:
            return None
        data = reader.unused_data
        if not data or bits == GZIP and not any(data):
            return f"{len(out)} {zlib.crc32(out)}"
        if bits != GZIP:
            return None


def extremes(chance):
    """Sizes and distances around the limits of the format, and bytes that nothing can compress."""
    sizes = [*range(12), 257, 258, 259, 260, 32767, 32768, 32769, *range(65533, 65546), 66000, 131070, 131071, 200_000]
    for size in sizes:
        yield bytes(size)
        yield chance.randbytes(size)
        yield (b"ab" * size)[:size]

    yield from (bytes([byte]) for byte in range(256))
    start = chance.randbytes(300)
    yield from (start + bytes(between) + start for between in (32467, 32468, 32469))
    yield from (start + chance.randbytes(between) + start for between in (32467, 32468, 32469))
    # Many bytes that are common, so that there is nothing to find, and then each about 1.6 times as
    # rare as the one before. The best code for the last ones would be longer than 15 bits.
    counts = [300] * 128 + [144, 89, 55, 34, 21, 13, 8, 5, 3, 2, 1]
    skewed = [byte for byte, count in enumerate(counts) for _ in range(count)]
    chance.shuffle(skewed)
    yield bytes(skewed)
    # First nothing to find, and then a lot, and the other way round.
    yield chance.randbytes(70_000) + b"the same again, " * 5000
    yield b"the same again, " * 5000 + chance.randbytes(70_000)


def run(program, cases, *options):
    """What the program prints for files, each with a number that says what to do."""
    files = WORK / "fuzz.bin"
    files.write_bytes(b"".join(struct.pack("<IB", len(data), way) + data for data, way in cases))
    start = time.perf_counter()
    done = subprocess.run([program, files, str(LIMIT), *options], capture_output=True, text=True)
    took = time.perf_counter() - start
    files.unlink()
    printed = done.stdout.splitlines()
    assert done.returncode == 0, f"it stopped at file {len(printed)}: {done.stderr}"
    assert len(printed) == len(cases)
    return printed, took


def damaged(program, how_many):
    chance = random.Random(131)
    cases = []

    for _ in range(how_many // 20):
        bits = chance.choice([RAW, RAW, ZLIB, GZIP])
        good = compress(content(chance), bits, chance)
        if bits == GZIP and chance.random() < 0.3:
            good += compress(content(chance), bits, chance)
        cases += [(change(good, chance), bits) for _ in range(20)]

    ours, took = run(program, [(data, 0 if bits == RAW else 1) for data, bits in cases])

    for i, ((data, bits), one) in enumerate(zip(cases, ours)):
        theirs = expected(data, bits)
        same = one == theirs if theirs else one.isalpha()
        assert same, f"file {i} ({bits}): {one}, but zlib says {theirs}: {data.hex()}"

    kinds = collections.Counter(one if one.isalpha() else "right" for one in ours)
    print(f"{len(cases)} damaged files in {took:.1f} s, and always the same as zlib {zlib.ZLIB_RUNTIME_VERSION}:")
    print(", ".join(f"{count} {kind}" for kind, count in kinds.most_common()))


def compressed(program, how_many):
    """`zlib` and the program `gzip` have to read what we write. Our own reader has done so before."""
    chance = random.Random(132)
    files = [*extremes(chance), *(content(chance) for _ in range(how_many // 20))]
    cases = [(data, way) for way in (2, 3, 4, 5) for data in files]
    out = WORK / "fuzz.out"
    sizes, took = run(program, cases, "--out", out)
    packed = out.read_bytes()
    out.unlink()
    at = 0
    gzips = b""

    for i, ((data, way), size) in enumerate(zip(cases, map(int, sizes))):
        one = packed[at : at + size]
        at += size
        reader = zlib.decompressobj(GZIP if way < 4 else ZLIB)
        same = reader.decompress(one) == data and reader.eof and not reader.unused_data
        assert same, f"file {i} ({way}) comes out different: {data[:1000].hex()}"
        assert size <= len(data) + 5 * (len(data) // 65535 + 1) + 18, f"file {i} ({way}) got too large: {size}"
        gzips += one if way < 4 else b""

    assert at == len(packed)
    # Files of gzip in a row are one file with many parts.
    done = subprocess.run(["gzip", "-dc"], input=gzips, capture_output=True, check=True)
    assert done.stdout == b"".join(data for data, way in cases if way < 4), "gzip makes something else of them"
    print(f"{len(cases)} files compressed in {took:.1f} s, and zlib, gzip and our program read all of them")


def main():
    how_many = int(sys.argv[1]) if len(sys.argv) > 1 else 50_000
    WORK.mkdir(parents=True, exist_ok=True)
    program = WORK / "fuzz"
    subprocess.run([racing.NOZOMI, "build", HERE / "src/fuzz.nz", "-o", program], check=True)
    damaged(program, how_many)
    compressed(program, how_many)


main()
