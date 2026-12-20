import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

import provider_measure as provider


class Counter:
    def identity(self, name):
        return {"name": name, "package_version": "0.12.0"}

    def count(self, data, name):
        return len(data)


def envelope(source, operation, projection):
    return (
        json.dumps(
            {
                "schema": "semaprax.editor-buffer.v1",
                "operation": operation,
                "source_sha256": provider.base.sha(source),
                "projection": projection,
            },
            separators=(",", ":"),
        )
        + "\n"
    )


def report(compiler):
    rows = []
    for count in provider.base.SIZES:
        source, functions, calls, _ = provider.base.fixture(count)
        rows.append(
            {
                "count": count,
                "source_sha256": provider.base.sha(source),
                "offset": calls[-1]["start"],
                "at": envelope(
                    source,
                    "at",
                    provider.base.expected_projection(functions, calls, "last"),
                ),
                "symbols": envelope(
                    source,
                    "symbols",
                    provider.base.expected_projection(functions, calls, "symbols"),
                ),
                "definition_text": "helper",
            }
        )
    return {
        "schema": "semaprax.provider-cost-host.v1",
        "compiler_sha256": provider.base.file_sha(compiler),
        "extension": {
            name: provider.base.file_sha(provider.EXT / name) for name in provider.FILES
        },
        "host_script_sha256": provider.base.file_sha(
            provider.EXT / "test/extension-host/provider-cost.js"
        ),
        "vscode_version": "fixture",
        "rows": rows,
    }


class ProviderMeasurement(unittest.TestCase):
    def test_exact_wires_and_tamper_controls(self):
        scratch = os.environ.get("SEMAPRAX_EDITOR_BUFFER_TMP") or os.environ.get(
            "TMPDIR"
        )
        if not scratch:
            self.skipTest("set SEMAPRAX_EDITOR_BUFFER_TMP to SSD scratch")
        compiler = Path(sys.executable)
        with (
            tempfile.TemporaryDirectory(dir=scratch) as root,
            mock.patch.object(provider.base, "TokenCounter", Counter),
        ):
            path = Path(root) / "host.json"
            doc = report(compiler)
            path.write_text(json.dumps(doc) + "\n")
            measured = provider.measure(compiler, path)
            self.assertEqual([row["calls"] for row in measured["rows"]], [1, 16, 128])
            self.assertEqual(
                measured["rows"][2]["provider_at"]["bytes"],
                len(doc["rows"][2]["at"].encode()),
            )
            for mutate in ("offset", "source_sha256", "at", "extension"):
                value = report(compiler)
                if mutate == "extension":
                    value["extension"]["extension.js"] = "sha256:wrong"
                elif mutate == "at":
                    value["rows"][0]["at"] = value["rows"][0]["at"].replace(
                        '"uses":1', '"uses":2'
                    )
                else:
                    value["rows"][0][mutate] = (
                        999 if mutate == "offset" else "sha256:wrong"
                    )
                path.write_text(json.dumps(value) + "\n")
                with self.assertRaises(ValueError):
                    provider.measure(compiler, path)
