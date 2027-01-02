#!/usr/bin/env python3
"""Generate a browser worker package from one restricted checked Project.

    python3 scripts/web_tasks/generate.py --project DIR --compiler BIN \
        --out NEWDIR --scratch DIR

This is an opt-in developer tool. The Project must use the six-line
`semaprax.project.v1` manifest. That schema requires a test module, so the
Project has exactly two sources: one entry source without `use` declarations,
and one test source. The entry `main` must fit `plan.py`. Every planned function
must be listed in `web_exports`.

The compiler reads a private copy below `--scratch`. Its graph and its Web
package come from the same closed entry file after checking the Project. `--scratch` and the parent of
`--out` must exist, and only the caller may write to them during the run.
`--out` must not exist. Nothing is written to it until every check has passed.

The output holds `manifest.mjs`, `bytes.mjs`, `pool.mjs`, `pool.d.ts` and
`worker.mjs`. Its digests bind these files to each other. They are not
signatures and do not authenticate the compiler.
"""

import sys

# Importing plan.py must not leave a cache directory in the source tree.
sys.dont_write_bytecode = True

import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from plan import PlanError, plan

HERE = Path(__file__).resolve().parent
RUNTIME_FILES = ("pool.mjs", "pool.d.ts", "worker.mjs")
TOOL_FILES = ("generate.py", "plan.py") + RUNTIME_FILES

MAX_MANIFEST_BYTES = 65_536
MAX_BYTES = 16 * 1024 * 1024
COMPILER_TIMEOUT_SECONDS = 300

MANIFEST_KEYS = ("schema", "name", "entry", "sources", "web_exports", "tests")
MODULE_LINE = re.compile(r"^module ([A-Za-z0-9_.-]+);$", re.MULTILINE)
USE_LINE = re.compile(r"^\s*use\s", re.MULTILINE)
SOURCE_PATH = re.compile(r"(?:[A-Za-z0-9_-][A-Za-z0-9_.-]*/)*[A-Za-z0-9_-][A-Za-z0-9_.-]*\.spx")
DIGEST = re.compile(r"sha256:[0-9a-f]{64}")

I32, I64 = 0x7F, 0x7E
# Checked arithmetic and contract failure. worker.mjs implements exactly these.
IMPORTS = {
    **{
        f"spx_{name}": ((I64, I64), (I64,)) for name in ("add", "sub", "mul", "div", "rem")
    },
    "spx_neg": ((I64,), (I64,)),
    "spx_contract_fail": ((I32,), ()),
}
TYPE, IMPORT, FUNCTION, GLOBAL, EXPORT, CODE = 1, 2, 3, 6, 7, 10


class GenerateError(Exception):
    """The Project, compiler output or output path is not admitted."""


def require(condition, message):
    if not condition:
        raise GenerateError(message)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def read_file(path, limit=MAX_BYTES):
    require(not path.is_symlink() and path.is_file(), f"not a regular file: {path}")
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    require(len(data) <= limit, f"file is too large: {path}")
    return data


