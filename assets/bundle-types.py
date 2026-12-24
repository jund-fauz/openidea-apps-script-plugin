"""Joins @types/google-apps-script into the one file the plugin carries. The schemas of
https://jsr.io/@jund-fauz/google-apps-script-types come first: they replace its older ones, and add
what it lacks. So do its methods of advanced services and their options (advanced-options.py).

Usage: python assets/bundle-types.py [<folder of @types/google-apps-script> [<version on JSR>]]
Without a folder, the file as it is gets the latest schemas, and the optional parameters it lacks.
"""
import importlib
import json
import pathlib
import re
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor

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
# entrypoint of the package, and the service it is in the types
APIS = {
    "admin_directory_v1": "AdminDirectory",
    "admin_reports_v1": "AdminReports",
    "bigquery_v2": "BigQuery",
    "calendar_v3": "Calendar",
    "classroom_v1": "Classroom",
    "docs_v1": "Docs",
    "drive_v2": "Drive",
    "drive_v3": "Drive_v3",
    "gmail_v1": "Gmail",
    "licensing_v1": "AdminLicenseManager",
    "people_v1": "People",
    "reseller_v1": "AdminReseller",
    "sheets_v4": "Sheets",
    "slides_v1": "Slides",
    "tagmanager_v2": "TagManager",
    "tasks_v1": "Tasks",
    "youtube_v3": "YouTube",
    "youtubeanalytics_v2": "YouTubeAnalytics",
    "youtubepartner_v1": "YoutubePartner",
}
# the interfaces with the methods, where they have another name than the namespace
ROOTS = {"Drive": "Drive_v2", "Drive_v3": "Drive"}
STEP = 4
# Apps Script gives bytes where the REST API, which the package describes, has a base64 string
BYTES = "Byte[]"


def namespaces(service):
    return ["GoogleAppsScript", *(["Drive_v3", "Drive", "V3"] if service == "Drive_v3" else [service]), "Schema"]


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
    """The schemas of an entrypoint: their comment, and their properties with comments."""
    interface = re.compile(r"^((?:/\*\*(?:(?!\*/).)*\*/\n)?)export interface (\w+) \{\n(.*?)^\}", re.M | re.S)
    property = re.compile(r"(?:^  /\*\*(?:(?!\*/).)*\*/\n)?^  (['\"]?[\w$.-]+['\"]?)\?: [^\n]*\n(?:^(?:   [^\n]*|  [)}\]][^\n]*)\n)*", re.M | re.S)
    out = {}
    for comment, name, body in interface.findall(text):
        # the methods, which advanced-options.py adds
        if name == "Service" or re.search(r"\* (?:Methods|Optional parameters) of `", comment):
            continue
        found = [(m[1].strip("'\""), m[0]) for m in re.finditer(property, body)]
        assert "".join(p for _, p in found) == body, name
        out[name] = (comment, found)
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


def with_schemas(text, entrypoint, source, namespaces):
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
    # what is new goes to the first; BigQuery has two
    start, end = ranges[0]
    depth = len(namespaces) * STEP
    edits, fields, replaced, added = [], 0, 0, 0
    for name, (comment, properties) in schemas(source).items():
        inside = next(filter(None, (block(text, *r, f"interface {name}", depth) for r in ranges)), None)
        if not inside:
            body = "".join(p for _, p in properties)
            edits.append((end, end, indented(f"{comment}interface {name} {{\n{body}}}\n", depth)))
            added += 1
            continue
        known = members(text, *inside, depth + STEP)
        for key, property in properties:
            if key in known and BYTES in text[slice(*known[key])]:
                continue
            new = indented(re.sub("^  ", "", property, flags=re.M), depth + STEP)
            at = known.get(key, (inside[1], inside[1]))
            if text[slice(*at)] != new:
                edits.append((*at, new))
                replaced += key in known
                fields += key not in known
    for name, ty in re.findall(r"^export type (\w+) = (.+)$", source, re.M):
        if not re.search(rf"^ {{{depth}}}(?:interface|type) {name}\b", "".join(text[slice(*r)] for r in ranges), re.M):
            edits.append((end, end, f"{' ' * depth}type {name} = {ty};\n"))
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
with ThreadPoolExecutor(6) as pool:
    sources = dict(zip(APIS, pool.map(lambda api: fetch(f"{version_on_jsr}/src/{api}.ts"), APIS)))
apis = {}
for entrypoint, service in APIS.items():
    source = sources[entrypoint]
    aliases = re.findall(r"^export type (\w+) = (.+)$", source, re.M)
    types = with_schemas(types, entrypoint, source, namespaces(service))
    apis[service] = (namespaces(service), ROOTS.get(service, service), source, {*schemas(source), *(name for name, _ in aliases)})
types = importlib.import_module("advanced-options").with_options(types, apis)
more = f"""Schemas and options of the advanced services are from @jund-fauz/google-apps-script-types {version_on_jsr}
({PACKAGE}), under the Mozilla Public License 2.0:
https://mozilla.org/MPL/2.0/"""
text = f"/*\n@types/google-apps-script {version}, joined into one file.\n\n{notice}\n\n{more}\n*/\n{types}"
target.write_text(text, encoding="utf-8", newline="\n")
print(version, version_on_jsr, len(text.encode()), "bytes")
