"""Joins @types/google-apps-script into the one file the plugin carries.

Usage: python assets/bundle-types.py <folder of @types/google-apps-script>
"""
import json
import pathlib
import re
import sys

source = pathlib.Path(sys.argv[1])
target = pathlib.Path(__file__).parent
REFERENCE = re.compile(r'^\s*/// <reference path="([^"]+)"\s*/>\s*$')
seen, out = set(), []


def add(file):
    """A file after the files it refers to, each once."""
    file = file.resolve()
    if file in seen:
        return
    seen.add(file)
    rest = []
    for line in file.read_text(encoding="utf-8").splitlines():
        reference = REFERENCE.match(line)
        if reference:
            add(file.parent / reference[1])
        else:
            rest.append(line.rstrip())
    out.append("\n".join(rest).strip())


add(source / "index.d.ts")
version = json.loads((source / "package.json").read_text(encoding="utf-8"))["version"]
notice = (source / "LICENSE").read_text(encoding="utf-8").strip().replace("*/", "")
text = f"/*\n@types/google-apps-script {version}, joined into one file.\n\n{notice}\n*/\n" + "\n".join(filter(None, out)) + "\n"
with open(target / "google-apps-script.d.ts", "w", encoding="utf-8", newline="\n") as f:
    f.write(text)
print(version, len(seen), "files", len(text.encode()), "bytes")
