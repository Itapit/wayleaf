#!/usr/bin/env python3
"""Collect the licences of everything inside Wayleaf.exe into one file:
   licences.py <target triple> <out file>"""
import json
import pathlib
import subprocess
import sys

target, out = sys.argv[1:]
meta = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--features", "heic", "--filter-platform", target]
    )
)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# Only what is linked in: not the tools that build or test it.
inside, todo = set(), [meta["resolve"]["root"]]
while todo:
    at = todo.pop()
    if at in inside:
        continue
    inside.add(at)
    todo += [d["pkg"] for d in nodes[at]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
inside.discard(meta["resolve"]["root"])

texts: dict[str, list[str]] = {}
names = []
for p in sorted((packages[i] for i in inside), key=lambda p: (p["name"], p["version"])):
    name = f"{p['name']} {p['version']}"
    names.append(f"{name}: {p['license'] or 'see its licence file'} {p['repository'] or ''}".rstrip())
    for file in sorted(pathlib.Path(p["manifest_path"]).parent.iterdir()):
        if file.is_file() and file.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")):
            text = file.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            texts.setdefault(text, []).append(name)

root = pathlib.Path(__file__).resolve().parent.parent
parts = [(root / "scripts/licences.txt").read_text(encoding="utf-8").strip(), "\n".join(names)]
for font in sorted((root / "src/site/fonts").glob("*.txt")):
    texts.setdefault(font.read_text(encoding="utf-8").strip(), []).append(f"font: {font.stem}")
parts += [f"{', '.join(who)}\n\n{text}" for text, who in texts.items()]
pathlib.Path(out).write_text(("\n\n" + "=" * 78 + "\n\n").join(parts) + "\n", encoding="utf-8")
print(f"{len(names)} packages, {len(texts)} licence texts")
