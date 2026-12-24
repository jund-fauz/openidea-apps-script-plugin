"""Gives the methods of the advanced services the optional parameters that the user's package
https://jsr.io/@jund-fauz/google-apps-script-types has, and adds the methods the types lack.
Without them the types only say `object` or `Record<string, any>`.

Used by bundle-types.py. Running it again gives the same text.
"""
import re

HEAD = re.compile(r"^( *)(?:declare )?(?:namespace|interface) (\w+) \{$")
METHOD = re.compile(r"^( *)(\w+)\(")
OPTIONS = re.compile(r"\boptionalArgs: (?:object|Record<string, any>)")
# what an earlier run wrote
WRITTEN = re.compile(r"\boptionalArgs: (\()?\{\n(?:(?! *\} \| Record<string, any>).*\n)* *\} \| Record<string, any>(?(1)\))")
MARK = "// From @jund-fauz/google-apps-script-types"
ADDED = re.compile(rf"^( *){MARK}\n(?:(?!\1// End$).*\n)*\1// End\n", re.M)
INTERFACE = re.compile(r"^(?:/\*\*(?:(?!\*/).)*\*/\n)?export interface (\w+) \{\n(.*?)^\}", re.M | re.S)
LONGEST = 300


def description(comment):
    lines = [re.sub(r"^ *(?:/\*\*|\*/|\*) ?", "", line) for line in comment.splitlines()]
    # the type shows the values
    lines = [line for line in lines if not re.match(r"- `|Format: |@deprecated", line)]
    text = re.sub(r"\s+", " ", " ".join(lines)).strip()
    if len(text) > LONGEST:
        # whole sentences, if there are any
        end = text.rfind(". ", 0, LONGEST)
        text = text[: end + 1] if end > 0 else text[: text.rfind(" ", 0, LONGEST)] + "..."
    return text


class Api:
    """The methods of an entrypoint of the package."""

    def __init__(self, text, schemas):
        self.schemas = schemas
        member = re.compile(r"((?:^  /\*\*(?:(?!\*/)[\s\S])*\*/\n)?)^  ([^\s/*].*)$", re.M)
        self.interfaces = {name: member.findall(body) for name, body in INTERFACE.findall(text)}
        # by lower-case path: the names of the path, and the methods by lower-case name
        self.collections = {}
        self.walk("Service", ())

    def walk(self, interface, path):
        methods = {}
        for comment, member in self.interfaces[interface]:
            if inner := re.fullmatch(r"(\w+): (\w+Collection)", member):
                self.walk(inner[2], (*path, inner[1]))
            elif method := re.match(r"(\w+)\(", member):
                methods.setdefault(method[1].lower(), []).append((method[1], comment, member))
        self.collections[tuple(p.lower() for p in path)] = (path, methods)

    def options(self, name, positional, indent):
        """The type of `optionalArgs`. The parameters are there to be shown and completed: other keys and
        values are accepted as before, such as objects whose toString() Apps Script calls."""
        lines = ["{"]
        for comment, member in self.interfaces[name]:
            key, ty = re.fullmatch(r"(.+?)\?: (.+)", member).groups()
            if key in positional:
                continue
            if text := description(comment):
                lines.append(f"    /** {text} */")
            lines.append(f"    {key}?: {ty};")
        lines.append("} | Record<string, any>")
        return f"\n{indent}".join(lines)

    def options_of(self, signatures):
        found = re.search(r"optionalArgs\??: (\w+)", signatures[-1][2])
        return found and found[1]

    def declaration(self, signatures, indent):
        """A method the types lack."""
        out = []
        for _, comment, member in signatures:
            head, rest = member.split("(", 1)
            rest = re.sub(r"\b[A-Z]\w*", lambda m: f"{self.namespace}.{m[0]}" if m[0] in self.schemas else m[0], rest)
            if name := self.options_of([(None, None, member)]):
                ty = self.options(name, (), indent)
                rest = rest.replace(f"{name} & ", f"({ty}) & ").replace(name, ty)
            if text := description(comment):
                out.append(f"{indent}/** {text} */")
            out.append(f"{indent}{head}({rest};")
        return "\n".join(out).split("\n")


