"""Make a fresh local diamond for handoff tests. No input comes from a receipt."""

from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review  # noqa: E402

EDGES = {
    "acme.a": ("acme.b=^1.0.0", "acme.c=^1.0.0"),
    "acme.b": ("acme.d==1.0.0",),
    "acme.c": ("acme.d=^1.0.0",),
    "acme.d": (),
}


def make_diamond(root: Path, compiler: Path, helper: Path, *, leaf=1):
    """Create a new project with real Subject-v3 envelopes and a rendered lock."""
    if not all(p.is_absolute() for p in (root, compiler, helper)):
        raise ValueError("absolute fixture paths required")
    root.mkdir()
    (root / "src").mkdir()
    (root / "vendor").mkdir()
    with tempfile.TemporaryDirectory(dir=root.parent) as tmp:
        for name, edges in EDGES.items():
            source = Path(tmp) / (name + ".spx")
            source.write_text(f"""module {name};

@id("{name}.value")
fn value() -> i64
{{
    {leaf if name == "acme.d" else 1}
}}

@id("{name}.main")
fn main() -> i64
{{
    value()
}}
""")
            result = subprocess.run(
                [helper, source, name, "1.0.0", *edges],
                cwd=tmp,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                timeout=60,
                check=True,
            )
            (root / "vendor" / (name + ".json")).write_bytes(result.stdout)
    (root / "src/tests.spx").write_text("""module consumer.tests;

@id("consumer.tests.main")
fn main() -> i64
{
    0
}
""")
    (root / "src/app.spx").write_text("""module consumer.app;
use function @id("acme.a.value") from acme.a as dependency_value;

@id("consumer.public")
fn published() -> i64
{
    7
}

@id("consumer.main")
fn main() -> i64
{
    dependency_value()
}
""")
    (root / "semaprax.toml").write_text(
        """schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.public"]

[dependencies]
acme.a = "^1.0.0"

[dependency-sources]
"""
        + "".join(f'{name} = "vendor/{name}.json"\n' for name in EDGES)
    )
    (root / "semaprax.lock").write_bytes(
        review.compiler_lock(compiler, root, root.parent)
    )
