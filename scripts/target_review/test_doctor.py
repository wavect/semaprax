"""Contract, comparison and live compiler checks for target_review/doctor.py."""

import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import doctor  # noqa: E402


def sample(target="all", profile="observed"):
    selector = "fixture-v1"
    text = {
        "observed": f"offline profile `{selector}`; checks describe this profile only",
        "unavailable": f"offline profile `{selector}` is unavailable on this host",
        "missing": "an explicit offline profile is required; use --profile <id>",
    }
    checks = []

    def add(key, detail, ok=True):
        checks.append(
            dict(id=key, required=True, status="ok" if ok else "failed", detail=detail)
        )

    add("semaprax", "0.11.0")
    add("os", "linux")
    add("arch", "aarch64")
    add("release", "release")
    add("profile", text[profile], profile == "observed")
    for role, name, detail in (
        ("native", "clang", '/private/tools/clang (clang "Q" λ)'),
        ("web", "node", "v22.0.0"),
        ("contributor", "rust", "rustc 1.88.0-nightly+build.03 (fake 2026-01-01)"),
    ):
        if target in (role, "all"):
            ok = profile == "observed"
            add(name, detail if ok else "not probed: no admitted offline profile", ok)
    return dict(schema="semaprax.doctor.v1", target=target, checks=checks)


def encode(data):
    return json.dumps(data, separators=(",", ":"), ensure_ascii=False).encode() + b"\n"


def invoke(raw, *args):
    return doctor.run(args, io.BytesIO(raw))


def cli(raw, *args):
    return subprocess.run(
        [sys.executable, "-I", "-S", "-B", doctor.__file__, *args],
        input=raw,
        capture_output=True,
        timeout=10,
        env={},
    )


def compare(before, after):
    status, raw = invoke(encode(before) + encode(after), "--compare")
    return status, json.loads(raw)


