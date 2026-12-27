"""The same as timed.nz, with the gzip that Python comes with."""

import gzip, sys, time, zlib

with open(sys.argv[1], "rb") as file:
    packed = file.read()

times = []
for _ in range(int(sys.argv[2])):
    start = time.perf_counter_ns()
    out = gzip.decompress(packed)
    times.append(time.perf_counter_ns() - start)

print(len(out), zlib.crc32(out))
print(*times, sep="\n")
