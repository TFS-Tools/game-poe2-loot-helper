"""Collects the licence texts of everything inside the exe into native/app/licenses.txt.

Run it again after a change to the dependencies: python scripts/licenses.py
"""
import json, pathlib, subprocess

root = pathlib.Path(__file__).resolve().parent.parent
native = root / "native"
target = "x86_64-pc-windows-msvc"

meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--filter-platform", target], cwd=native, capture_output=True, check=True).stdout)
folders = {(p["name"], p["version"]): (pathlib.Path(p["manifest_path"]).parent, p["license"], p["source"]) for p in meta["packages"]}
tree = subprocess.run(["cargo", "tree", "-p", "companion", "-e", "normal", "--prefix", "none", "--target", target], cwd=native, capture_output=True, check=True, text=True).stdout

texts = {}  # licence text -> names; many libraries share one text
missing = []
for line in sorted(set(tree.splitlines())):
    parts = line.split()
    if len(parts) < 2 or (parts[0], parts[1].lstrip("v")) not in folders:
        continue
    folder, licence, source = folders[parts[0], parts[1].lstrip("v")]
    if source is None:
        continue
    name = f"{parts[0]} {parts[1]} ({licence})"
    files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(("license", "licence", "copying", "notice")))
    # "MIT OR Apache-2.0": the shorter MIT text is enough.
    mit = [f for f in files if "mit" in f.name.lower()]
    if not files:
        missing.append(name)
    for f in (mit if mit and " AND " not in (licence or "") else files):
        texts.setdefault(f.read_text("utf-8", "replace").strip(), set()).add(name)

out = ["PoE2 Build Companion uses the work of these projects. Thank you!", ""]
own = {
    "Path of Building (PoE2) and the libraries it contains": root / "vendor/PathOfBuilding-PoE2/LICENSE.md",
    "pathofexile-dat: how the game's files are read": root / "native/pictures/pathofexile-dat.txt",
}
lua = next(f for (n, _), (f, _, _) in folders.items() if n == "luajit-src")
own["LuaJIT"] = lua / "luajit2/COPYRIGHT"
line = "=" * 100
for name, file in own.items():
    out += [line, name, line, "", file.read_text("utf-8", "replace").strip(), ""]
for text, names in sorted(texts.items(), key=lambda t: sorted(t[1])):
    out += [line, *sorted(names), line, "", text, ""]
if missing:
    out += [line, "Without a licence file of their own; the licence is in the brackets:", *missing, line]
(native / "app/licenses.txt").write_text("\n".join(out).replace("\r", "") + "\n", "utf-8", newline="\n")
print(len(texts), "texts;", "without a file:", ", ".join(missing) or "none")
