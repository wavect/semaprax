"""Bounded live library discovery and capability vocabulary observations."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
CATALOG = ROOT / "std/catalog.json"
SOURCE = ROOT / "std/int-decimal/src/decimal.spx"
IDS = (
    "std.int.decimal.digit",
    "std.int.decimal.digits",
    "std.int.decimal.valid",
    "std.int.decimal.compare",
    "std.int.decimal.subtract",
)
MAX_OUTPUT = 4 * 1024 * 1024


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def file_digest(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate JSON key")
        result[key] = value
    return result


def parse(data):
    require(len(data) <= MAX_OUTPUT, "JSON too large")
    return json.loads(
        data,
        object_pairs_hook=unique,
        parse_constant=lambda _: (_ for _ in ()).throw(
            ValueError("invalid JSON constant")
        ),
    )


def run(command, work, env):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        proc = subprocess.run(
            [str(x) for x in command],
            cwd=work,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            timeout=30,
        )
        require(out.tell() <= MAX_OUTPUT and err.tell() <= 65536, "output limit")
        out.seek(0)
        err.seek(0)
        return proc.returncode, out.read(), err.read()


def catalog_rows(catalog):
    require(
        type(catalog) is dict and type(catalog.get("modules")) is list, "catalog shape"
    )
    entries = {}
    for module in catalog["modules"]:
        require(
            type(module) is dict and type(module.get("declarations")) is list,
            "catalog module",
        )
        for declaration in module["declarations"]:
            require(type(declaration) is dict, "catalog declaration")
            if declaration.get("id") in IDS:
                identity = declaration["id"]
                require(
                    identity not in entries
                    and module.get("module") == "std.int.decimal",
                    "ambiguous catalog ID",
                )
                entries[identity] = (module, declaration)
    require(set(entries) == set(IDS), "selected catalog inventory incomplete")
    return entries


def expected_help(module, declaration):
    for name in ("dependency", "required_profile"):
        require(type(module.get(name)) is str and module[name], "catalog prerequisite")
    require(
        type(declaration.get("id")) is str
        and type(declaration.get("head")) is list
        and all(type(line) is str for line in declaration["head"]),
        "catalog head",
    )
    return (
        declaration["id"]
        + "\ndependency "
        + module["dependency"]
        + "\nprofile "
        + module["required_profile"]
        + "\n"
        + "".join(line + "\n" for line in declaration["head"])
    ).encode()


def validate_doc(doc, entries):
    require(
        type(doc) is dict
        and doc.get("schema") == "semaprax.doc.v1"
        and doc.get("module") == "std.int.decimal"
        and type(doc.get("declarations")) is list,
        "checked document shape",
    )
    for identity, (_, expected) in entries.items():
        found = [
            row
            for row in doc["declarations"]
            if type(row) is dict and row.get("id") == identity
        ]
        require(len(found) == 1, "checked document identity")
        row = found[0]
        signature = '@id("' + identity + '")\n' + "\n".join(expected["head"]) + "\n"
        require(
            row.get("kind") == expected["kind"]
            and row.get("name") == expected["name"]
            and row.get("persistent") is True
            and row.get("signature") == signature
            and row.get("description") == expected["description"],
            "catalog document mismatch",
        )
        facts = row.get("facts")
        require(type(facts) is list, "document facts")
        values = {}
        for fact in facts:
            require(
                type(fact) is dict
                and type(fact.get("label")) is str
                and type(fact.get("values")) is list
                and fact["label"] not in values,
                "document fact",
            )
            values[fact["label"]] = fact["values"]
        require(
            values.get("Effects", []) == expected["effects"]
            and len(values.get("Requires", [])) == expected["requires"]
            and len(values.get("Ensures", [])) == expected["ensures"],
            "catalog facts mismatch",
        )


def source(permits, effects, body):
    return (
        "module audit;\n"
        + ("permit { " + ", ".join(permits) + " }\n" if permits else "")
        + '@id("app.main") fn main() -> i64'
        + (" uses { " + ", ".join(effects) + " }" if effects else "")
        + " { "
        + body
        + " }\n"
    ).encode()


def check_result(status, output, error):
    require(
        status in (0, 1) and not error and output.endswith(b"\n"),
        "compiler check process",
    )
    rows = [parse(line) for line in output.splitlines()]
    require(rows and all(type(row) is dict for row in rows), "check rows")
    footer = [row for row in rows if "status" in row]
    diagnostics = [row for row in rows if "status" not in row]
    require(
        all(
            type(row.get("code")) is str and row.get("severity") in ("error", "warning")
            for row in diagnostics
        ),
        "diagnostic rows",
    )
    errors = [row["code"] for row in diagnostics if row["severity"] == "error"]
    require(
        (
            status == 0
            and not errors
            and len(footer) == 1
            and footer[0].get("status") == "verified"
            and rows[-1] == footer[0]
        )
        or (status == 1 and errors and not footer),
        "check contradiction",
    )
    return errors


def observe(compiler, work, env, label, content):
    path = work / (label + ".spx")
    path.write_bytes(content)
    status, out, err = run([compiler, "check", path.name, "--json"], work, env)
    codes = check_result(status, out, err)
    require(path.read_bytes() == content, "snapshot drift")
    return path, {
        "source_sha256": digest(content),
        "check_sha256": digest(out),
        "exit": status,
        "errors": codes,
    }


def framed(domain, data):
    return (
        "sha256:"
        + hashlib.sha256(domain + len(data).to_bytes(8, "little") + data).hexdigest()
    )


def validate_manifest(raw, source_bytes, capability):
    envelope = parse(raw)
    require(
        type(envelope) is dict
        and set(envelope) == {"schema", "digest", "bytes", "payload"}
        and envelope["schema"] == "semaprax.capability-manifest.v1",
        "manifest envelope",
    )
    marker = b'"payload":'
    require(raw.count(marker) == 1 and raw.endswith(b"}\n"), "manifest payload framing")
    payload = raw.split(marker, 1)[1][:-2]
    require(
        type(envelope["bytes"]) is int
        and envelope["bytes"] == len(payload)
        and envelope["digest"]
        == framed(b"semaprax.capability-manifest.payload.v1\0", payload),
        "manifest payload digest",
    )
    body = envelope["payload"]
    require(
        type(body) is dict
        and body.get("module_permits") == [capability]
        and type(body.get("source")) is dict
        and body["source"].get("sha256")
        == framed(b"semaprax.capability-manifest.source.v1\0", source_bytes)
        and type(body.get("ambient_authority")) is dict
        and body["ambient_authority"].get("filesystem") == "declared",
        "manifest claims",
    )


def audit(compiler, scratch):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute compiler and scratch required",
    )
    files = (compiler, CATALOG, SOURCE, Path(__file__).resolve())
    pins = {str(path): file_digest(path) for path in files}
    catalog = parse(CATALOG.read_bytes())
    entries = catalog_rows(catalog)
    with tempfile.TemporaryDirectory(prefix="surface-audit-", dir=scratch) as root:
        work = Path(root)
        home = work / "home"
        home.mkdir()
        env = {
            "LC_ALL": "C",
            "PATH": os.defpath,
            "HOME": str(home),
            "TMPDIR": str(work),
        }
        document_source = (
            SOURCE.read_bytes() + b'\n@id("app.main") fn main() -> i64 { 0 }\n'
        )
        document_path = work / "decimal.spx"
        document_path.write_bytes(document_source)
        status, doc, stderr = run(
            [compiler, "doc", document_path.name, "--json"], work, env
        )
        require(status == 0 and not stderr, "checked source document refused")
        validate_doc(parse(doc), entries)
        require(
            document_path.read_bytes() == document_source, "document snapshot drift"
        )
        lookups = []
        for identity in IDS:
            status, out, err = run([compiler, "help", "library", identity], work, env)
            require(
                status == 0 and not err and out == expected_help(*entries[identity]),
                "live exact lookup drift",
            )
            lookups.append({"id": identity, "wire_sha256": digest(out)})
        for identity in ("std.int.decimal.digi", "std.int.decimal.not-present"):
            status, out, err = run([compiler, "help", "library", identity], work, env)
            require(
                status != 0 and not out and b"no exact match" in err,
                "prefix or missing ID unexpectedly accepted",
            )
        env_read, args_read = "process.environment.read", "process.args.read"
        body = "if env_len() == args_len() { 0 } else { 1 }"
        matrix = (
            ("good", [env_read, args_read], [env_read, args_read], None),
            ("missing_env_permit", [args_read], [env_read, args_read], "SPX-E101"),
            ("missing_env_use", [env_read, args_read], [args_read], "SPX-E102"),
            ("missing_args_permit", [env_read], [env_read, args_read], "SPX-E101"),
            ("missing_args_use", [env_read, args_read], [env_read], "SPX-E102"),
        )
        observations = []
        for label, permits, effects, expected in matrix:
            _, result = observe(
                compiler, work, env, label, source(permits, effects, body)
            )
            require(
                (result["exit"] == 0 and not result["errors"])
                if expected is None
                else (result["exit"] == 1 and expected in result["errors"]),
                label + " effect mismatch",
            )
            observations.append(
                {"case": label, "permits": permits, "uses": effects, **result}
            )
        stdout = "process.stdout.write"
        write_body = (
            "let data = [65u8]; let view = array_as_slice(data); "
            "let count = stdout_write(view); if count == 1usize { 0 } else { 1 }"
        )
        for label, permits, effects, expected in (
            ("stdout_good", [stdout], [stdout], None),
            ("stdout_wrong_permit", [args_read], [stdout], "SPX-E101"),
            # A single file may leave the output effect out of `uses`: the
            # parser writes it, and `fmt` prints it. The permit above stays
            # required once `uses` is written.
            ("stdout_implied_use", [stdout, args_read], [args_read], None),
        ):
            _, result = observe(
                compiler, work, env, label, source(permits, effects, write_body)
            )
            require(
                (result["exit"] == 0 and not result["errors"])
                if expected is None
                else (result["exit"] == 1 and expected in result["errors"]),
                label + " effect mismatch",
            )
            observations.append(
                {"case": label, "permits": permits, "uses": effects, **result}
            )
        # This checks vocabulary independent of host I/O, not an actual read.
        manifests = []
        for label, capability, allowed in (
            ("fs_alias", "fs.read", False),
            ("filesystem", "filesystem.read", True),
        ):
            fixture = source([capability], [capability], "0")
            path, checked = observe(compiler, work, env, label, fixture)
            require(checked["exit"] == 0, "declaration-only capability not admitted")
            status, out, err = run(
                [compiler, "capability-manifest", path.name], work, env
            )
            if allowed:
                require(status == 0 and not err, "manifest accepted control")
                validate_manifest(out, fixture, capability)
            else:
                require(
                    status != 0 and not out and b"SPX-K202" in err,
                    "manifest alias refusal",
                )
            require(path.read_bytes() == fixture, "manifest input drift")
            manifests.append(
                {
                    "capability": capability,
                    "kind": "declaration_only",
                    "checked": checked,
                    "manifest_exit": status,
                    "manifest_stdout_sha256": digest(out),
                    "manifest_stderr_sha256": digest(err),
                }
            )
        file_body = (
            'let name = "fixture"; let path = string_as_str(name); '
            "let contents = file_read_text(path); string_len(contents)"
        )
        real_source = source(["fs.read"], ["fs.read"], file_body)
        file_path, file_check = observe(
            compiler, work, env, "file_read_text", real_source
        )
        if file_check["exit"] == 0:
            status, out, err = run(
                [compiler, "capability-manifest", file_path.name], work, env
            )
            require(
                status != 0 and not out and b"SPX-K202" in err,
                "real fs builtin manifest refusal",
            )
            file_probe = {
                "kind": "checked_builtin",
                "checked": file_check,
                "manifest_exit": status,
                "manifest_stderr_sha256": digest(err),
            }
        else:
            file_probe = {"kind": "unsupported_checked_source", "checked": file_check}
        require(file_path.read_bytes() == real_source, "file builtin source drift")
    require(
        pins == {str(path): file_digest(path) for path in files},
        "compiler or input drift",
    )
    return {
        "schema": "semaprax.live-surface-audit.v1",
        "authority": "none",
        "compiler": pins[str(compiler)],
        "catalog_sha256": pins[str(CATALOG)],
        "document_source_sha256": pins[str(SOURCE)],
        "script_sha256": pins[str(Path(__file__).resolve())],
        "document_sha256": digest(doc),
        "document_snapshot_sha256": digest(document_source),
        "catalog_declarations": sum(len(m["declarations"]) for m in catalog["modules"]),
        "selected_library_lookups": lookups,
        "capability_matrix": observations,
        "manifest_vocabulary": manifests,
        "file_read_text_probe": file_probe,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(audit(args.compiler, args.scratch), indent=2, sort_keys=True))
