"""Fail when a dependency has a licence outside the allowed list.

Usage: python tools/check_licenses.py [path/to/Cargo.toml]
"""

import json
import re
import subprocess
import sys

ALLOWED = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unlicense", "Unicode-3.0", "0BSD", "CC0-1.0",
           "CDLA-Permissive-2.0"}


def allowed(expression: str) -> bool:
    """Evaluate an SPDX expression: every side of AND, and one side of OR, must be allowed."""
    tokens = re.findall(r"\(|\)|[^\s()]+", expression.replace("/", " OR "))

    def either() -> bool:
        ok = both()
        while tokens and tokens[0] == "OR":
            tokens.pop(0)
            ok = both() or ok
        return ok

    def both() -> bool:
        ok = single()
        while tokens and tokens[0] == "AND":
            tokens.pop(0)
            ok = single() and ok
        return ok

    def single() -> bool:
        token = tokens.pop(0)
        if token == "(":
            ok = either()
            tokens.pop(0)
            return ok
        if tokens and tokens[0] == "WITH":
            del tokens[:2]
        return token in ALLOWED

    return either()


def main() -> int:
    command = ["cargo", "metadata", "--format-version", "1", "--all-features"]
    if len(sys.argv) > 1:
        command += ["--manifest-path", sys.argv[1]]
    packages = json.loads(subprocess.run(command, check=True, capture_output=True).stdout)["packages"]
    bad = [p for p in packages if not allowed(p["license"] or "unknown")]
    for p in bad:
        print(f"not allowed: {p['name']} {p['version']}: {p['license']}")
    print(f"{len(packages)} packages checked, {len(bad)} not allowed")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
