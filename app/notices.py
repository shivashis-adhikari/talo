#!/usr/bin/env python3
"""Collects the licences of everything that ships inside TALO into THIRD-PARTY.txt.

Run it after changing a dependency: python3 app/notices.py
"""
import json, pathlib, re, subprocess

here = pathlib.Path(__file__).parent
root = here.parent
run = lambda *a: subprocess.run(a, cwd=root, check=True, capture_output=True, text=True).stdout


def texts(folder):
    names = ("licen", "copying", "notice", "unlicense")
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.lower().startswith(names)]
    return [t for f in files if (t := f.read_text(errors="replace").strip())]


# The one package that ships without its licence file. The text is from github.com/microsoft/fluentui-system-icons
mit = next(t for t in texts(root / "ui/node_modules/react") if t.startswith("MIT License"))
missing = {"@fluentui/svg-icons": [re.sub(r"Copyright.*", "Copyright (c) 2020 Microsoft Corporation", mit, count=1)]}

found = []  # name, version, licence, home, texts

meta = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked"))
crates = {p["id"]: p for p in meta["packages"]}
links = {n["id"]: n["deps"] for n in meta["resolve"]["nodes"]}
todo, seen = [i for i, p in crates.items() if p["name"] == "talo"], set()
while todo:
    at = todo.pop()
    if at in seen:
        continue
    seen.add(at)
    todo += [d["pkg"] for d in links[at] if any(k["kind"] is None for k in d["dep_kinds"])]
for p in (crates[i] for i in seen):
    if p["source"]:
        home = p["repository"] or f"https://crates.io/crates/{p['name']}"
        found.append((p["name"], p["version"], p["license"] or "see below", home, texts(pathlib.Path(p["manifest_path"]).parent)))

folders = run("npm", "--prefix", "ui", "ls", "--omit=dev", "--all", "--parseable").split("\n")[1:]
for folder in {*filter(None, folders), str(root / "ui/node_modules/@fluentui/svg-icons")}:
    p = json.loads((pathlib.Path(folder) / "package.json").read_text())
    home = p.get("repository") or p.get("homepage") or f"https://www.npmjs.com/package/{p['name']}"
    home = home["url"] if isinstance(home, dict) else home
    found.append((p["name"], p["version"], p.get("license", "see below"), home, texts(pathlib.Path(folder)) or missing.get(p["name"], [])))

assert len(found) > 100, "the list of dependencies looks incomplete"
found.sort(key=lambda f: f[0].lower())
shared = {}  # the same text is printed once
for name, version, _, _, all_texts in found:
    for t in all_texts:
        shared.setdefault(" ".join(t.split()), (t, []))[1].append(f"{name} {version}")

out = ["TALO includes the work of many other people. This lists each part, its licence and where its source is.\n"]
out += [f"{n} {v}\n  {l}\n  {h}" for n, v, l, h, _ in found]
for t, users in shared.values():
    out.append("\n" + "=" * 100 + "\n" + ", ".join(users) + "\n" + "-" * 100 + "\n" + t)
(here / "THIRD-PARTY.txt").write_text("\n".join(out) + "\n")
print(len(found), "parts;", len([f for f in found if not f[4]]), "without a licence file:", ", ".join(f[0] for f in found if not f[4]))
