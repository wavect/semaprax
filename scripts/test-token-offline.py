"""Focused loader checks with both provisioned 0.12.0 vocabularies. Use -IB."""

from contextlib import contextmanager
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import tiktoken
import tiktoken.load

ROOT = Path(__file__).resolve().parents[1]
SUITE = ROOT / "benchmarks/cross-language-v1"
sys.path[:0] = [str(ROOT / "scripts"), str(SUITE / "repair_context")]
from common import PINNED_TOKENIZERS, TokenCounter  # noqa: E402
import token_measurement as tm  # noqa: E402


class Offline(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.blocked = None

        def audit(event, args):
            if cls.blocked is None:
                return
            if (event.startswith(("socket.", "http.client.", "urllib."))
                    or event in ("os.remove", "os.rename", "os.mkdir", "os.rmdir", "os.truncate")
                    or event == "open" and args[2] & (os.O_WRONLY | os.O_RDWR | os.O_CREAT | os.O_TRUNC)):
                cls.blocked.append(event)
                raise AssertionError(event)

        sys.addaudithook(audit)

    @contextmanager
    def offline(self):
        # Record attempts even if a general loader catches the resulting error.
        def deny(*args, **kwargs):
            Offline.blocked.append("registry, cache loader or HTTP")
            raise AssertionError("unexpected loader path")

        with patch.object(tiktoken, "get_encoding", deny), \
                patch.object(tiktoken.load, "read_file_cached", deny), \
                patch.object(tiktoken.load, "read_file", deny):
            events = Offline.blocked = []
            try:
                yield
            finally:
                Offline.blocked = None
                self.assertEqual(events, [])

    def test_pinned_cross_language_counts_without_registry(self):
        source = (SUITE / "source_tokens/short/ailangcore_text_prefix.spx").read_bytes()
        counts = {"cl100k_base": 65, "o200k_base": 64}  # source_tokens/local.json
        for name, count in counts.items():
            counter = TokenCounter()
            with self.subTest(name=name), self.offline():
                self.assertEqual(counter.count(source, name), count)
                identity = counter.identity(name)
                self.assertEqual(identity["package_version"], "0.12.0")
                self.assertEqual(identity["vocabulary_fingerprint"], PINNED_TOKENIZERS[name])

    def test_no_fetch_or_repair_for_missing_and_invalid_assets(self):
        for name in tm.SUPPORTED_ENCODINGS:
            filename, size, _ = tm._ASSETS[name]
            with tempfile.TemporaryDirectory() as root, patch.dict(os.environ, {"TIKTOKEN_CACHE_DIR": root}):
                path = Path(root) / filename
                for length in (None, 1, size, size + 1):
                    if length is not None:
                        with path.open("wb") as stream:
                            stream.truncate(length)
                    with self.subTest(name=name, length=length), self.offline():
                        with self.assertRaises(tm.TokenizerUnavailable):
                            tm.load_tokenizer(name)
                    self.assertEqual(path.stat().st_size if path.exists() else None, length)

    def test_changed_snapshot_refused(self):
        # Simulate replacement after opening the provisioned asset. Leave the
        # actual asset untouched and forbid all side effects throughout.
        for name in tm.SUPPORTED_ENCODINGS:
            original = Path.lstat
            observations = []

            def replaced(path):
                observations.append(path)
                return original(path if len(observations) == 1 else Path(__file__))

            with self.subTest(name=name), patch.object(Path, "lstat", replaced), self.offline():
                with self.assertRaisesRegex(tm.TokenizerUnavailable, "changed tokenizer file"):
                    tm.load_tokenizer(name)
                self.assertEqual(len(observations), 2)


if __name__ == "__main__":
    unittest.main()
