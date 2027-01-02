"""Emit an OpenAPI document for one verified SEMAPRAX Web deployment."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from render import render

MAX_BYTES = 16 * 1024 * 1024
PINS = re.compile(
    rb'export const projectionDigest = "(sha256:[0-9a-f]{64})";\n'
    rb'export const sourceDigest = "(sha256:[0-9a-f]{64})";\n\Z'
)


PROJECTED_READS = {"list", "page", "window", "detail"}


def inventory(api):
    """Expand the public inventory independently of schema rendering."""
    operations = {}

    def add(route, entity=None, *, head=False, guarded=False, field=None):
        path = route["guarded_path" if guarded else "path"]
        if entity is not None:
            path = path.replace("{entity}", entity["path"])
        if field is not None:
            path = path.replace("{field}", field)
        key = (path, "head" if head else route["method"].lower())
        if key in operations:
            raise ValueError("duplicate route")
        operations[key] = str(route["status"])

    for key, route in api["routes"].items():
        if "{entity}" in route["path"]:
            for entity in api["entities"]:
                # A projected entity publishes an allowlist of reads. A new
                # shared route stays out until it is reviewed here.
                if "projected" not in entity or key in PROJECTED_READS:
                    add(route, entity)
        else:
            add(route)
            if route.get("head"):
                add(route, head=True)
    for entity in api["entities"]:
        for action in entity["actions"]:
            add(action)
            add(action, guarded=True)
        for handler in entity.get("handlers", []):
            add(handler)
        for field in entity["fields"]:
            if field["type"] == "upload":
                add(api["uploads"]["download"], entity, field=field["name"])
    if "live" in api:
        add(api["live"])
    return operations


def check_handlers(api, doc):
    """Compare each declared route and its access with the published operation."""
    declared = [handler for entity in api["entities"] for handler in entity.get("handlers", [])]
    listed = [{key: handler[key] for key in ("id", "handler", "method", "path", "access", "action")}
              for handler in declared]
    if doc.get("x-semaprax-handlers", []) != listed:
        raise ValueError("handler inventory changed")
    published = sum("x-semaprax-handler" in operation
                    for methods in doc["paths"].values() for operation in methods.values())
    if published != len(declared):
        raise ValueError("unexpected handler")
    verifiers = set()
    for handler in declared:
        operation = doc["paths"][handler["path"]][handler["method"].lower()]
        security = []
        if handler["access"].startswith("verified:"):
            # A browser credential must never be an alternative here.
            scheme = "verified." + handler["access"].removeprefix("verified:")
            verifiers.add(scheme)
            security = [{scheme: []}]
            names = {parameter["name"] for parameter in operation["parameters"]}
            if (names & {"X-CSRF-Token", "X-Semaprax-Session"}
                    or operation["responses"].get("401")
                    != {"$ref": "#/components/responses/401-verified"}):
                raise ValueError("verified handler accepts browser credentials")
        elif handler["access"] != "public":
            security = [{"session": []}, {"hostSession": []}]
            if handler["method"] != "GET":
                security = [{"session": [], "csrfSeed": []}, {"hostSession": [], "hostCsrfSeed": []}]
        if (operation.get("security") != security
                or operation.get("x-semaprax-access", {}).get("caller") != handler["access"]
                or operation.get("x-semaprax-handler")
                != {key: handler[key] for key in ("id", "handler", "action")}):
            raise ValueError("handler access or identity changed")
    schemes = {name: scheme for name, scheme in doc["components"]["securitySchemes"].items()
               if name.startswith("verified.")}
    if set(schemes) != verifiers or any(
            (scheme["type"], scheme["scheme"]) != ("http", "bearer") for scheme in schemes.values()):
        raise ValueError("verifier inventory changed")


def check_projected(api, doc):
    """Compare each published row with its view and refuse any write schema."""
    projected = [entity for entity in api["entities"] if "projected" in entity]
    if doc.get("x-semaprax-projected", []) != [entity["path"] for entity in projected]:
        raise ValueError("projected inventory changed")
    schemas = doc["components"]["schemas"]
    for entity in projected:
        prefix = f"entity.{entity['path']}."
        view = [handler for handler in entity["handlers"] if handler["method"] == "GET"]
        if len(view) != 1 or view[0]["access"] != "projected":
            raise ValueError("projected entity without its view")
        names = {field["name"] for field in view[0]["response"]["fields"]}
        row = schemas[prefix + "Row"]
        if (set(row["properties"]) != names | {"id"} or set(row["required"]) != names | {"id"}
                or row.get("additionalProperties") is not False
                or set(schemas[prefix + "View"]["properties"]) != names):
            raise ValueError("projected row differs from its view")
        if prefix + "Create" in schemas or prefix + "Replace" in schemas:
            raise ValueError("projected entity has a write schema")


def check_document(api, projection, doc):
    if (doc["openapi"] != "3.1.0" or doc["x-semaprax-source"] != api["source_digest"]
            or doc["x-semaprax-projection"] != projection):
        raise ValueError("unexpected document binding")
    expected = inventory(api)
    seen = set()
    for path, methods in doc["paths"].items():
        for method, operation in methods.items():
            if method == "parameters":
                continue
            status = expected.pop((path, method), None)
            if not status or status not in operation["responses"]:
                raise ValueError("unexpected method, path or response")
            name = operation["operationId"]
            if not name or name in seen:
                raise ValueError("operation name collision")
            seen.add(name)
    if expected:
        raise ValueError("incomplete document")
    check_handlers(api, doc)
    check_projected(api, doc)


def generate(compiler, source, site, limit=MAX_BYTES, title=None):
    if not 1 <= limit <= MAX_BYTES:
        raise ValueError("invalid output budget")
    command = [str(Path(compiler).resolve(strict=True)), "webapp", str(Path(source).absolute())]
    directory = Path(site).absolute()

    def invoke(*args):
        return subprocess.run([*command, *args], stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL, check=True, timeout=30).stdout

    title_args = [] if title is None else ["--title", title]
    # Trust only the installed compiler and an immutable site. Read the
    # compiler-owned trailer as bytes. Never import or evaluate schema.js.
    invoke("--verify-site", str(directory), *title_args)
    with (directory / "schema.js").open("rb") as schema:
        schema.seek(-220, 2)
        pins = PINS.search(schema.read(220))
    if not pins:
        raise ValueError("unrecognized projection")
    projection, source_digest = (value.decode("ascii") for value in pins.groups())
    raw = invoke("--api", "--json")
    if len(raw) > MAX_BYTES:
        raise ValueError("inventory too large")
    api = json.loads(raw)
    if api["schema"] != "semaprax.webapp-api.v1" or api["source_digest"] != source_digest:
        raise ValueError("source changed")
    doc = render(api, projection)
    check_document(api, projection, doc)
    output = (json.dumps(doc, sort_keys=True, separators=(",", ":"), ensure_ascii=False,
                         allow_nan=False) + "\n").encode()
    if len(output) > limit:
        raise ValueError("document exceeds output budget")
    invoke("--verify-site", str(directory), *title_args)
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--title")
    parser.add_argument("--max-bytes", type=int, default=MAX_BYTES)
    parser.add_argument("source", type=Path)
    parser.add_argument("site", type=Path)
    args = parser.parse_args()
    try:
        output = generate(args.compiler, args.source, args.site, args.max_bytes, args.title)
    except (OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError) as error:
        reason = "check the compiler, source and generated site"
        if type(error) is ValueError:
            reason = str(error)
        parser.exit(1, f"Web OpenAPI refused: {reason}\n")
    sys.stdout.buffer.write(output)


if __name__ == "__main__":
    main()
