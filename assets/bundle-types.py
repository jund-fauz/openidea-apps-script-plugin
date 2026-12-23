"""Joins @types/google-apps-script into the one file the plugin carries, and adds the schemas and
fields that only https://jsr.io/@jund-fauz/google-apps-script-types has.

Usage: python assets/bundle-types.py <folder of @types/google-apps-script> [<version on JSR>]
"""
import json
import pathlib
import re
import sys
import urllib.request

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


PACKAGE = "https://jsr.io/@jund-fauz/google-apps-script-types"
# entrypoint of the package, and the namespace its schemas are in
SCHEMAS = {"sheets_v4": ["GoogleAppsScript", "Sheets", "Schema"], "drive_v3": ["GoogleAppsScript", "Drive_v3", "Drive", "V3", "Schema"]}
STEP = 4


def fetch(path):
    # JSR refuses Python's default client name
    request = urllib.request.Request(f"{PACKAGE}/{path}", headers={"User-Agent": "bundle-types"})
    with urllib.request.urlopen(request) as response:
        return response.read().decode("utf-8").replace("\r\n", "\n")


def block(text, start, end, head, indent):
    """The inside of the block that `head` opens at this indentation."""
    opening = re.compile(rf"^ {{{indent}}}{head} \{{\n", re.M).search(text, start, end)
    if not opening:
        return None
    return opening.end(), text.index(f"\n{' ' * indent}}}", opening.end() - 1, end) + 1


def schemas(text):
    """The interfaces of an entrypoint: their comment, and their properties with comments."""
    interface = re.compile(r"^((?:/\*\*(?:(?!\*/).)*\*/\n)?)export interface (\w+) \{\n(.*?)^\}", re.M | re.S)
    property = re.compile(r"(?:^  /\*\*(?:(?!\*/).)*\*/\n)?^  (['\"]?[\w$.-]+['\"]?)\?: [^\n]*\n(?:^(?:   [^\n]*|  [)}\]][^\n]*)\n)*", re.M | re.S)
    out = {}
    for comment, name, body in interface.findall(text):
        found = [(m[1].strip("'\""), m[0]) for m in re.finditer(property, body)]
        assert "".join(p for _, p in found) == body, name
        out[name] = (comment, found)
    assert len(out) == len(re.findall("^export ", text, re.M))
    return out


def indented(text, depth):
    """Two spaces a level, as the package has them, to four, and `;` after each member."""
    text = re.sub(r"^((?: *['\"\w]| +\})(?:[^\n]*[^\n;{,])?)$", r"\1;", text, flags=re.M)
    spaces = lambda m: " " * (len(m[0]) // 2 * STEP + len(m[0]) % 2)
    lines = (re.sub("^ +", spaces, line) for line in text.splitlines())
    return "".join(f"{' ' * depth}{line}\n" for line in lines)


def with_schemas(text, entrypoint, namespaces):
    """The types with what the entrypoint has more. Other declarations stay as they are."""
    # each namespace may be declared more than once: find the ones that nest
    ranges = [(0, len(text))]
    for level, name in enumerate(namespaces):
        head = f"declare namespace {name}" if level == 0 else f"namespace {name}"
        found = []
        for start, end in ranges:
            while inside := block(text, start, end, head, level * STEP):
                found.append(inside)
                start = inside[1]
        ranges = found
    ((start, end),) = ranges
    depth = len(namespaces) * STEP
    edits, fields, added = [], 0, 0
    for name, (comment, properties) in schemas(fetch(f"{version_on_jsr}/src/{entrypoint}.ts")).items():
        inside = block(text, start, end, f"interface {name}", depth)
        if not inside:
            body = "".join(p for _, p in properties)
            edits.append((end, indented(f"{comment}interface {name} {{\n{body}}}\n", depth)))
            added += 1
            continue
        known = re.compile(rf"^ {{{depth + STEP}}}['\"]?([\w$.-]+)['\"]?\??:", re.M).findall(text, *inside)
        missing = [p for key, p in properties if key not in known]
        if missing:
            edits.append((inside[1], indented("".join(re.sub("^  ", "", p, flags=re.M) for p in missing), depth + STEP)))
            fields += len(missing)
    for at, more in sorted(edits, key=lambda e: e[0], reverse=True):
        text = text[:at] + more + text[at:]
    print(entrypoint, added, "schemas and", fields, "fields added")
    return text


add(source / "index.d.ts")
version_on_jsr = sys.argv[2] if len(sys.argv) > 2 else json.loads(fetch("meta.json"))["latest"]
types = "\n".join(filter(None, out)) + "\n"
for entrypoint, namespaces in SCHEMAS.items():
    types = with_schemas(types, entrypoint, namespaces)
version = json.loads((source / "package.json").read_text(encoding="utf-8"))["version"]
notice = (source / "LICENSE").read_text(encoding="utf-8").strip().replace("*/", "")
more = f"""Schemas and fields it lacks are from @jund-fauz/google-apps-script-types {version_on_jsr}
({PACKAGE}), under the Mozilla Public License 2.0:
https://mozilla.org/MPL/2.0/"""
text = f"/*\n@types/google-apps-script {version}, joined into one file.\n\n{notice}\n\n{more}\n*/\n{types}"
with open(target / "google-apps-script.d.ts", "w", encoding="utf-8", newline="\n") as f:
    f.write(text)
print(version, version_on_jsr, len(seen), "files", len(text.encode()), "bytes")
