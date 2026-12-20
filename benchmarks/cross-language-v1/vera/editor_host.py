"""Exercise two explicit unsaved previews in an isolated VS Code development host."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as m


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("code", "compiler", "python", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--compare-reuse", action="store_true")
    args = parser.parse_args()
    for path in (args.code, args.compiler, args.python):
        m.require(
            path.is_absolute() and os.access(path, os.X_OK) and path.is_file(),
            "absolute executable required",
        )
    m.require(
        args.scratch.is_absolute() and args.scratch.is_dir(),
        "scratch directory required",
    )
    cold = launch(args, False)
    if not args.compare_reuse:
        print(json.dumps(cold, sort_keys=True))
        return
    warm = launch(args, True)
    m.require(
        cold["replies"] == warm["replies"]
        and cold["files"] == warm["files"]
        and cold["compiler"] == warm["compiler"]
        and cold["vscode"] == warm["vscode"],
        "editor drift",
    )
    print(
        json.dumps(
            dict(schema="semaprax.worker-host.v1", cold=cold, warm=warm), sort_keys=True
        )
    )


def launch(args, reuse):
    ext = m.ROOT / "editors/vscode"
    driver = m.ROOT / "scripts/graph_review/buffer_preview.py"
    host = ext / "test/extension-host/proof-preview.js"
    with tempfile.TemporaryDirectory(prefix="v7", dir=args.scratch) as area:
        root = Path(area).resolve()
        user, workspace, scratch, extensions = [
            root / name for name in ("u", "w", "s", "e")
        ]
        for sub in (
            user / "User",
            workspace,
            scratch,
            extensions,
            root / "home",
            root / "t",
        ):
            sub.mkdir(parents=True)
        settings = {
            "files.autoSave": "off",
            "chat.disableAIFeatures": True,
            "workbench.startupEditor": "none",
            "workbench.editor.enablePreview": False,
            "git.enabled": False,
            "semaprax.checkOnSave": False,
            "semaprax.checkWhileEditing": False,
            "semaprax.codeLens": False,
            "semaprax.compilerPath": str(args.compiler),
            "semaprax.proofPythonPath": str(args.python),
            "semaprax.proofDriverPath": str(driver),
            "semaprax.proofScratchPath": str(scratch),
            "semaprax.proofProfile": "body",
            "semaprax.proofReuse": reuse,
            "telemetry.telemetryLevel": "off",
        }
        (user / "User/settings.json").write_text(json.dumps(settings))
        data = m.fixtures("semaprax")["identity"]
        (workspace / "probe.spx").write_bytes(data)
        env = os.environ.copy()
        for key in ("ELECTRON_RUN_AS_NODE", "VSCODE_IPC_HOOK_CLI"):
            env.pop(key, None)
        env.update(
            HOME=str(root / "home"),
            TMPDIR=str(root / "t"),
            SPX_PREVIEW_FIXTURE=str(workspace),
            SPX_PROOF_REUSE="1" if reuse else "0",
        )
        command = [
            str(args.code),
            f"--user-data-dir={user}",
            f"--extensions-dir={extensions}",
            "--disable-workspace-trust",
            "--disable-gpu",
            "--disable-updates",
            "--skip-welcome",
            "--skip-release-notes",
            "--disable-telemetry",
            "--disable-extensions",
            "--disable-renderer-backgrounding",
            "--disable-background-timer-throttling",
            "--new-window",
            "--use-mock-keychain",
            "--password-store=basic",
            "--disable-extension=vscode.github-authentication",
            "--disable-extension=vscode.microsoft-authentication",
            f"--extensionDevelopmentPath={ext}",
            f"--extensionTestsPath={host}",
            str(workspace),
            str(workspace / "probe.spx"),
        ]
        log = root / "host.log"
        with log.open("wb") as stream:
            run = subprocess.run(
                command,
                env=env,
                cwd=root,
                stdout=stream,
                stderr=subprocess.STDOUT,
                timeout=100,
            )
        if run.returncode or not (root / "result.json").is_file():
            raise RuntimeError(log.read_bytes()[-3000:].decode(errors="replace"))
        result = json.loads((root / "result.json").read_bytes())
        m.require(
            not list(scratch.iterdir())
            and (workspace / "probe.spx").read_bytes() == data,
            "fixture drift",
        )
        result.update(
            schema="semaprax.local-proof-host.v1",
            compiler=m.file_hash(args.compiler),
            source=m.k.sha256(data),
            files={
                str(p.relative_to(m.ROOT)): m.file_hash(p)
                for p in [
                    host,
                    driver,
                    Path(__file__).resolve(),
                    *[
                        ext / name
                        for name in (
                            "proof-preview.js",
                            "proof-process.js",
                            "proof-worker.js",
                            "extension.js",
                            "package.json",
                        )
                    ],
                ]
            },
        )
        return result


if __name__ == "__main__":
    main()
