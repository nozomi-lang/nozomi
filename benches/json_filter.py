import json
import pathlib
import sys

for line in pathlib.Path(sys.argv[1]).read_text(encoding="utf-8").splitlines():
    event = json.loads(line)
    if event["level"] == "error" and event["latency_ms"] >= 250:
        print(event["id"], event["service"], event["latency_ms"])
