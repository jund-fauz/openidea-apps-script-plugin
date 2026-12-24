"""Joins what ES2025 adds to TypeScript's own libraries into the one file the plugin carries, as the
TypeScript of the language server may be older than 6.0, which has them.

Usage: python assets/bundle-es2025.py <folder of the typescript package, 6.0 or newer>
"""
import pathlib
import re
import sys

lib = pathlib.Path(sys.argv[1]) / "lib"
target = pathlib.Path(__file__).parent / "es2025.d.ts"
REFERENCE = re.compile(r'^/// <reference lib="es2025\.(\w+)" />$', re.M)
LICENSE = re.compile(r"/\*!.*?\*/", re.S)

parts = REFERENCE.findall((lib / "lib.es2025.d.ts").read_text(encoding="utf-8"))
license, module, scripts = "", "", []
for part in parts:
    text = (lib / f"lib.es2025.{part}.d.ts").read_text(encoding="utf-8").replace("\r\n", "\n")
    license = LICENSE.search(text)[0]
    text = re.sub(r"^/// <reference .*\n", "", LICENSE.sub("", text), flags=re.M).strip()
    if re.search(r"^export \{\};", text, re.M):
        # the file is a module because of this one, so the others go in `declare global`
        assert not module, part
        module = text
    else:
        scripts.append(re.sub(r"^declare ", "", text, flags=re.M))
assert module and len(parts) > 3, parts
body = "\n\n".join(scripts)
body = "\n".join("    " + line if line else line for line in body.split("\n"))
out = f"{license}\n// lib.es2025.*.d.ts of TypeScript, joined by assets/bundle-es2025.py\n\n{module}\n\ndeclare global {{\n{body}\n}}\n"
target.write_text(out, encoding="utf-8", newline="\n")
print(", ".join(parts), len(out))
