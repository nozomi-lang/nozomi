import collections
import pathlib
import sys

text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8").lower()
counts = collections.Counter(text.split())
top = sorted(counts.items(), key=lambda pair: (-pair[1], pair[0]))[:20]
for word, n in top:
    print(f"{n:7d}  {word}")