class Doctor(unittest.TestCase):
    def test_scopes_and_evidence_binding(self):
        for target, tools in [
            ("native", ["clang"]),
            ("web", ["node"]),
            ("contributor", ["rust"]),
            ("all", ["clang", "node", "rust"]),
        ]:
            data = sample(target)
            raw = encode(data)
            status, out = invoke(raw)
            result = json.loads(out)
            self.assertEqual(status, 0)
            self.assertEqual(result["target"], target)
            self.assertEqual(result["status"], "ok")
            self.assertEqual(result["profile"], "observed")
            self.assertEqual(result["authority"], "none")
            self.assertEqual(result["schema"], "semaprax.target-review.v1")
            self.assertEqual(
                result["source"], "sha256:" + hashlib.sha256(raw).hexdigest()
            )
            self.assertEqual([row["tool"] for row in result["targets"]], tools)
            self.assertTrue(all(row["state"] == "ok" for row in result["targets"]))
            self.assertEqual((status, out), invoke(raw))
            self.assertNotEqual(out, invoke(raw.replace(b'":', b'": ', 1))[1])

    def test_single_failure_does_not_hide_other_tools(self):
        data = sample()
        data["checks"][6].update(
            status="failed",
            detail="v21.0.0 (requires major version 22 or newer; found 21)",
        )
        status, out = invoke(encode(data))
        result = json.loads(out)
        self.assertEqual((status, result["status"]), (1, "failed"))
        self.assertEqual(
            [r["state"] for r in result["targets"]], ["ok", "blocked", "ok"]
        )
        self.assertEqual(result["targets"][1]["action"], "review-tool")

    def test_unobserved_is_not_missing_software(self):
        for name, action in (
            ("missing", "provide-profile"),
            ("unavailable", "check-profile"),
        ):
            raw = encode(sample(profile=name))
            status, out = invoke(raw, "--lines")
            self.assertEqual(status, 1)
            self.assertEqual(
                out.decode().splitlines(),
                [
                    f"all failed {name} sha256:" + hashlib.sha256(raw).hexdigest(),
                    "native clang unobserved " + action,
                    "web node unobserved " + action,
                    "contributor rust unobserved " + action,
                ],
            )

    def test_recoveries_regressions_and_version_drift(self):
        before = sample()
        after = sample()
        before["checks"][5].update(
            status="failed", detail="offline tool execution timed out"
        )
        after["checks"][6].update(status="failed", detail="offline tool capture failed")
        after["checks"][7]["detail"] = "rustc 1.89.0"
        status, result = compare(before, after)
        self.assertEqual(status, 1)
        self.assertEqual(result["previousStatus"], "failed")
        self.assertEqual(
            result["previous"], "sha256:" + hashlib.sha256(encode(before)).hexdigest()
        )
        self.assertEqual(
            [row["change"] for row in result["targets"]],
            ["recovered", "newly-blocked", "version-drift"],
        )
        status, result = compare(after, sample())
        self.assertEqual(status, 0)
        self.assertEqual(
            [row["change"] for row in result["targets"]],
            ["unchanged", "recovered", "version-drift"],
        )

    def test_lost_coverage_and_changed_tool_path(self):
        before = sample()
        missing = sample(profile="unavailable")
        self.assertEqual(
            [r["change"] for r in compare(before, missing)[1]["targets"]],
            ["unobserved"] * 3,
        )
        self.assertEqual(
            [r["change"] for r in compare(missing, before)[1]["targets"]],
            ["observed"] * 3,
        )
        after = sample()
        after["checks"][5]["detail"] = "/other/clang (clang v2)"
        self.assertEqual(
            compare(before, after)[1]["targets"][0]["change"], "observation-drift"
        )

    def test_no_detail_leakage_or_partial_budget(self):
        old = sample()
        new = sample()
        new["checks"][7].update(status="failed", detail="which /secret/home/bin/rustc")
        raw = encode(old) + encode(new)
        for flags in (["--compare"], ["--compare", "--lines"]):
            status, out = invoke(raw, *flags)
            self.assertEqual(status, 1)
            for value in (
                b"/private",
                b"/secret",
                b"fixture-v1",
                b"which",
                b"rustc",
                b"linux",
            ):
                self.assertNotIn(value, out)
            self.assertEqual(
                invoke(raw, *flags, "--max-bytes", str(len(out))), (status, out)
            )
            refused = cli(raw, *flags, "--max-bytes", str(len(out) - 1))
            self.assertEqual(
                (refused.returncode, refused.stdout, refused.stderr),
                (2, b"", b"budget-exceeded\n"),
            )

    def test_refuse_different_scopes(self):
        before = sample()
        others = [sample("web"), sample(profile="missing")]
        for n, value in enumerate(
            [
                "0.12.0",
                "macos",
                "x86_64",
                "debug",
                "offline profile `other`; checks describe this profile only",
            ]
        ):
            after = sample()
            after["checks"][n]["detail"] = value
            others.append(after)
        for after in others:
            with self.assertRaisesRegex(doctor.Refused, "scope-mismatch"):
                compare(before, after)

    def test_reject_ambiguous_frames(self):
        raw = encode(sample())
        for malformed in (
            raw[:-1],
            raw + b" ",
            raw + raw,
            b"\xff\n",
            b"{}\n",
            b"[]\n",
            b"[NaN]\n",
            raw.replace(b'"schema":', b'"schema":"x","schema":', 1),
            raw.replace(b'"id":', b'"id":"wrong","id":', 1),
            raw.replace(b'"status":', b'"other":1,"status":', 1),
            raw.replace(b'"required":true', b'"required":1', 1),
            raw.replace(b'"ok"', b'"failed"', 1),
            raw.replace(b'"clang"', b'"node"', 1),
            raw.replace(b'"all"', b'"unknown"', 1),
            raw.replace(b'"all"', b'"web"', 1),
            b"null\n",
            b" " * doctor.LIMIT + raw,
        ):
            with self.assertRaises(ValueError):
                invoke(malformed)
        with self.assertRaises(ValueError):
            invoke(raw, "--compare")
        with self.assertRaises(ValueError):
            invoke(raw * 3, "--compare")
        hostile = cli(b"[" * 5000 + b"private-data\n")
        self.assertEqual(
            (hostile.returncode, hostile.stdout, hostile.stderr),
            (2, b"", b"invalid-input\n"),
        )

    def test_bad_rows_and_flags(self):
        for profile in ("observed", "unavailable"):
            data = sample(profile=profile)
            data["checks"][5] = sample(
                profile="unavailable" if profile == "observed" else "observed"
            )["checks"][5]
            with self.assertRaisesRegex(doctor.Refused, "inconsistent-observation"):
                invoke(encode(data))
        data = sample()
        rows = data["checks"]
        for broken in (
            rows[:-1],
            rows + [rows[-1]],
            rows[:5] + [rows[6], rows[5], rows[7]],
            rows[:4] + rows[5:],
        ):
            with self.assertRaises(ValueError):
                invoke(encode(dict(data, checks=broken)))
        for args in (
            ["--compare", "--compare"],
            ["--lines", "--lines"],
            ["--max-bytes"],
            ["--max-bytes", "005"],
            ["--max-bytes", "4097"],
            ["--unknown"],
        ):
            with self.assertRaisesRegex(doctor.Refused, "invalid-options"):
                invoke(encode(data), *args)

    def test_successful_rows_require_well_formed_versions(self):
        for tool, values in (
            (
                5,
                [
                    "clang",
                    "relative/bin/clang (ok)",
                    "/usr/bin/clang (  )",
                    "/bin/clang (v1 )",
                ],
            ),
            (
                6,
                [
                    "v21.9.9",
                    "v22",
                    "v22.00.0",
                    "v22.0.0-01",
                    "v22.0.0+",
                    "18446744073709551616.0.0",
                    "v22.0.0\n",
                ],
            ),
            (
                7,
                [
                    "rustc 1.87.0",
                    "rustc ",
                    "1.88.0",
                    "rustc 1.88.0-pre..0",
                    "rustc 1.88.0+!",
                ],
            ),
        ):
            for text in values:
                data = sample()
                data["checks"][tool]["detail"] = text
                with self.subTest(text=text), self.assertRaises(ValueError):
                    invoke(encode(data))

    @unittest.skipUnless(os.environ.get("SPX"), "set SPX for live compiler coverage")
    def test_live_standalone_unavailable(self):
        compiler = Path(os.environ["SPX"]).resolve(strict=True)
        for target in ("native", "web", "contributor", "all"):
            args = [compiler, "doctor", "--json"]
            if target != "contributor":
                args += ["--target", target]
            for selection, profile in (
                ([], "missing"),
                (["--profile", "fixture-v1"], "unavailable"),
            ):
                run = subprocess.run(
                    args + selection, capture_output=True, timeout=15, env={}
                )
                self.assertEqual((run.returncode, run.stderr), (1, b""))
                result = cli(run.stdout)
                self.assertEqual((result.returncode, result.stderr), (1, b""))
                report = json.loads(result.stdout)
                self.assertEqual(
                    (report["target"], report["profile"]), (target, profile)
                )
                self.assertTrue(
                    all(x["state"] == "unobserved" for x in report["targets"])
                )
