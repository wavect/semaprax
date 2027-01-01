"""Time a scripted first edit. Optional token counts require a local o200k_base cache."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from time import perf_counter
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]


def tokenizer(cache):
    import os
    import tiktoken
    import tiktoken.load

    # Permit the ordinary hash-checked cache read, but disable its download fallback.
    with (
        patch.dict(os.environ, TIKTOKEN_CACHE_DIR=str(cache)),
        patch.object(
            tiktoken.load,
            "read_file",
            side_effect=ValueError("Need a cached o200k_base table"),
        ),
    ):
        return tiktoken.get_encoding("o200k_base")


def trial(compiler, client, project, encoding):
    shutil.copytree(ROOT / "examples/calculator-project", project)
    setup = [sys.executable, "-IB", ROOT / "scripts/setup-agent.py"]
    dest = ["--client", client, "--project", project]

    def run(*command, success=True):
        result = subprocess.run(command, cwd=project, capture_output=True, timeout=60)
        if (result.returncode == 0) != success:
            raise RuntimeError(
                f"Unexpected status {result.returncode} for {command[1]}"
            )
        return result

    start = perf_counter()
    installation = run(
        *setup, "install", *dest, "--compiler", compiler, "--id", "calculator.add"
    )
    installed = perf_counter()
    context = json.loads(installation.stdout)["context"]
    if context["target"] != [
        "calculator.add",
        "function",
        "src/core.spx",
        "calculator.core",
    ]:
        raise ValueError("Unexpected declaration")
    path = project / context["target"][2]
    original = path.read_bytes()
    if original.count(b"left + right") != 1:
        raise ValueError("Example changed")
    path.write_bytes(original.replace(b"left + right", b"left + missing"))
    refused = run(compiler, "check", "semaprax.toml", success=False)
    if b"SPX-" not in refused.stderr:
        raise ValueError("Missing source diagnostic")
    path.write_bytes(original.replace(b"left + right", b"right + left"))
    run(compiler, "check", "semaprax.toml")
    edited = perf_counter()
    run(compiler, "test", "semaprax.toml")
    row = dict(
        client=client,
        setup_commands=1,
        install_ms=round((installed - start) * 1000, 2),
        first_checked_edit_ms=round((edited - start) * 1000, 2),
    )
    if encoding:
        directory = ".agents" if client == "codex" else ".claude"
        skill = (project / directory / "skills/semaprax/SKILL.md").read_text(
            encoding="utf-8"
        )
        row["o200k_base"] = {
            key: len(encoding.encode_ordinary(text))
            for key, text in (
                ("frontmatter", skill.split("---\n", 2)[1]),
                ("skill", skill),
                ("install_stdout", installation.stdout.decode()),
            )
        }
    run(*setup, "uninstall", *dest)
    return row


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--token-cache", type=Path)
    args = parser.parse_args()
    if not args.compiler.is_absolute():
        parser.error("Use an absolute compiler path")
    encoding = tokenizer(args.token_cache) if args.token_cache else None
    with tempfile.TemporaryDirectory(prefix="spx first edit ") as work:
        for client in ("codex", "claude"):
            print(
                json.dumps(
                    trial(args.compiler, client, Path(work) / client, encoding),
                    sort_keys=True,
                )
            )
