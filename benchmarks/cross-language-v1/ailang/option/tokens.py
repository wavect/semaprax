"""Count the application and required project files with offline tiktoken data."""

import json
from pathlib import Path
import tiktoken

root = Path(__file__).resolve().parent
files = {
    "ailang_application": "main.ail",
    "semaprax_canonical": "src/app.spx",
    "semaprax_authored": "compact.spx",
    "semaprax_explicit": "explicit.spx",
    "semaprax_manifest": "semaprax.toml",
    "semaprax_test_entry": "src/tests.spx",
}
encodings = {
    name: tiktoken.get_encoding(name) for name in ("cl100k_base", "o200k_base")
}
report = {}
for label, path in files.items():
    data = (root / path).read_bytes()
    text = data.decode("utf-8")
    report[label] = {
        "bytes": len(data),
        **{name: len(enc.encode(text)) for name, enc in encodings.items()},
    }
print(json.dumps(report, sort_keys=True, separators=(",", ":")))
