#!/usr/bin/env python3
"""Prints the notices of every library in the Mac app, which come along with it in its About window."""
import json, os, re, subprocess, sys
from pathlib import Path

NOTICE = re.compile(r"(licen[sc]e|copying|notice|third_party_notices|.*-licen[sc]e|ofl)[^/]*$", re.I)

data = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--format-version", "1",
    "--filter-platform", "aarch64-apple-darwin", "--features", sys.argv[1],
]))
packages = {p["id"]: p for p in data["packages"]}
uses = {n["id"]: n["deps"] for n in data["resolve"]["nodes"]}

inside, queue = set(), [data["resolve"]["root"]]
while queue:
    at = queue.pop()
    # Macros and build scripts only help to build it.
    if at in inside or any("proc-macro" in t["kind"] for t in packages[at]["targets"]):
        continue
    inside.add(at)
    queue += [d["pkg"] for d in uses[at] if any(k["kind"] is None for k in d["dep_kinds"])]

shared = {}
for package in sorted((packages[i] for i in inside), key=lambda p: p["name"]):
    if package["source"] is None:
        continue
    folder = Path(package["manifest_path"]).parent
    files = [Path(d, f) for d, _, names in os.walk(folder) for f in sorted(names) if NOTICE.match(f)]
    # Where there is a choice, MIT is the shortest.
    mit = [f for f in files if "mit" in f.name.lower()]
    if mit and " AND " not in package["license"]:
        files = mit
    # A repository with many packages has one notice for all of them.
    if package["source"].startswith("git+"):
        top = next(p for p in folder.parents if (p / "LICENSE").exists())
        files += [f for f in (top / "LICENSE", top / "THIRD_PARTY_NOTICES.md") if f.exists()]
    if not files:
        sys.exit(f"{package['name']} has no notice. Its license is {package['license']}.")
    for file in files:
        text = file.read_text(errors="replace").strip()
        shared.setdefault(" ".join(text.split()), (text, []))[1].append(package["name"])

print("Tables Canvas is a fork of Tables by Taylor Otwell.\n\nIt contains the libraries below.")
for text, names in sorted(shared.values(), key=lambda s: s[1][0]):
    print(f"\n\n{', '.join(dict.fromkeys(names))}\n\n{text}")
