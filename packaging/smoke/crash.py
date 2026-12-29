"""crash.py REPORT.ips: says why a macOS program died and what the thread at fault was doing."""
import json
import sys

text = open(sys.argv[1], encoding="utf-8").read().split("\n", 1)[1]
report = json.loads(text)
print(report.get("exception"), report.get("termination"), report.get("asi"))
images = report["usedImages"]
for number, thread in enumerate(report["threads"]):
    if not thread.get("triggered"):
        continue
    print(f"thread {number} {thread.get('name') or thread.get('queue') or ''}")
    for frame in thread["frames"][:40]:
        place = images[frame["imageIndex"]].get("name", "?")
        print(f"  {place}  {frame.get('symbol', hex(frame['imageOffset']))}")
