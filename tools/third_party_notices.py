"""Write THIRD_PARTY_NOTICES.md: the licences of every library that goes into the program.

Usage: python tools/third_party_notices.py [--check]

With --check nothing is written, and it fails when the file is not up to date.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

from check_licenses import allowed

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "THIRD_PARTY_NOTICES.md"
IS_NOTICE = re.compile(r"(licen[cs]e|copying|copyright|notice|unlicense|third.party)", re.I)
HEADER = """# Third-party notices

chess-pdf-pgn is distributed under the [MIT licence](LICENSE). The program contains the libraries below, under their own licences.
When a library offers a choice with MIT, MIT is the one used here.

The program also contains the standard library of Rust, copyright (c) The Rust Project Contributors, under MIT or Apache-2.0: see its
[copyright page](https://github.com/rust-lang/rust/blob/master/COPYRIGHT).

It also contains [ONNX Runtime](https://github.com/microsoft/onnxruntime) 1.31, copyright (c) Microsoft Corporation, under the
[MIT licence](https://github.com/microsoft/onnxruntime/blob/v1.31.0/LICENSE), with its own
[third-party notices](https://github.com/microsoft/onnxruntime/blob/v1.31.0/ThirdPartyNotices.txt).

The download for Windows also has the libraries of Visual C++ (`msvcp140*.dll`, `vcruntime140*.dll`), copyright (c) Microsoft
Corporation, which are [made to be handed out](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files) with
programs, and `DirectML.dll` 1.15.4, copyright (c) Microsoft Corporation, under the
[licence of DirectML](https://www.nuget.org/packages/Microsoft.AI.DirectML/1.15.4/License), which allows it to go with a program.

This file is written by `tools/third_party_notices.py`. Do not edit it by hand.
"""


def shipped() -> list[dict]:
    """The libraries inside the program: not the ones that only build or test it."""
    options = ["--all-features", "--locked", "--manifest-path", str(ROOT / "Cargo.toml")]
    run = lambda *command: subprocess.run([*command, *options], check=True, capture_output=True).stdout.decode("utf-8")
    packages = json.loads(run("cargo", "metadata", "--format-version", "1"))["packages"]
    # unlike the metadata, the tree tells what a library uses from what only its build uses
    tree = run("cargo", "tree", "-e", "normal", "--target", "all", "--prefix", "none", "--format", "{p}")
    found = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    inside = (p for p in packages if (p["name"], "v" + p["version"]) in found and (p["source"] or "").startswith("registry"))
    return sorted(inside, key=lambda p: (p["name"], p["version"]))


def notices(package: dict) -> list[Path]:
    """The licence files, also the ones of code that the library took from others."""
    folder = Path(package["manifest_path"]).parent
    files = [f for f in folder.rglob("*") if f.is_file() and (f.suffix.lower() in {"", ".md", ".txt"} or f.name.upper().startswith("LICEN"))
             and any(IS_NOTICE.search(part) for part in f.relative_to(folder).parts)]
    # offered as a choice: MIT is enough
    if any("MIT" in f.name.upper() for f in files) and re.search(r"MIT OR|OR MIT", package["license"].replace("/", " OR ")):
        files = [f for f in files if not re.search(r"apache|unlicense|copying", f.name, re.I)]
    # as text: Windows compares paths without looking at capitals, and the order would change with the system
    return sorted(files, key=lambda f: f.as_posix())


def build() -> str:
    out, groups, missing = [HEADER], {}, []
    packages = shipped()
    out.append("Libraries from [crates.io](https://crates.io), the public registry of Rust libraries:\n\n| Library | Version | Licence | Source |\n|---|---|---|---|\n" + "\n".join(
        f"| [{p['name']}](https://crates.io/crates/{p['name']}) | {p['version']} | {p['license']} | {p['repository'] or ''} |"
        for p in packages) + "\n")
    for p in packages:
        if not allowed(p["license"] or "unknown"):
            sys.exit(f"not allowed: {p['name']}: {p['license']}")
        # some libraries leave the file out, and another one of the same project has it
        same = [q for q in packages if q["repository"] and q["repository"] == p["repository"] and q["license"] == p["license"]]
        files, owner = next(((f, q) for q in [p, *same] if (f := notices(q))), ([], p))
        if not files:
            missing.append(p["name"])
        for f in files:
            text = "\n".join(line.rstrip() for line in f.read_text(encoding="utf-8").strip().splitlines())
            where = f.relative_to(Path(owner["manifest_path"]).parent).as_posix()
            groups.setdefault(text, []).append(f"{p['name']} {p['version']} (`{where}`{'' if owner is p else ' of ' + owner['name']})")
    if missing:
        sys.exit(f"no licence file: {', '.join(missing)}")
    for text, users in groups.items():
        out.append(f"## {', '.join(users)}\n\n```text\n{text}\n```\n")
    return "\n".join(out)


def main() -> int:
    text = build()
    if "--check" in sys.argv[1:]:
        current = OUTPUT.read_text(encoding="utf-8") if OUTPUT.exists() else ""
        print("up to date" if current == text else "THIRD_PARTY_NOTICES.md is out of date: run tools/third_party_notices.py")
        return int(current != text)
    OUTPUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"{OUTPUT.name} written")
    return 0


if __name__ == "__main__":
    sys.exit(main())
