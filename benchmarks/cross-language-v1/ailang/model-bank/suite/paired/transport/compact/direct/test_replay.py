"""Focused replay checks with no compiler or model calls."""

import json
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import replay as r  # noqa: E402
import extract  # noqa: E402


def row(answer):
    return dict(
        model="example",
        answer=answer,
        status="answered",
        input_tokens=7,
        output_tokens=8,
    )


def example():
    return r.p.decode((r.HERE / "file.txt").read_bytes().split(b"\n", 3)[2], False)


class Trial(unittest.TestCase):
    def test_extract_keeps_text_and_excludes_session_fields(self):
        record = dict(
            num_turns=1,
            subtype="success",
            is_error=False,
            result=" response\\n ",
            session_id="secret",
            modelUsage={r.MODELS[0]: {}},
            usage=dict(
                input_tokens=2,
                cache_creation_input_tokens=3,
                cache_read_input_tokens=4,
                output_tokens=5,
                server_tool_use={},
            ),
        )
        data, usage = extract.project("haiku/file", record)
        self.assertEqual(data["answer"], record["result"])
        self.assertEqual(data["input_tokens"], 9)
        self.assertEqual(data["output_tokens"], 5)
        self.assertNotIn("secret", json.dumps([data, usage]))
        for changes in (
            dict(num_turns=2),
            dict(modelUsage={}),
            dict(is_error=True),
            dict(
                usage=record["usage"] | dict(server_tool_use={"web_search_requests": 1})
            ),
        ):
            with self.assertRaises(ValueError):
                extract.project("haiku/file", record | changes)

    def test_extraction_rejects_charged_errors(self):
        record = dict(
            num_turns=1,
            subtype="success",
            is_error=True,
            result="5-hour limit",
            total_cost_usd=0,
            modelUsage={},
            usage=dict(
                input_tokens=0,
                cache_creation_input_tokens=0,
                cache_read_input_tokens=0,
                output_tokens=0,
                server_tool_use={},
            ),
        )
        result = extract.project("haiku/file", record, excluded=True)
        self.assertIsNone(result["resolved_model"])
        for changes in (
            dict(total_cost_usd=1),
            dict(modelUsage={"model": {}}),
            dict(usage=record["usage"] | dict(output_tokens=9)),
            dict(is_error=False),
            dict(result="unrelated error"),
        ):
            with self.assertRaises(ValueError):
                extract.project("haiku/file", record | changes, excluded=True)

    def test_usage_includes_cache_and_rejects_bad_totals(self):
        usage = dict(
            input_tokens=2,
            cache_creation_input_tokens=4,
            cache_read_input_tokens=1,
            output_tokens=8,
        )
        r.check_usage(row(""), usage)
        for changed in (
            {"input_tokens": 7},
            {"cache_read_input_tokens": True},
            {"output_tokens": 7},
            {"unexpected": 0},
        ):
            with self.assertRaisesRegex(ValueError, "usage mismatch"):
                r.check_usage(row(""), usage | changed)

    def test_missing_and_malformed_answers_keep_denominator_and_cost(self):
        unavailable = dict(
            model="second",
            status="unavailable",
            answer=None,
            input_tokens=None,
            output_tokens=None,
        )
        with patch.object(r, "cli", return_value=None) as cli:
            bad = r.score("packet", row("bad"), None, None, "tool")
            missing = r.score("packet", unavailable, None, None, "tool")
            cli.assert_called_once_with("packet", b"bad", None, None)
        totals = r.summary([bad, missing])
        self.assertEqual(totals["projects"], 8)
        self.assertEqual(totals["passed"], 0)
        self.assertEqual(totals["accepted"], 0)
        self.assertEqual(totals["total_cost"]["answer_bytes"], 3)
        self.assertEqual(r.summary([bad])["total_cost"]["total_tokens"], 15)
        self.assertIsNone(totals["total_cost"]["total_tokens"])
        self.assertEqual(totals["known_tokens"], 15)
        self.assertEqual(totals["answered"], 1)
        self.assertEqual(totals["unavailable"], 1)

    def test_partial_stdout_is_an_infrastructure_error(self):
        response = subprocess.CompletedProcess(
            [], 2, b"partial", b"packet refused: invalid"
        )
        with (
            patch.object(r.subprocess, "run", return_value=response),
            self.assertRaisesRegex(ValueError, "partial output"),
        ):
            r.cli("packet", b"", "/tool", "/scratch")

    def test_one_failed_project_refuses_group_even_after_public_success(self):
        files = example()
        raw = r.codec.pack(files) + b"\n"
        bundle = dict(
            schema="semaprax.validation-bundle.v1",
            mode="raw",
            compiler_sha256="tool",
            input_sha256=r.c.digest(r.codec.wire(files)),
            files={
                k: dict(source=v, sha256=r.c.digest(v.encode()))
                for k, v in files.items()
            },
        )
        for failure in ("public", "hidden", "extra", None):
            public = failure != "public"
            phases = [dict.fromkeys(r.c.PHASES, "passed") for _ in files]
            if failure:
                phases[-1][failure] = "wrong_result"
            with (
                patch.object(r, "cli", return_value=bundle if public else None) as cli,
                patch.object(r.c, "spx_stage", side_effect=phases),
            ):
                scored = r.score("packet", row(raw.decode()), None, None, "tool")
                cli.assert_called_once_with("packet", raw, None, None)
            self.assertEqual(scored["public_bundle"], public)
            self.assertEqual(scored["accepted"], failure is None)
            self.assertEqual(r.summary([scored])["passed"], 3 if failure else 4)

    def test_rejects_inconsistent_cli_recovery(self):
        files = example()
        raw = r.codec.wire(files)
        with (
            patch.object(r, "cli", return_value={}),
            patch.object(
                r.c, "spx_stage", return_value=dict.fromkeys(r.c.PHASES, "passed")
            ),
            self.assertRaisesRegex(ValueError, "bundle drift"),
        ):
            r.score("file", row(raw.decode()), None, None, "tool")

    def test_ailang_requires_both_engines_and_all_phases(self):
        phases = {m: dict.fromkeys(r.c.PHASES, "passed") for m in r.c.MODES}
        raw = r.codec.wire(example()).decode()
        with patch.object(r.c, "ail_stage", return_value=phases):
            self.assertTrue(r.score_ail(row(raw), None, None)["accepted"])
            phases["strict_vm"]["extra"] = "wrong_result"
            scored = r.score_ail(row(raw), None, None)
            self.assertTrue(scored["public_bundle"])
            self.assertFalse(scored["accepted"])
            del phases["strict_vm"]
            with self.assertRaisesRegex(ValueError, "missing AILANG mode"):
                r.score_ail(row(raw), None, None)

    def test_control_failure_is_infrastructure(self):
        for phases in ({"public": "failed"}, dict.fromkeys(r.c.PHASES, "passed")):
            with (
                patch.object(r.p, "source", return_value="fixture"),
                patch.object(r.c, "spx_stage", return_value=phases),
                self.assertRaisesRegex(ValueError, "control failed"),
            ):
                r.controls(None, None, None)

    def test_no_charged_response_can_be_excluded(self):
        meta = json.loads((r.HERE / "collection.json").read_bytes())
        attempts = meta["prior_attempts"]
        r.check_prior(attempts)
        for change in (
            dict(is_error=False),
            dict(resolved_model="resolved"),
            dict(usage=attempts[0]["usage"] | {"cache_read_input_tokens": 1}),
            dict(answer="answer"),
            dict(prompt_sha256="changed"),
        ):
            with self.assertRaisesRegex(ValueError, "invalid excluded attempt"):
                r.check_prior([attempts[0] | change, *attempts[1:]])

    def test_prompt_and_pairing(self):
        read = r.c.read
        with patch.object(r.c.suite, "pins", return_value={}):
            r.load(None)
            for name, message in (
                ("file.txt", "file prompt drift"),
                ("packet.txt", "packet prompt drift"),
                ("ailang.txt", "AILANG prompt drift"),
                ("packet.json", "model pairing"),
                ("collection.json", "collection mismatch"),
            ):

                def drift(path):
                    data = read(path)
                    if path.name != name:
                        return data
                    if name.endswith(".txt"):
                        return data + b"\n"
                    obj = json.loads(data)
                    obj["rows" if "packet" in name else "batch_order"].reverse()
                    return r.codec.wire(obj)

                with (
                    patch.object(r.c, "read", side_effect=drift),
                    self.assertRaisesRegex(ValueError, message),
                ):
                    r.load(None)


if __name__ == "__main__":
    unittest.main()
