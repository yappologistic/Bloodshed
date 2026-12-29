#!/usr/bin/env python3
"""licences.py TARGET OUT: the licence text of every crate linked into the app, for one platform."""
import json
import pathlib
import subprocess
import sys

target, out = sys.argv[1], pathlib.Path(sys.argv[2])
root = pathlib.Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", target],
    cwd=root, check=True, stdout=subprocess.PIPE, text=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# Walk what the app links. Build scripts and tests stay on the build machine.
linked, todo = set(), [p["id"] for p in meta["packages"] if p["name"] == "bloodshed"]
while todo:
    here = todo.pop()
    if here in linked:
        continue
    linked.add(here)
    todo += [d["pkg"] for d in nodes[here]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]


def texts(package):
    folder = pathlib.Path(package["manifest_path"]).parent
    # A crate inside a larger repository keeps its licence at the top of that repository.
    for place in [folder, *list(folder.parents)[:3]]:
        found = sorted(f for f in place.iterdir() if f.is_file()
                       and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")))
        if found:
            return [f.read_text(encoding="utf-8", errors="replace").strip() for f in found]
        if (place / ".git").exists() or (place / ".cargo-ok").exists():
            break
    return []


groups, bare = {}, []
for package in sorted((packages[i] for i in linked), key=lambda p: (p["name"], p["version"])):
    if package["name"].startswith("bloodshed"):
        continue
    line = f'{package["name"]} {package["version"]} ({package.get("license") or "see text"})'
    for text in texts(package) or [None]:
        if text is None:
            bare.append(line)
        else:
            groups.setdefault(text, []).append(line)

for extra in sorted((root / "packaging/licences").glob("*.txt")):
    groups.setdefault(extra.read_text(encoding="utf-8").strip(), []).append(f"{extra.stem} runtime")

parts = ["Bloodshed is licensed under GPL-3.0-only. It contains the following software.\n"]
for text, users in groups.items():
    parts.append("=" * 90 + "\n" + "\n".join(users) + "\n" + "-" * 90 + "\n" + text + "\n")
if bare:
    parts.append("=" * 90 + "\nThese name a licence but ship no text of it:\n" + "\n".join(bare) + "\n")
out.write_text("\n".join(parts), encoding="utf-8", newline="\n")
print(f"{out}: {len(linked)} crates, {len(groups)} texts, {len(bare)} without a text")
