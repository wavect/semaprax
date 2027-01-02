"""Fixture-only source, grant, failure detail and target checks for public GET."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
DEMO = ROOT / "examples/https-redirect"
SPX = Path(os.environ["SPX"]).resolve(strict=True)
MARKER = "private-marker"


def invoke(*args, success=True):
    done = subprocess.run([SPX, *args], capture_output=True, timeout=60)
    if MARKER.encode() in done.stdout + done.stderr:
        raise AssertionError("diagnostic disclosed a request argument")
    if (done.returncode == 0) != success:
        raise AssertionError((done.returncode, done.stdout[:300], done.stderr[:300]))
    return done.stdout if success else done.stderr


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def main():
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
        folder = Path(tmp)
        app = folder / "request.spx"
        source = (DEMO / "public.spx").read_text()
        app.write_text(source)
        fixture = DEMO / "public.json"
        grant = ["--allow-https", "8.8.8.8", "--https-fixture", fixture]
        invoke("run", app, *grant)
        graph = json.loads(invoke("graph", app))
        require(
            "network.http" in json.dumps(graph["permits"])
            and "core.host.https-get-public" in json.dumps(graph["nodes"]),
            "missing public GET operation",
        )
        capacity = graph["portable_indexed_byte_data"]["capacity_summaries"]
        require(
            len(capacity) == 1
            and capacity[0]["bytes_copy_sites"] == 1
            and capacity[0]["owned_byte_payload_bytes"] == 65536,
            "missing HTTPS response allocation",
        )
        native = invoke("run", app, "--native", *grant, success=False)
        require(b"SPX-B103" in native and b"https_get_public" in native, native)
        for name, host, code in [
            ("https_get_public", "127.0.0.1", 6),
            ("https_get_redirect", "127.0.0.1", 6),
            ("https_get", "127.0.0.1", 6),
            ("https_get", "8.8.8.8", 3),
        ]:
            text = source.replace('    let url = "https://8.8.8.8/data";\n', "")
            text = text.replace("https_get_public(", name + "(").replace(
                "string_as_str(url)",
                f'string_as_str("https://{host}/data?key={MARKER}")',
            )
            if name == "https_get":
                text = text.replace(", 1, false, 4096)", ", 4096)")
            app.write_text(text)
            authority = (
                ["--allow-https", "127.0.0.1"] if name == "https_get_public" else []
            )
            error = invoke("run", app, *grant, *authority, success=False)
            require(
                f'"domain_id":"semaprax.http.v1","code":{code},'.encode() in error,
                error,
            )
            require(
                f"fault: {name}(<redacted>) in public_fetch.main".encode() in error
                and b"request.spx:" in error,
                error,
            )

        app.write_text(
            'module arithmetic;\n@id("app.divide") fn main() -> i64 { let divisor = 0; 7 / divisor }\n'
        )
        error = invoke("run", app, success=False)
        require(b"7 / divisor" in error and b"operands: 7 / 0" in error, error)

        project = folder / "project"
        project.mkdir()
        original = ROOT / "examples/https-project"
        shutil.copy(original / "semaprax.toml", project)
        shutil.copytree(original / "src", project / "src")
        entry = project / "src/app.spx"
        entry.write_text(
            entry.read_text().replace(
                "https_get(array_as_slice(url), 1024usize)",
                "https_get_public(array_as_slice(url), 1usize, false, 1024usize)",
            )
        )
        invoke("fmt", project)
        out = folder / "web"
        error = invoke("build", project, "--target", "web", "-o", out, success=False)
        require(
            b"SPX-B103" in error and b"https_get_public" in error and not out.exists(),
            error,
        )
        print(
            "Fixture, graph, four inline faults, arithmetic control and native/Web refusals passed."
        )


if __name__ == "__main__":
    main()