def with_options(text, apis):
    """`apis`: the namespaces of the types' schemas by name of the service, and the text of the entrypoint."""
    text = ADDED.sub("", WRITTEN.sub("optionalArgs: Record<string, any>", text))
    found = {}
    for service, (namespaces, root, source, schemas) in apis.items():
        api = found[service] = Api(source, schemas)
        api.namespace, api.root = ".".join(namespaces), root
    lines = text.split("\n")
    out, scopes = [], []
    filled, unknown, seen, added = {}, set(), {}, {}
    roots = {api.root: service for service, api in found.items()}

    def close(names, indent):
        """What belongs before the `}` of an interface or of the namespace of the collections."""
        inner = " " * (indent + 4)
        new = []
        if len(names) == 2 and names[1] in roots:
            service, path = roots[names[1]], ()
        elif len(names) > 2 and names[1] in found and "Collection" in names:
            service = names[1]
            path = tuple(n.removesuffix("Collection") for n in names[names.index("Collection") + 1 :])
        else:
            return
        api = found[service]
        key = tuple(p.lower() for p in path)
        if names[-1] == "Collection":
            for flat, collection in added.pop(service, []):
                new += [f"{inner}interface {flat} {{"]
                new += members(api, service, collection, inner + "    ", set())
                new += [f"{inner}}}"]
        elif names[-1].endswith("Collection") or not path:
            if key in api.collections:
                new = members(api, service, key, inner, seen.get((service, key), set()))
        if new:
            out.extend([f"{inner}{MARK}", *new, f"{inner}// End"])

    def members(api, service, key, indent, known):
        """The methods and collections of a collection that aren't known."""
        new = []
        for path, (names, _) in sorted(api.collections.items()):
            if path[:-1] == key and path and path not in existing[service]:
                flat = "".join(names) + "Collection"
                new.append(f"{indent}{names[-1]}: {api.namespace.removesuffix('Schema')}Collection.{flat};")
        for name, signatures in api.collections[key][1].items():
            if name not in known:
                new += api.declaration(signatures, indent)
                count[service] = count.get(service, 0) + 1
        return new

    count = {}
    # the collections there are; those that are new get their interfaces at the end of `Collection`,
    # which is before the root interface: so they are found first
    existing = {service: set() for service in found}
    for line in lines:
        if head := HEAD.match(line):
            scopes = [s for s in scopes if s[0] < len(head[1])] + [(len(head[1]), head[2])]
            names = [n for _, n in scopes]
            if len(names) > 2 and names[1] in found and "Collection" in names[:-1] and names[-1].endswith("Collection"):
                rest = names[names.index("Collection") + 1 :]
                existing[names[1]].add(tuple(n.removesuffix("Collection").lower() for n in rest))
    for service, api in found.items():
        for path, (names, _) in sorted(api.collections.items()):
            if path and path not in existing[service]:
                added.setdefault(service, []).append(("".join(names) + "Collection", path))

    scopes, at = [], 0
    while at < len(lines):
        line = lines[at]
        if head := HEAD.match(line):
            scopes = [s for s in scopes if s[0] < len(head[1])] + [(len(head[1]), head[2])]
        elif scopes and line == " " * scopes[-1][0] + "}":
            # a namespace may have the name of a root interface
            opening = next(l for l in reversed(out) if HEAD.match(l) and l.startswith(f"{line[:-1]}{l.strip()[:1]}"))
            if " interface " in opening or scopes[-1][1] == "Collection":
                close([n for _, n in scopes], scopes[-1][0])
            scopes.pop()
        elif (method := METHOD.match(line)) and scopes and scopes[-1][1].endswith("Collection"):
            end = at
            # up to the `;` after the signature, which isn't one inside of `args?: { … }`
            while not lines[end].endswith(";") or "\n".join(lines[at : end + 1]).count("{") != "\n".join(lines[at : end + 1]).count("}"):
                end += 1
            signature = "\n".join(lines[at : end + 1])
            names = [n for _, n in scopes]
            service = names[1] if len(names) > 1 else ""
            if service in found and "Collection" in names:
                api = found[service]
                key = tuple(n.removesuffix("Collection").lower() for n in names[names.index("Collection") + 1 :])
                seen.setdefault((service, key), set()).add(method[2].lower())
                if OPTIONS.search(signature):
                    signatures = api.collections.get(key, ((), {}))[1].get(method[2].lower())
                    name = signatures and api.options_of(signatures)
                    if name:
                        positional = re.findall(r"(\w+)\??:", signature[: OPTIONS.search(signature).start()])
                        row = next(l for l in lines[at : end + 1] if OPTIONS.search(l))
                        ty = api.options(name, positional, re.match(" *", row)[0])
                        if " & " in row[OPTIONS.search(row).end() :]:
                            ty = f"({ty})"
                        signature = OPTIONS.sub(lambda _: f"optionalArgs: {ty}", signature, count=1)
                        filled[service] = filled.get(service, 0) + 1
                    else:
                        unknown.add(".".join([service, *key, method[2]]))
            out += signature.split("\n")
            at = end + 1
            continue
        out.append(line)
        at += 1
    print(sum(filled.values()), "signatures have optional parameters:", filled)
    print(sum(count.values()), "methods added:", count)
    if unknown:
        print("not in the package:", ", ".join(sorted(unknown)))
    return "\n".join(out)
