"""Install or inspect the two-file SEMAPRAX project skill from a trusted checkout."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tomllib

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS / "agent_setup"))
import storage  # noqa: E402

ROOT = SCRIPTS.parent
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"][
    "version"
]
BUDGET = 4096


def bundle():
    skill = (SCRIPTS / "agent_setup/SKILL.md").read_text(encoding="utf-8")
    if skill.count("@VERSION@") != 1:
        raise ValueError("Invalid skill version marker")
    return {
        "SKILL.md": skill.replace("@VERSION@", VERSION).encode(),
        "GUIDE.md": (ROOT / "skills/semaprax/SKILL.md").read_bytes(),
    }


def query(project, compiler, identity):
    if not compiler.is_absolute() or not compiler.is_file():
        raise ValueError("Select an absolute path to a trusted SEMAPRAX compiler")
    if not identity or identity.startswith("-") or len(identity.encode()) > 1024:
        raise ValueError("Select a persistent declaration ID")

    def read(*args):
        process = subprocess.run(
            [compiler, *args],
            cwd=project,
            env={},
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=30,
            check=False,
        )
        if process.returncode:
            raise ValueError(
                "Compiler query failed. Check semaprax.toml and the exact declaration ID with the selected compiler"
            )
        if len(process.stdout.removesuffix(b"\n")) > BUDGET:
            raise ValueError("Compiler response exceeds the context budget")
        data = json.loads(process.stdout)
        if not isinstance(data, dict):
            raise ValueError("Invalid compiler response")
        return data

    version = read("version", "--json")
    if (
        version.get("schema") != "semaprax.version.v1"
        or version.get("version") != VERSION
    ):
        raise ValueError(f"Select the SEMAPRAX {VERSION} compiler for this checkout")
    context = read(
        "context",
        "semaprax.toml",
        identity,
        "--direction",
        "both",
        "--depth",
        "1",
        "--max-nodes",
        "16",
        "--max-bytes",
        str(BUDGET),
    )
    target = context.get("target")
    if (
        context.get("schema") != "semaprax.project-agent-context.v1"
        or not isinstance(target, list)
        or len(target) != 4
        or target[0] != identity
        or not isinstance(context.get("query"), list)
        or context["query"][:4] != ["both", 1, BUDGET, 16]
    ):
        raise ValueError("Compiler did not return the exact requested project context")
    return context


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    actions = parser.add_subparsers(dest="action", required=True)
    for name in ("install", "inspect", "uninstall"):
        action = actions.add_parser(name, allow_abbrev=False)
        action.add_argument(
            "--project", type=Path, required=True, help="Existing project directory"
        )
        action.add_argument("--client", choices=("codex", "claude"), required=True)
        if name != "uninstall":
            action.add_argument(
                "--compiler",
                type=Path,
                required=True,
                help="Absolute path to a trusted compiler",
            )
            action.add_argument(
                "--id", required=True, help="Exact declaration identity"
            )
    options = parser.parse_args()
    project = options.project.resolve(strict=True)
    if not project.is_dir() or options.project.is_symlink():
        raise ValueError("Select an existing project directory directly")
    files = bundle()
    report = dict(action=options.action, client=options.client, version=VERSION)
    if options.action == "uninstall":
        storage.uninstall(project, options.client, files)
    else:
        manifest = project / "semaprax.toml"
        if not manifest.is_file() or manifest.is_symlink():
            raise ValueError("Expected semaprax.toml in the selected project")
        if options.action == "inspect":
            storage.inspect_files(project, options.client, files)
        report.update(
            root_id=options.id, context=query(project, options.compiler, options.id)
        )
        if options.action == "install":
            storage.install(project, options.client, files)
    print(json.dumps(report, sort_keys=True, separators=(",", ":")))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        print(f"Agent setup failed. {error}", file=sys.stderr)
        sys.exit(2)
