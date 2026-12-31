#!/usr/bin/env python3
"""Read two isolated macOS client inventories without submitting a model prompt."""

import argparse
import json
import select
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent


def inventory(w, p, name, client):
    home = w / "home"
    script = [client]

    def dump(obj):
        return json.dumps(obj) + "\n"

    if name == "codex":
        script += ["app-server", "--listen", "stdio://"]
        request = (
            dump(
                dict(
                    id=1,
                    method="initialize",
                    params=dict(
                        clientInfo=dict(name="probe", version="0.1.0"), capabilities={}
                    ),
                )
            )
            + dump(dict(method="initialized"))
            + dump(
                dict(
                    id=2,
                    method="skills/list",
                    params=dict(cwds=[str(p)], forceReload=True),
                )
            )
        )
    else:
        script += [
            "--print",
            "--verbose",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--no-session-persistence",
            "--strict-mcp-config",
            "--setting-sources",
            "user,project",
        ]
        request = dump(
            dict(
                type="control_request",
                request_id="1",
                request=dict(subtype="initialize"),
            )
        )
    cmd = [
        "/usr/bin/sandbox-exec",
        "-D",
        f"ROOT={w}",
        "-D",
        f"CLIENT={Path(client).resolve()}",
        "-p",
        '(version 1)(allow default)(deny network*)(deny file-read-data (subpath "/Users") (subpath "/Volumes"))(allow file-read-data (subpath (param "ROOT")) (literal (param "CLIENT")))(deny file-write*)(allow file-write* (subpath (param "ROOT")) (literal "/dev/null"))',
        *script,
    ]
    env = dict(
        HOME=str(home),
        TMPDIR=str(w / "tmp"),
        CODEX_HOME=str(home / ".codex"),
        CLAUDE_CONFIG_DIR=str(home / ".claude"),
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
        XDG_CACHE_HOME=str(home / "cache"),
        PATH="/usr/bin:/bin:/usr/sbin:/sbin",
        TERM="dumb",
        LC_ALL="C",
    )
    with subprocess.Popen(
        cmd,
        cwd=p,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
    ) as proc:
        proc.stdin.write(request.encode())
        if name == "claude":
            proc.stdin.close()
        deadline = time.monotonic() + 12
        lines = []
        try:
            while (
                time.monotonic() < deadline
                and select.select(
                    [proc.stdout], [], [], max(0, deadline - time.monotonic())
                )[0]
            ):
                line = proc.stdout.readline(1048576)
                if not line:
                    break
                obj = json.loads(line)
                lines.append(obj)
                if obj.get("id") == 2 or obj.get("type") == "control_response":
                    break
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()

    if name == "codex":
        result = next(row["result"] for row in lines if row.get("id") == 2)
        (group,) = result["data"]
        assert Path(group["cwd"]) == p
        rows = [
            {"path": item["path"], "scope": item["scope"], "enabled": item["enabled"]}
            for item in group["skills"]
            if item["name"] == "semaprax"
        ]
    else:
        response = next(
            row["response"] for row in lines if row.get("type") == "control_response"
        )
        rows = [
            {"scope": item["source"], "description": item["description"]}
            for item in response["response"]["commands"]
            if item["name"] == "semaprax"
        ]
    version = subprocess.run(
        [*cmd[:7], client, "--version"],
        env=env,
        cwd=p,
        timeout=10,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    return dict(client=version, skills=rows)


def probe(args, name, client):
    with tempfile.TemporaryDirectory(
        prefix="skill-inventory-", dir=args.scratch
    ) as area:
        root = Path(area).resolve()
        project = root / "project"
        home = root / "home"
        (root / "tmp").mkdir()
        (home / ".codex").mkdir(parents=True)
        (home / ".codex/config.toml").write_text(
            f'[projects.{json.dumps(str(project))}]\ntrust_level = "trusted"\n'
        )
        shutil.copytree(HERE.parent / "examples/calculator-project", project)
        (project / ".git").mkdir()
        family = ".agents" if name == "codex" else ".claude"
        path = project / family / "skills/semaprax/SKILL.md"

        def inspect():
            return inventory(root, project, name, str(client))

        def setup(action):
            cmd = [
                sys.executable,
                "-IB",
                str(HERE / "setup-agent.py"),
                action,
                "--client",
                name,
                "--project",
                str(project),
            ]
            if action == "install":
                cmd.extend(["--id", "calculator.add", "--compiler", str(args.compiler)])
            subprocess.run(
                cmd, cwd=project, timeout=30, check=True, stdout=subprocess.DEVNULL
            )

        before = inspect()
        assert not before["skills"]
        setup("install")
        installed = inspect()
        assert path.is_file() and len(installed["skills"]) == 1
        item = installed["skills"][0]
        if name == "codex":
            assert item["enabled"] and Path(item["path"]) == path
        else:
            assert item["scope"] == "project" and "SEMAPRAX" in item["description"]
        other = (
            home
            / (".codex" if name == "codex" else ".claude")
            / "skills/semaprax/SKILL.md"
        )
        other.parent.mkdir(parents=True, exist_ok=True)
        other.write_text(
            "---\nname: semaprax\ndescription: Personal test marker.\n---\nLocal control.\n"
        )
        collision = inspect()
        setup("uninstall")
        personal = inspect()
        assert not path.exists() and len(personal["skills"]) == 1
        if name == "codex":
            assert Path(personal["skills"][0]["path"]) == other
        else:
            assert "Personal test marker" in personal["skills"][0]["description"]
        other.unlink()
        removed = inspect()
        assert not removed["skills"]
        assert (
            len(
                {x["client"] for x in (before, installed, collision, personal, removed)}
            )
            == 1
        )
        return dict(
            client=before["client"],
            name="semaprax",
            project_source=str(path),
            before=[],
            installed=installed["skills"],
            collision=collision["skills"],
            personal=personal["skills"],
            removed=[],
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "scratch", "codex", "claude"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args()
    if sys.platform != "darwin" or not all(
        path.is_absolute() for path in vars(args).values()
    ):
        parser.error("requires macOS and absolute paths")
    for name in ("codex", "claude"):
        print(
            json.dumps(probe(args, name, getattr(args, name)), sort_keys=True),
            flush=True,
        )


if __name__ == "__main__":
    main()
