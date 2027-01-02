"""Count only the added example bytes versus an equivalent project test module."""

import ast
from pathlib import Path
import tiktoken
from tiktoken import load


def offline(*args, **kwargs):
    raise RuntimeError("supply cached token tables")


load.read_file = offline
tree = ast.parse(Path(__file__).with_name("test-adjacent-examples.py").read_text())
source = next(
    ast.literal_eval(n.value)
    for n in ast.walk(tree)
    if isinstance(n, ast.Assign) and getattr(n.targets[0], "id", None) == "original"
)
markers = "".join(
    line for line in source.splitlines(keepends=True) if line.startswith("// example:")
)
cases = """@id("demo.increment.example1") fn test_pos() -> i64 { if increment(2) == 3 { 0 } else { 1 } }
@id("demo.increment.example2") fn test_neg() -> i64 { if increment(-1) == 0 { 0 } else { 1 } }
@id("demo.enabled.example1") fn test_bool() -> i64 { if enabled(true) == false { 0 } else { 1 } }
"""
module = (
    """module demo.tests;
use function @id("demo.increment") from demo as increment;
use function @id("demo.enabled") from demo as enabled;
@id("demo.tests.main") fn main() -> i64 { 0 }
"""
    + cases
)

for label, text in [
    ("markers", markers),
    ("named_cases", cases),
    ("test_module", module),
]:
    print(
        label,
        len(text.encode()),
        *[
            len(tiktoken.get_encoding(name).encode_ordinary(text))
            for name in ("o200k_base", "cl100k_base")
        ],
    )