def file_digest(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        while chunk := stream.read(1024 * 1024):
            digest.update(chunk)
    return digest.hexdigest()


def parse_json(data, what):
    def unique(pairs):
        value = dict(pairs)
        require(len(value) == len(pairs), f"{what} repeats a key")
        return value

    try:
        return json.loads(data.decode("utf-8"), object_pairs_hook=unique)
    except (ValueError, RecursionError) as error:
        raise GenerateError(f"{what} is not admitted JSON: {error}") from error


def parse_manifest(data):
    """Read the values of the closed six-line v1 form.

    The compiler checks the complete grammar when it builds the same bytes.
    """
    try:
        lines = data.decode("utf-8").split("\n")
    except UnicodeDecodeError as error:
        raise GenerateError("semaprax.toml is not UTF-8") from error
    require(
        len(lines) == len(MANIFEST_KEYS) + 1 and lines[-1] == "",
        "semaprax.toml must have the six assignments of semaprax.project.v1",
    )
    manifest = {}
    for key, line in zip(MANIFEST_KEYS, lines):
        prefix = f"{key} = "
        require(line.startswith(prefix), f"semaprax.toml must assign {key} here")
        value = parse_json(line[len(prefix) :].encode(), f"semaprax.toml {key}")
        if key in ("sources", "web_exports", "tests"):
            valid = type(value) is list and all(type(item) is str for item in value)
        else:
            valid = type(value) is str
        require(valid, f"semaprax.toml {key} has the wrong type")
        manifest[key] = value
    require(
        manifest["schema"] == "semaprax.project.v1", "only semaprax.project.v1 is supported"
    )
    require(
        len(manifest["sources"]) == 2 and len(manifest["tests"]) == 1,
        "the Project must have one entry source and one test source",
    )
    return manifest


def read_sources(project, manifest):
    """Return the source bytes by path, and the path of the entry source."""
    sources = {}
    modules = {}
    for name in manifest["sources"]:
        require(SOURCE_PATH.fullmatch(name) is not None, f"invalid source path: {name}")
        path = project / name
        require(
            path.resolve() == path and name not in sources,
            f"source path is an alias: {name}",
        )
        data = read_file(path)
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError as error:
            raise GenerateError(f"source is not UTF-8: {name}") from error
        declared = MODULE_LINE.findall(text)
        require(len(declared) == 1, f"source must declare one module: {name}")
        sources[name] = data
        modules[declared[0]] = name
    require(
        set(modules) == {manifest["entry"], manifest["tests"][0]},
        "sources must declare exactly the entry and test modules",
    )
    entry = modules[manifest["entry"]]
    require(
        USE_LINE.search(sources[entry].decode("utf-8")) is None,
        "the entry source must not have use declarations",
    )
    return sources, entry


def run_compiler(compiler, arguments, cwd):
    # No caller settings, credentials or search path reach the compiler.
    environment = {
        key: os.environ[key] for key in ("SYSTEMROOT", "WINDIR") if key in os.environ
    }
    command = f"semaprax {arguments[0]}"
    try:
        result = subprocess.run(
            [str(compiler), *arguments],
            cwd=cwd,
            env=environment,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=COMPILER_TIMEOUT_SECONDS,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise GenerateError(f"{command} did not complete: {error}") from error
    detail = result.stderr.decode("utf-8", "replace").strip()
    require(result.returncode == 0, f"{command} exited {result.returncode}: {detail}")
    require(len(result.stdout) <= MAX_BYTES, f"{command} output is too large")
    return result.stdout


class Reader:
    """Bounded cursor over one Wasm byte range."""

    def __init__(self, data):
        self.data = data
        self.at = 0

    def done(self):
        return self.at == len(self.data)

    def take(self, size):
        end = self.at + size
        require(end <= len(self.data), "Wasm module is truncated")
        part = self.data[self.at : end]
        self.at = end
        return part

    def byte(self):
        return self.take(1)[0]

    def u32(self):
        value = 0
        for shift in range(0, 35, 7):
            byte = self.byte()
            value |= (byte & 0x7F) << shift
            if not byte & 0x80:
                require(value < 2**32, "Wasm integer is out of range")
                return value
        raise GenerateError("Wasm integer is too long")

    def vector(self):
        return self.take(self.u32())

    def name(self):
        try:
            return self.vector().decode("utf-8")
        except UnicodeDecodeError as error:
            raise GenerateError("Wasm name is not UTF-8") from error


def wasm_exports(module):
    """Admit a memory-free scalar module and return its export signatures.

    This checks the module's interface. Function bodies are left to the
    compiler and to the browser's Wasm validation.
    """
    reader = Reader(module)
    require(reader.take(8) == b"\0asm\x01\0\0\0", "app.wasm is not a Wasm v1 module")
    sections = {}
    previous = 0
    while not reader.done():
        kind = reader.byte()
        # Refuses memory, tables, start functions, data and custom sections.
        require(
            kind in (TYPE, IMPORT, FUNCTION, GLOBAL, EXPORT, CODE),
            f"app.wasm has unsupported section {kind}",
        )
        require(kind > previous, "app.wasm sections are out of order")
        previous = kind
        sections[kind] = Reader(reader.vector())
    for kind in (TYPE, FUNCTION, EXPORT, CODE):
        require(kind in sections, f"app.wasm lacks section {kind}")

    section = sections[TYPE]
    types = []
    for _ in range(section.u32()):
        require(section.byte() == 0x60, "app.wasm has a non-function type")
        types.append((tuple(section.vector()), tuple(section.vector())))
    require(section.done(), "app.wasm type section has trailing bytes")

    def signature(index):
        require(index < len(types), "app.wasm has an invalid type index")
        return types[index]

    functions = []
    if IMPORT in sections:
        section = sections[IMPORT]
        seen = set()
        for _ in range(section.u32()):
            owner, name, kind = section.name(), section.name(), section.byte()
            require(
                owner == "env" and kind == 0 and name in IMPORTS and name not in seen,
                f"app.wasm has unsupported import {owner}.{name}",
            )
            seen.add(name)
            functions.append(signature(section.u32()))
            require(functions[-1] == IMPORTS[name], f"import {name} has the wrong type")
        require(section.done(), "app.wasm import section has trailing bytes")

    section = sections[FUNCTION]
    for _ in range(section.u32()):
        functions.append(signature(section.u32()))
    require(section.done(), "app.wasm function section has trailing bytes")

    section = sections[EXPORT]
    exports = {}
    for _ in range(section.u32()):
        name, kind, index = section.name(), section.byte(), section.u32()
        require(
            kind == 0 and index < len(functions) and name not in exports,
            f"app.wasm has unsupported export {name}",
        )
        exports[name] = functions[index]
    require(section.done(), "app.wasm export section has trailing bytes")
    return exports


def raw_symbol(stable_id):
    return "spx_scalar_" + stable_id.encode("utf-8").hex()


def check_package(package, module, manifest):
    """Check the Web manifest and return its scalar ABI by stable ID."""
    require(package.get("schema") == "semaprax.web.v4"
            and package.get("module") == manifest["entry"],
            "the Web package does not describe the entry module")
    require(package.get("capabilities") == [], "the Web package needs capabilities")
    require(DIGEST.fullmatch(package["graph_revision"]), "invalid module revision")
    rows = [row for row in package["artifacts"] if row["path"] == "app.wasm"]
    require(
        len(rows) == 1 and rows[0]["sha256"] == sha256(module),
        "app.wasm does not match its package digest",
    )
    abi = package["scalar_abi"]
    require(abi["schema"] == "semaprax.wasm-scalar.v1", "unsupported scalar ABI")
    functions = {row["stable_id"]: row for row in abi["functions"]}
    require(
        [row["stable_id"] for row in abi["functions"]] == sorted(manifest["web_exports"]),
        "the Web package does not match web_exports",
    )
    exports = wasm_exports(module)
    require(
        set(exports) == {raw_symbol(stable_id) for stable_id in functions},
        "app.wasm exports do not match web_exports",
    )
    return functions, exports


def bind_tasks(graph, functions, exports):
    """Replace each planned source name with its verified raw Wasm export."""
    planned = plan(graph)
    stable_ids = {}
    for node in graph["nodes"]:
        if node["kind"] != "function":
            continue
        # plan.py checks the task targets. Their callees must be pure as well.
        require(node["effects"] == [], f"function {node['name']} has effects")
        stable_ids[node["name"]] = node["id"]

    tasks = []
    for task in planned["tasks"]:
        stable_id = stable_ids[task["name"]]
        require(
            stable_id in functions,
            f"task target {task['name']} ({stable_id}) is not in web_exports",
        )
        row = functions[stable_id]
        symbol = raw_symbol(stable_id)
        arity = len(task["args"])
        require(
            row["wasm_export"] == symbol
            and row["parameters"] == ["i64"] * arity
            and row["result"] == "i64"
            and exports[symbol] == ((I64,) * arity, (I64,)),
            f"task target {task['name']} has a different Wasm signature",
        )
        tasks.append({"name": symbol, "args": task["args"]})
    return tasks, planned["join"]


def frozen(value):
    """Render JSON data as a deeply frozen JavaScript expression."""
    if type(value) is dict:
        fields = ",".join(f"{json.dumps(key)}:{frozen(item)}" for key, item in value.items())
        return f"Object.freeze({{{fields}}})"
    if type(value) is list:
        return f"Object.freeze([{','.join(map(frozen, value))}])"
    return json.dumps(value)


def write_output(out, files):
    """Create the fresh output. Remove only what this call created on failure."""
    try:
        out.mkdir()
    except OSError as error:
        raise GenerateError(f"cannot create output {out}: {error}") from error
    written = []
    try:
        for name, data in files.items():
            with (out / name).open("xb") as stream:
                written.append(out / name)
                stream.write(data)
    except BaseException:
        for path in written:
            path.unlink(missing_ok=True)
        try:
            out.rmdir()
        except OSError:
            pass  # A foreign file remains, so keep the directory.
        raise


def generate(project, compiler, out, scratch):
    # The Project loader refuses symlinked ancestors, for example macOS /tmp.
    project = Path(project).resolve(strict=True)
    compiler = Path(compiler).resolve(strict=True)
    scratch = Path(scratch).resolve(strict=True)
    out = Path(os.path.abspath(out))
    require(compiler.is_file(), f"compiler is not a file: {compiler}")
    require(scratch.is_dir(), f"scratch is not a directory: {scratch}")
    require(out.parent.is_dir(), f"output parent is not a directory: {out.parent}")
    require(not os.path.lexists(out), f"output already exists: {out}")

    tools = {name: read_file(HERE / name) for name in TOOL_FILES}
    manifest_bytes = read_file(project / "semaprax.toml", MAX_MANIFEST_BYTES)
    manifest = parse_manifest(manifest_bytes)
    sources, entry = read_sources(project, manifest)
    compiler_sha256 = file_digest(compiler)

    with tempfile.TemporaryDirectory(prefix="web-tasks-", dir=scratch) as private:
        private = Path(private)
        copy = private / "project"
        copy.mkdir()
        for name, data in {"semaprax.toml": manifest_bytes, **sources}.items():
            path = copy / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        web = private / "web"
        # Check the whole Project. Its linked Web route can omit main and
        # report the revision of the export closure alone. Build the closed
        # entry with the same exports so both artifacts also bind main.
        run_compiler(compiler, ["check", str(copy / "semaprax.toml")], copy)
        exports = [arg for identity in manifest["web_exports"] for arg in ("--export", identity)]
        run_compiler(compiler, ["build", str(copy / entry), "--target", "web",
                                *exports, "--output", str(web)], copy)
        graph_bytes = run_compiler(compiler, ["graph", str(copy / entry)], copy)
        module = read_file(web / "app.wasm")
        package_bytes = read_file(web / "semaprax.scalar-exports.json")
    require(file_digest(compiler) == compiler_sha256, "the compiler changed during the run")

    graph = parse_json(graph_bytes, "graph")
    package = parse_json(package_bytes, "Web manifest")
    try:
        functions, exports = check_package(package, module, manifest)
        tasks, join = bind_tasks(graph, functions, exports)
        require(graph["module"] == manifest["entry"], "the graph has a different module")
        graph_revision = graph["revision"]
        require(graph_revision == package["graph_revision"], "different entry graph revision")
    except (KeyError, TypeError, AttributeError) as error:
        raise GenerateError(f"compiler output has an unexpected shape: {error!r}") from error

    wasm_sha256 = sha256(module)
    # The module has no linear memory. This grants its code size per instance.
    memory_bytes = len(module)
    subject = {
        "schema": "semaprax.web-tasks.v1",
        "compiler_sha256": compiler_sha256,
        "tool_sha256": {name: sha256(data) for name, data in tools.items()},
        "manifest_sha256": sha256(manifest_bytes),
        "source_sha256": {name: sha256(data) for name, data in sources.items()},
        "graph_revision": graph_revision,
        "graph_sha256": sha256(graph_bytes),
        "web_manifest_sha256": sha256(package_bytes),
        "wasm_sha256": wasm_sha256,
        "memory_bytes": memory_bytes,
        "tasks": tasks,
        "join": join,
    }
    canonical = json.dumps(subject, sort_keys=True, separators=(",", ":")).encode()
    revision = "sha256:" + sha256(b"semaprax.web-tasks.revision.v1\0" + canonical)
    rendered = frozen(
        {
            "revision": revision,
            "wasmSha256": wasm_sha256,
            "memoryBytes": memory_bytes,
            "tasks": tasks,
            "join": join,
        }
    )
    encoded = base64.b64encode(module).decode("ascii")
    files = {name: tools[name] for name in RUNTIME_FILES}
    files["bytes.mjs"] = (
        "// Generated by scripts/web_tasks/generate.py. Do not edit.\n"
        f'export const WASM = Uint8Array.from(atob("{encoded}"), (c) => c.charCodeAt(0));\n'
    ).encode()
    files["manifest.mjs"] = (
        "// Generated by scripts/web_tasks/generate.py. Do not edit.\n"
        f"export const PLAN = {rendered};\n"
    ).encode()
    write_output(out, files)
    return revision


def main():
    parser = argparse.ArgumentParser(
        description="Generate a browser worker package from a restricted Project."
    )
    parser.add_argument("--project", required=True, help="directory with semaprax.toml")
    parser.add_argument("--compiler", required=True, help="semaprax executable")
    parser.add_argument("--out", required=True, help="new output directory")
    parser.add_argument("--scratch", required=True, help="existing private directory")
    options = parser.parse_args()
    try:
        revision = generate(
            options.project, options.compiler, options.out, options.scratch
        )
    except (GenerateError, PlanError, OSError) as error:
        print(f"web_tasks: {error}", file=sys.stderr)
        return 1
    print(f"generated {options.out} ({revision})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
