"""Writes THIRD-PARTY-LICENSES.txt: every component inside the published programs, with its license.

Run it after changing dependencies. `--check` only compares, and fails if the file is out of date.
A license that is not in ALLOWED stops the script, so that nobody ships it without having looked at it.
Needs `npm ci` in apps/desktop first.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD-PARTY-LICENSES.txt"
EXTRA = ROOT / "scripts" / "licenses"
TARGET = "x86_64-pc-windows-msvc"
# In order of preference where a component offers a choice.
ALLOWED = ["MIT", "MIT-0", "Zlib", "Unlicense", "BSD-3-Clause", "Apache-2.0", "Unicode-3.0", "CC0-1.0", "MPL-2.0"]
MISSING = {"alloc-stdlib": "alloc-stdlib.txt", "webview2-com": "webview2-com.txt", "webview2-com-sys": "webview2-com.txt",
           "@tauri-apps/plugin-dialog": "tauri-plugins.txt"}
LICENSE_FILE = re.compile(r"(licen[sc]e|copying|notice|unlicense)", re.I)


def run(*args):
    return subprocess.run(args, cwd=ROOT, check=True, capture_output=True, text=True, encoding="utf-8").stdout


def clean(text):
    lines = [line.rstrip() for line in text.replace("\r", "").replace("\ufeff", "").split("\n")]
    return "\n".join(lines).strip("\n")


MARKS = {
    "Apache-2.0": r"Apache License\s+Version 2\.0",
    "MIT": r"Permission is hereby granted, free of\s+charge",
    "MIT-0": r"MIT No Attribution",
    "Zlib": r"provided 'as-is'",
    "Unlicense": r"free and unencumbered software",
    "BSD-3-Clause": r"Redistribution and use in source and binary forms",
    "Unicode-3.0": r"UNICODE LICENSE V3",
    "CC0-1.0": r"CC0 1\.0 Universal|Creative Commons",
    "MPL-2.0": r"Mozilla Public License",
}


def choose(expression, name, shipped):
    """The licenses that apply: one of each OR group, all of an AND. Prefers those whose text is there."""
    chosen = []
    for part in re.split(r"\s+AND\s+", expression.replace("(", "").replace(")", "")):
        options = [o.strip() for o in re.split(r"\s+OR\s+|/", part)]
        fit = [a for a in ALLOWED if a in options]
        if not fit:
            sys.exit(f"{name}: the license '{expression}' has not been reviewed")
        best = next((a for a in fit if a in shipped), fit[0])
        if best not in chosen:
            chosen.append(best)
    return chosen


def kinds(text):
    return {k for k, m in MARKS.items() if re.search(m, text)}


def texts(folder, expression, name):
    """The chosen licenses, and the files about them. Files of an unknown kind are kept, to leave nothing out."""
    files = sorted(
        (f for f in folder.rglob("*") if f.is_file() and len(f.relative_to(folder).parts) <= 2
         and LICENSE_FILE.search(f.relative_to(folder).as_posix()) and f.suffix.lower() not in (".rs", ".js", ".html", ".json", ".toml")),
        key=lambda f: f.relative_to(folder).as_posix().lower())
    found = [t for t in (clean(f.read_text(encoding="utf-8", errors="replace")) for f in files) if t]
    if name in MISSING and not any(map(kinds, found)):
        found += [clean((EXTRA / MISSING[name]).read_text(encoding="utf-8"))]
    licenses = choose(expression, name, set().union(*map(kinds, found)))
    kept = [t for t in found if not kinds(t) or kinds(t) & set(licenses)]
    absent = set(licenses) - set().union(*map(kinds, kept))
    if absent:
        sys.exit(f"{name}: no text of {', '.join(sorted(absent))} found in {folder}")
    return licenses, list(dict.fromkeys(kept))


def rust():
    tree = run("cargo", "tree", "--locked", "-p", "pathrescue-desktop", "-p", "pathrescue-cli", "-e", "normal,no-proc-macro",
               "--target", TARGET, "--prefix", "none", "--format", "{p}")
    used = {tuple(line.split(" ")[:2]) for line in tree.splitlines() if line.strip()}
    meta = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET))
    for p in meta["packages"]:
        if (p["name"], "v" + p["version"]) in used and p["source"]:
            yield p["name"], p["version"], p["license"], p["repository"] or "", Path(p["manifest_path"]).parent


def npm():
    app = ROOT / "apps" / "desktop"
    todo, seen = list(json.loads((app / "package.json").read_text(encoding="utf-8"))["dependencies"]), set()
    while todo:
        name = todo.pop()
        if name in seen:
            continue
        seen.add(name)
        folder = app / "node_modules" / name
        p = json.loads((folder / "package.json").read_text(encoding="utf-8"))
        todo += p.get("dependencies", {})
        repo = p.get("repository", "")
        url = repo.get("url", "") if isinstance(repo, dict) else repo
        yield name, p["version"], p["license"], re.sub(r"^git\+|\.git$", "", url), folder


def others():
    sqlite = next(p for p in json.loads(run("cargo", "metadata", "--locked", "--format-version", "1"))["packages"]
                  if p["name"] == "libsqlite3-sys")
    header = (Path(sqlite["manifest_path"]).parent / "sqlite3" / "sqlite3.h").read_text(encoding="utf-8")
    version = re.search(r'#define SQLITE_VERSION\s+"([^"]+)"', header).group(1)
    mit = clean((ROOT / "LICENSE").read_text(encoding="utf-8")).split("\n\n", 2)[2]
    read = lambda n: clean((EXTRA / n).read_text(encoding="utf-8"))
    yield "SQLite", version, "Public domain", "https://sqlite.org/copyright.html", \
        "The authors of SQLite have dedicated its source code to the public domain."
    yield "Rust standard library", "", "MIT (chosen from MIT OR Apache-2.0)", "https://github.com/rust-lang/rust", \
        f"MIT License\n\nCopyright (c) The Rust Project Contributors\n\n{mit}"
    yield "Microsoft WebView2 loader", "", "BSD-3-Clause", "https://www.nuget.org/packages/Microsoft.Web.WebView2", \
        read("webview2-sdk.txt")
    yield "NSIS (installer only)", "", "Zlib, bzip2 and CPL-1.0 with exception", "https://nsis.sourceforge.io", read("nsis.txt")


def build():
    rows, bodies = [], {}
    for name, version, expression, url, folder in sorted([*rust(), *npm()], key=lambda x: (x[0].lower(), x[1])):
        licenses, found = texts(folder, expression, name)
        note = " AND ".join(licenses)
        if note != expression:
            note += f" (chosen from {expression})"
        rows.append((name, version, note, url))
        for t in found:
            bodies.setdefault(t, []).append(f"{name} {version}")
    count = len(rows)
    for name, version, note, url, text in others():
        rows.append((name, version, note, url))
        bodies.setdefault(text, []).append(f"{name} {version}".strip())
    out = [
        "THIRD-PARTY LICENSES",
        "",
        "PathRescue itself is under the MIT license, see LICENSE. The published programs also contain the",
        "components below. This file is written by scripts/third-party-licenses.py, do not edit it.",
        "",
        "Components under MPL-2.0 are used unchanged. Their source code is available at the address given and at",
        "https://crates.io/crates/<name>/<version>.",
        "",
        "The Microsoft Edge WebView2 Runtime is not included. It is part of Windows 11 or installed by Microsoft's",
        "own setup under Microsoft's terms.",
        "",
        f"COMPONENTS ({count} packages and {len(rows) - count} others)",
        "",
    ]
    for name, version, note, url in rows:
        out += [f"- {name} {version}".rstrip() + f": {note}" + (f"\n  {url}" if url else "")]
    for text, users in bodies.items():
        out += ["", "=" * 100, "", "Applies to: " + ", ".join(users), "", text]
    return "\n".join(out) + "\n"


text = build()
if "--check" in sys.argv:
    if not OUT.exists() or OUT.read_text(encoding="utf-8").replace("\r", "") != text:
        sys.exit("THIRD-PARTY-LICENSES.txt is out of date. Run: python scripts/third-party-licenses.py")
    print("THIRD-PARTY-LICENSES.txt is up to date")
else:
    OUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {OUT.name}, {len(text) // 1024} KB")
