"""Contract inventory, opt-in and response boundaries without a compiler."""

from copy import deepcopy
from types import SimpleNamespace
import unittest
from unittest.mock import Mock

from positions import Index
import project
from project_session import ProjectSession
from projection import digest
from session import Document, Server
from test_project import A, B, FILE, MANIFEST, URIS, fixture, raw, unchanged

PROVIDER = A.replace(
    b" { x }",
    " requires // 🧭 { requires\r\n x > 0 ensures result > 0 requires (x < 100) { x }".encode(),
)
METHOD = "semaprax/contract"


def inventory(source=PROVIDER, first=b"x > 0"):
    def span(text):
        start = source.index(text)
        return [start, start + len(text)]

    report = fixture((source, B))
    report["projection"]["contracts"] = [
        dict(
            doc=0,
            id="calc.add",
            header_end=source.index(b"{ x }"),
            requires=[span(first), span(b"x < 100")],
            ensures=[span(b"result > 0")],
        ),
        dict(
            doc=1, id="app.😀", header_end=B.index(b"{ plus"), requires=[], ensures=[]
        ),
    ]
    return report


def checked(report):
    return project._decode(MANIFEST, 0, raw(report), contracts=True)


class ContractTests(unittest.TestCase):
    def test_only_host_can_opt_in_and_only_the_same_profile_can_reuse_a_snapshot(self):
        for manifest in (None, MANIFEST):
            server = Server(SimpleNamespace(), project=manifest)
            caps = server.initialize(
                {"initializationOptions": {"semapraxContractProvider": True}}
            )["capabilities"]
            self.assertNotIn("semapraxContractProvider", caps.get("experimental", {}))
            server.dispatch({"method": "initialized", "params": {}})
            self.assertEqual(
                server.dispatch({"id": 1, "method": METHOD, "params": {}})["error"][
                    "code"
                ],
                -32601,
            )
        self.assertEqual(
            ProjectSession(FILE, FILE.parent, MANIFEST, True, contracts=True).args,
            [
                "check",
                str(MANIFEST),
                "--editor-project",
                "--contracts",
                "--session",
                "--wide",
                "--json",
            ],
        )
        with self.assertRaises(ValueError):
            checked(fixture())
        with self.assertRaises(ValueError):
            project._decode(MANIFEST, 0, raw(inventory()))
        snap = checked(inventory())
        self.assertIs(
            project._decode(MANIFEST, 0, raw(unchanged()), snap, contracts=True), snap
        )
        with self.assertRaises(ValueError):
            project._decode(MANIFEST, 0, raw(unchanged()), snap)
        legacy = project._decode(MANIFEST, 0, raw(fixture()))
        with self.assertRaises(ValueError):
            project._decode(MANIFEST, 0, raw(unchanged()), legacy, contracts=True)

    def test_exact_provider_text_phase_order_and_selection_range(self):
        report = inventory()
        rows = report["projection"]["contracts"]
        snap = checked(report)
        for encoding in ("utf-8", "utf-16"):
            consumer = Index(B, encoding)
            provider = Index(PROVIDER, encoding)
            for needle in (b'"calc.add"', b"plus;", b"plus("):
                start = B.index(needle)
                params = {"position": consumer.position(start + 1)}
                result = snap.answer({}, encoding, URIS[1], METHOD, params)
                self.assertEqual(result["schema"], "semaprax.editor-contract.v1")
                self.assertEqual(result["target"], "calc.add")
                self.assertEqual(result["status"], "project_checked")
                self.assertEqual(result["proof"], "not_requested")
                self.assertEqual(result["project_revision"], snap.revision)
                self.assertEqual(result["source_sha256"], digest(PROVIDER))
                self.assertEqual(result["declaration"]["uri"], URIS[0])
                a, b = PROVIDER.index(b"fn "), rows[0]["header_end"]
                self.assertEqual(
                    result["header"],
                    dict(text=PROVIDER[a:b].decode(), range=provider.range(a, b)),
                )
                self.assertEqual(
                    result["clauses"],
                    [
                        dict(
                            phase=phase,
                            ordinal=i,
                            text=PROVIDER[left:right].decode(),
                            range=provider.range(left, right),
                        )
                        for phase, i in [
                            ("requires", 0),
                            ("ensures", 0),
                            ("requires", 1),
                        ]
                        for left, right in [rows[0][phase][i]]
                    ],
                )
                hover = snap.answer({}, encoding, URIS[1], "textDocument/hover", params)
                self.assertEqual(
                    hover["range"],
                    consumer.range(
                        start, start + (10 if needle.startswith(b'"') else 4)
                    ),
                )
                self.assertEqual(
                    hover["contents"],
                    dict(
                        kind="plaintext",
                        value=PROVIDER[a:b].decode().rstrip()
                        + "\n\ncalc.add\nProject checked. Proof not requested.",
                    ),
                )
            self.assertIsNone(
                snap.answer(
                    {},
                    encoding,
                    URIS[1],
                    METHOD,
                    {"position": consumer.position(B.index(b"42"))},
                )
            )

    def test_contextual_words_in_parameters_and_operands(self):
        source = PROVIDER.replace(b"x: i64", b"x: i64, requires: i64").replace(
            b"x > 0", b"x > requires"
        )
        report = inventory(source, first=b"x > requires")
        self.assertIn("calc.add", checked(report).contracts)

    def test_a_decreases_clause_stands_between_the_clauses_and_the_body(self):
        for source in (
            PROVIDER.replace(b" ensures result", b" decreases x ensures result"),
            PROVIDER.replace(b"(x < 100) {", b"(x < 100) decreases (x) {"),
        ):
            self.assertIn("calc.add", checked(inventory(source)).contracts)

    def test_invalid_claims_fail_the_entire_snapshot(self):
        report = inventory()
        rows = report["projection"]["contracts"]
        head = rows[0]
        first, second = head["requires"]
        for changes in [
            {"extra": 0},
            {"id": "app.😀"},
            {"doc": False},
            {"doc": 1},
            {"header_end": True},
            {"header_end": PROVIDER.index(b"{")},
            {"header_end": head["header_end"] + 2},
            {"requires": None},
            {"requires": [first]},
            {"requires": [[first[0], head["ensures"][0][1]], second], "ensures": []},
            {"requires": [second, first]},
            {"requires": [first, first]},
            {"requires": [[True, first[1]], second]},
            {"requires": [[first[0], first[0]], second]},
            {"requires": [[first[0] + 1, first[1]], second]},
            {"requires": [[PROVIDER.index("🧭".encode()) + 1, first[1]], second]},
            {"requires": [[first[0], head["header_end"] + 1], second]},
            {"ensures": [first]},
            {"ensures": [[first[1] - 1, second[0]]]},
            {"ensures": [second], "requires": [first, head["ensures"][0]]},
        ]:
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                bad = deepcopy(report)
                bad["projection"]["contracts"][0].update(changes)
                checked(bad)
        for value in (None, [], rows[:1], rows[::-1], rows + [rows[0]]):
            bad = deepcopy(report)
            bad["projection"]["contracts"] = value
            with self.assertRaises(ValueError):
                checked(bad)

    def test_versions_reauthentication_and_no_fallback_to_unrelated_sources(self):
        server = Server(SimpleNamespace(), project=MANIFEST, contracts=True)
        server.initialize({})
        server.dispatch({"method": "initialized", "params": {}})
        doc = Document(B, 3, None)
        server.docs[URIS[1]] = doc
        server.project.read = Mock(return_value=checked(inventory()))
        identifier = dict(uri=URIS[1], version=2)
        params = dict(
            textDocument=identifier,
            position=Index(B, "utf-16").position(B.index(b"plus(")),
        )
        msg = dict(id=1, method=METHOD, params=params)
        self.assertIsNone(server.dispatch(msg)["result"])
        server.project.read.assert_not_called()
        identifier["version"] = 3
        self.assertEqual(server.dispatch(msg)["result"]["target"], "calc.add")
        server.docs[URIS[0]] = Document(PROVIDER + b"\n", 4, None)
        self.assertIsNone(server.dispatch(msg)["result"])
        server.docs.pop(URIS[0])
        server.project.read.return_value = None
        self.assertIsNone(server.dispatch(msg)["result"])
        server.project.read.return_value = checked(inventory())
        identifier["uri"] = "file:///unrelated.spx"
        server.docs[identifier["uri"]] = doc
        self.assertIsNone(server.dispatch(msg)["result"])

    def test_no_truncated_or_oversized_results(self):
        for space in (b" " * 65537, b"\t" * 32768):
            snap = checked(
                inventory(PROVIDER.replace(b"requires", space + b"requires", 1))
            )
            for method in (METHOD, "textDocument/hover"):
                self.assertIsNone(
                    snap.answer(
                        {},
                        "utf-16",
                        URIS[1],
                        method,
                        {"position": Index(B, "utf-16").position(B.index(b"plus("))},
                    )
                )
