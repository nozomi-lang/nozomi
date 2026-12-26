import pathlib
import sys

for line in pathlib.Path(sys.argv[1]).read_text(encoding="utf-8").splitlines():
    if "ERROR: upstream timeout" in line:
        print(line)
