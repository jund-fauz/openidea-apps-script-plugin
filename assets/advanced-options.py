"""Gives `optionalArgs` of the advanced services the parameters Google documents, from its public
discovery documents. Without them the types only say `object` or `Record<string, any>`.

Used by bundle-types.py. What already has parameters stays as it is.
"""
import json
import re
import urllib.request
from concurrent.futures import ThreadPoolExecutor

DIRECTORY = "https://www.googleapis.com/discovery/v1/apis"
# namespace of the types, and the API it has. Adsense, Content and Dfareporting are versions that Google shut down.
APIS = {
    "AdminDirectory": "admin/directory_v1",
    "AdminGroupsMigration": "groupsmigration/v1",
    "AdminGroupsSettings": "groupssettings/v1",
    "AdminLicenseManager": "licensing/v1",
    "AdminReports": "admin/reports_v1",
    "AdminReseller": "reseller/v1",
    "BigQuery": "bigquery/v2",
    "Calendar": "calendar/v3",
    "Classroom": "classroom/v1",
    "Docs": "docs/v1",
    "Drive": "drive/v2",
    "Drive_v3": "drive/v3",
    "DriveActivity": "driveactivity/v2",
    "Gmail": "gmail/v1",
    "People": "people/v1",
    "Sheets": "sheets/v4",
    "Slides": "slides/v1",
    "TagManager": "tagmanager/v2",
    "Tasks": "tasks/v1",
    "YouTube": "youtube/v3",
    "YouTubeAnalytics": "youtubeAnalytics/v2",
    "YoutubePartner": "youtubePartner/v1",
}
# not in the directory's list, but public
UNLISTED = {"youtubePartner/v1": "https://youtubepartner.googleapis.com/$discovery/rest?version=v1"}
HEAD = re.compile(r"^( *)(?:declare )?(?:namespace|interface) (\w+) \{$")
METHOD = re.compile(r"^( *)(\w+)\(")
OPTIONS = re.compile(r"\boptionalArgs: (?:object|Record<string, any>)")
LONGEST = 300


def get(url):
    request = urllib.request.Request(url, headers={"User-Agent": "bundle-types"})
    with urllib.request.urlopen(request, timeout=40) as response:
        return json.load(response)


def documents():
    urls = {f"{i['name']}/{i['version']}": i["discoveryRestUrl"] for i in get(DIRECTORY)["items"]} | UNLISTED
    with ThreadPoolExecutor(6) as pool:
        return dict(zip(APIS, pool.map(lambda api: get(urls[api]), APIS.values())))


def methods(resource, path=()):
    """The methods of a discovery document by lower-case path."""
    for name, method in resource.get("methods", {}).items():
        yield (*path, name.lower()), method
    for name, inner in resource.get("resources", {}).items():
        yield from methods(inner, (*path, name.lower()))


def type_of(parameter):
    kind = parameter.get("type")
    if "enum" in parameter:
        ty = " | ".join(json.dumps(v) for v in parameter["enum"])
    elif kind == "string" and parameter.get("format") in ("int64", "uint64"):
        ty = "number | string"
    else:
        ty = {"integer": "number", "number": "number", "boolean": "boolean", "string": "string"}.get(kind, "any")
    if parameter.get("repeated") and ty != "any":
        ty = f"{ty} | ({ty})[]" if "|" in ty else f"{ty} | {ty}[]"
    return ty


def description(parameter):
    text = re.sub(r"\s+", " ", parameter.get("description", "")).strip().replace("*/", "*\\/")
    if len(text) > LONGEST:
        # whole sentences, if there are any
        end = text.rfind(". ", 0, LONGEST)
        text = text[: end + 1] if end > 0 else text[: text.rfind(" ", 0, LONGEST)] + "..."
    return text


def options(method, positional, common, indent):
    """The type of `optionalArgs`. The parameters are there to be shown and completed: other keys and
    values are accepted as before, such as objects whose toString() Apps Script calls."""
    names = {n: p for n, p in method.get("parameters", {}).items() if n not in positional}
    names["fields"] = common["fields"]
    lines = ["{"]
    for name, parameter in sorted(names.items()):
        if text := description(parameter):
            lines.append(f"    /** {text} */")
        key = name if re.fullmatch(r"[A-Za-z_$][\w$]*", name) else json.dumps(name)
        lines.append(f"    {key}?: {type_of(parameter)};")
    lines.append("} | Record<string, any>")
    return f"\n{indent}".join(lines)


def with_options(text):
    found = {name: (dict(methods(d)), d["parameters"]) for name, d in documents().items()}
    lines = text.split("\n")
    scopes, filled, unknown = [], {}, set()
    at = 0
    while at < len(lines):
        line = lines[at]
        if head := HEAD.match(line):
            scopes = [s for s in scopes if s[0] < len(head[1])] + [(len(head[1]), head[2])]
        elif (method := METHOD.match(line)) and scopes and scopes[-1][1].endswith("Collection"):
            end = at
            while not lines[end].endswith(";"):
                end += 1
            signature = "\n".join(lines[at : end + 1])
            path = [name for indent, name in scopes if indent < len(method[1])]
            service = path[1] if len(path) > 1 else ""
            if OPTIONS.search(signature) and service in found:
                known, common = found[service]
                resources = [n.removesuffix("Collection").lower() for n in path[path.index("Collection") + 1 :]]
                name = "delete" if method[2] == "remove" else method[2].lower()
                if about := known.get((*resources, name)):
                    positional = re.findall(r"(\w+)\??:", signature[: OPTIONS.search(signature).start()])
                    row = next(l for l in lines[at : end + 1] if OPTIONS.search(l))
                    ty = options(about, positional, common, re.match(" *", row)[0])
                    if " & " in row[OPTIONS.search(row).end() :]:
                        ty = f"({ty})"
                    lines[at : end + 1] = OPTIONS.sub(lambda _: f"optionalArgs: {ty}", signature, count=1).split("\n")
                    end = at + signature.count("\n") + ty.count("\n")
                    filled[service] = filled.get(service, 0) + 1
                else:
                    unknown.add(".".join([service, *resources, method[2]]))
            at = end
        at += 1
    print(sum(filled.values()), "signatures have optional parameters now:", filled)
    if unknown:
        print("without documentation:", ", ".join(sorted(unknown)))
    return "\n".join(lines)
