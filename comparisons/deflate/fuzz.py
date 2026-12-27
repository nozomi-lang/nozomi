#!/usr/bin/env python3
"""Checks with many small files at random that our program and `zlib` agree.

    cargo build --release
    python3 comparisons/deflate/fuzz.py [HOW_MANY]

First it damages compressed files. Both have to refuse the same ones, and make the same of the
others. Then our program compresses files, and `zlib`, `gzip` and our program have to read them.
Last come pictures, for
which there is a slow reader and writer here. The files are the same each time. What it makes is in `target/comparisons/deflate`.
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


MARK = b"\x89PNG\r\n\x1a\n"
# How many numbers a pixel has in a file, for each of its colour types.
NUMBERS = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}


def part(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def guess(filter, left, above, corner):
    if filter == 4:
        by_distance = lambda one: abs(left + above - corner - one)
        # `min` takes the first of those that are as near.
        return min((left, above, corner), key=by_distance)
    return (0, left, above, (left + above) // 2)[filter]


def filtered(line, above, filter, bytes_each, sign):
    """Applies a filter to a row with sign -1, and takes it back with 1."""
    out = bytearray()
    known = out if sign == 1 else line
    for i, byte in enumerate(line):
        left, corner = (known[i - bytes_each], above[i - bytes_each]) if i >= bytes_each else (0, 0)
        out.append((byte + sign * guess(filter, left, above[i], corner)) % 256)
    return bytes(out)


def draw(chance):
    """A PNG with random filters, and what has to come out: the size, bytes for a pixel, and pixels."""
    kind = chance.choice(list(NUMBERS))
    each = NUMBERS[kind]
    width, height = chance.choice([1, 2, 3, chance.randint(4, 40)]), chance.randint(1, 12)
    palette = chance.randbytes(3 * chance.randint(1, 256))
    # Close to each other, as in a picture, or from anywhere.
    most = chance.choice([3, 40, 256])
    pixels = bytes(chance.randrange(len(palette) // 3 if kind == 3 else most) for _ in range(width * height * each))
    rows, above = b"", bytes(width * each)
    for at in range(0, len(pixels), width * each):
        line, filter = pixels[at : at + width * each], chance.randrange(5)
        rows += bytes([filter]) + filtered(line, above, filter, each, -1)
        above = line

    one_by_one = [pixels[at : at + each] for at in range(0, len(pixels), each)]
    parts = [part(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, kind, 0, 0, 0))]
    clear = b""

    if kind == 3:
        parts.append(part(b"PLTE", palette))
        clear = chance.choice([b"", chance.randbytes(chance.randint(1, len(palette) // 3))])
        alpha = [clear[i : i + 1] or b"\xff" for i in range(256)]
        one_by_one = [palette[3 * i : 3 * i + 3] + (alpha[i] if clear else b"") for (i,) in one_by_one]
        each = 4 if clear else 3
    elif kind in (0, 2) and chance.random() < 0.5:
        color = chance.choice(one_by_one)
        clear = b"".join(bytes([0, number]) for number in color)
        one_by_one = [one + (b"\0" if one == color else b"\xff") for one in one_by_one]
        each += 1

    if clear:
        parts.append(part(b"tRNS", clear))
    if chance.random() < 0.3:
        parts.append(part(b"tEXt", b"Title\0a picture"))

    packed = zlib.compress(rows, chance.randrange(10))
    cut = chance.randrange(len(packed) + 1)
    parts += [part(b"IDAT", one) for one in chance.choice([[packed], [packed[:cut], packed[cut:]]])]
    pixels = b"".join(one_by_one)
    return MARK + b"".join(parts + [part(b"IEND", b"")]), f"{width} {height} {each} {zlib.crc32(pixels)}"


def undraw(data):
    """Reads a PNG that our program wrote: the size, bytes for a pixel, and pixels."""
    assert data[:8] == MARK
    at, parts = 8, []
    while at < len(data):
        (size,) = struct.unpack_from(">I", data, at)
        parts.append((data[at + 4 : at + 8], data[at + 8 : at + 8 + size]))
        assert data[at : at + 12 + size] == part(*parts[-1])
        at += 12 + size
    assert [kind for kind, _ in parts] == [b"IHDR", b"IDAT", b"IEND"]
    width, height, bits, kind, *rest = struct.unpack(">IIBBBBB", parts[0][1])
    assert (bits, rest) == (8, [0, 0, 0])
    rows, row = zlib.decompress(parts[1][1]), width * NUMBERS[kind]
    assert len(rows) == (row + 1) * height
    pixels, above = b"", bytes(row)
    for at in range(0, len(rows), row + 1):
        above = filtered(rows[at + 1 : at + 1 + row], above, rows[at], NUMBERS[kind], 1)
        pixels += above
    return width, height, NUMBERS[kind], pixels


def damage(data, chance):
    """Changes a PNG anywhere, or a single part of it, which then has the right checksum."""
    if chance.random() < 0.3:
        return change(data, chance)
    at, parts = 8, []
    while at < len(data):
        (size,) = struct.unpack_from(">I", data, at)
        parts.append((data[at + 4 : at + 8], data[at + 8 : at + 8 + size]))
        at += 12 + size
    i = chance.randrange(len(parts))
    kind, inside = parts[i]
    match chance.randrange(8):
        case 0:
            del parts[i]
        case 1:
            parts.insert(chance.randrange(len(parts)), parts[i])
        case 2 if kind == b"IDAT":
            # The rows with another filter, or a few bytes more or less.
            try:
                inside = zlib.compress(change(zlib.decompress(inside), chance))
            except zlib.error:
                pass
            parts[i] = kind, inside
        case _:
            parts[i] = kind, change(inside, chance)
    return MARK + b"".join(part(*one) for one in parts)


def pictures(program, how_many):
    chance = random.Random(133)
    drawn = [draw(chance) for _ in range(how_many // 50)]
    damaged = [damage(data, chance) for data, _ in drawn for _ in range(10)]
    ours, took = run(program, [(data, 6) for data in [data for data, _ in drawn] + damaged])

    for i, ((data, wanted), one) in enumerate(zip(drawn, ours)):
        assert one == wanted, f"picture {i}: {one}, but it is {wanted}: {data.hex()}"

    kinds = collections.Counter(one if one.isalpha() else "right" for one in ours[len(drawn) :])
    print(f"{len(ours)} pictures in {took:.1f} s: all {len(drawn)} good ones are right, and of the damaged ones")
    print(", ".join(f"{count} {kind}" for kind, count in kinds.most_common()))

    cases = []
    for _ in range(how_many // 100):
        size = width, height, each = chance.randint(1, 40), chance.randint(1, 12), chance.randint(1, 4)
        most = chance.choice([1, 9, 256])
        pixels = bytes(chance.randrange(most) for _ in range(width * height * each))
        cases += [(struct.pack("<IIB", *size) + pixels, way) for way in (7, 8)]

    out = WORK / "fuzz.out"
    sizes, _ = run(program, cases, "--out", out)
    written = out.read_bytes()
    out.unlink()
    at = 0

    for (data, _), size in zip(cases, map(int, sizes)):
        width, height, each, pixels = undraw(written[at : at + size])
        assert struct.pack("<IIB", width, height, each) + pixels == data
        at += size

    assert at == len(written)
    print(f"{len(cases)} pictures written, and all are right")


def main():
    how_many = int(sys.argv[1]) if len(sys.argv) > 1 else 50_000
    WORK.mkdir(parents=True, exist_ok=True)
    program = WORK / "fuzz"
    subprocess.run([racing.NOZOMI, "build", HERE / "src/fuzz.nz", "-o", program], check=True)
    damaged(program, how_many)
    compressed(program, how_many)
    pictures(program, how_many)


main()
