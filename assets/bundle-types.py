"""Joins @types/google-apps-script into the one file the plugin carries. The schemas of
https://jsr.io/@jund-fauz/google-apps-script-types come first: they replace its older ones, and add
what it lacks. Optional parameters of advanced services are from Google (advanced-options.py).

Usage: python assets/bundle-types.py [<folder of @types/google-apps-script> [<version on JSR>]]
Without a folder, the file as it is gets the latest schemas, and the optional parameters it lacks.
"""
import importlib
import json
import pathlib
import re
import sys
import urllib.request

source = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else None
target = pathlib.Path(__file__).parent / "google-apps-script.d.ts"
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
# Apps Script gives bytes where the REST API, which the package describes, has a base64 string
KEPT = {("FileContentHintsThumbnail", "image")}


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


def members(text, start, end, depth):
    """The properties in this part of the text: each name, and where it is, with its comment."""
    head = re.compile(rf"^ {{{depth}}}['\"]?([\w$.-]+)['\"]?\??:", re.M)
    out = {}
    while found := head.search(text, start, end):
        # up to the `;` that isn't inside of an object type
        stop = found.end()
        while True:
            stop = text.index(";\n", stop) + 2
            if text.count("{", found.end(), stop) == text.count("}", found.end(), stop):
                break
        out[found[1]] = (start, stop)
        start = stop
    return out


def with_schemas(text, entrypoint, namespaces):
    """The types with the schemas of the entrypoint. What only the types have stays as it is."""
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
    edits, fields, replaced, added = [], 0, 0, 0
    for name, (comment, properties) in schemas(fetch(f"{version_on_jsr}/src/{entrypoint}.ts")).items():
        inside = block(text, start, end, f"interface {name}", depth)
        if not inside:
            body = "".join(p for _, p in properties)
            edits.append((end, end, indented(f"{comment}interface {name} {{\n{body}}}\n", depth)))
            added += 1
            continue
        known = members(text, *inside, depth + STEP)
        for key, property in properties:
            if (name, key) in KEPT and key in known:
                continue
            new = indented(re.sub("^  ", "", property, flags=re.M), depth + STEP)
            at = known.get(key, (inside[1], inside[1]))
            if text[slice(*at)] != new:
                edits.append((*at, new))
                replaced += key in known
                fields += key not in known
    # from the end, so that the positions hold; those at the same place in their order
    for at, to, new in reversed(sorted(edits, key=lambda e: e[:2])):
        text = text[:at] + new + text[to:]
    print(entrypoint, added, "schemas and", fields, "fields added,", replaced, "replaced")
    return text


version_on_jsr = sys.argv[2] if len(sys.argv) > 2 else json.loads(fetch("meta.json"))["latest"]
if source:
    add(source / "index.d.ts")
    types = "\n".join(filter(None, out)) + "\n"
    version = json.loads((source / "package.json").read_text(encoding="utf-8"))["version"]
    notice = (source / "LICENSE").read_text(encoding="utf-8").strip().replace("*/", "")
else:
    header, types = target.read_text(encoding="utf-8").split("\n*/\n", 1)
    version, notice = re.match(r"/\*\n\S+ (\S+), joined into one file\.\n\n(.*)\n\n[^\n]*@jund-fauz/", header, re.S).groups()
for entrypoint, namespaces in SCHEMAS.items():
    types = with_schemas(types, entrypoint, namespaces)
types = importlib.import_module("advanced-options").with_options(types)
more = f"""The schemas of Sheets and Drive are from @jund-fauz/google-apps-script-types {version_on_jsr}
({PACKAGE}), under the Mozilla Public License 2.0:
https://mozilla.org/MPL/2.0/"""
text = f"/*\n@types/google-apps-script {version}, joined into one file.\n\n{notice}\n\n{more}\n*/\n{types}"
target.write_text(text, encoding="utf-8", newline="\n")
print(version, version_on_jsr, len(text.encode()), "bytes")
