"""Measure identical scalar caller refreshes with two explicit local compilers."""

import argparse
import json
from hashlib import sha256
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rattle import paired_refresh
from rattle.common import require
from rattle.edit_matrix import fixture, change, request
from rattle.refresh import compiler_hash, session


def stale_control(exe, root):
    project, path = fixture(root, 100)
    subprocess.run(
        [exe, "fmt", project], check=True, timeout=30, stdout=subprocess.DEVNULL
    )
    manifest = (project / "semaprax.toml").read_text()
    original = {
        p: (project / p).read_text() for p in tomllib.loads(manifest)["sources"]
    }
    replies = []
    with session(exe, project) as (client, initial, _):
        current = initial
        for edit in ("shared", "stale", "repaired"):
            source = change(
                original[path], "shared" if edit == "shared" else "repaired"
            )
            sources = [
                dict(path=p, source=source if p == path else t)
                for p, t in original.items()
            ]
            ticket = request(
                client, initial if edit == "stale" else current, manifest, sources
            )
            reply, _ = client.receive(ticket, expected_error="SPX-G530")
            if edit == "stale":
                require("error" in reply, "stale_base_accepted")
            else:
                result = reply["result"]
                require(
                    result["workspace_revision"] != current
                    and not result["payload"]["generation_reused"],
                    "edit_not_adopted",
                )
                current = result["workspace_revision"]
            replies.append(sha256(client.last_frame).hexdigest())
    require(
        all((project / p).read_text() == s for p, s in original.items())
        and (project / "semaprax.toml").read_text() == manifest,
        "project_changed",
    )
    return replies


def measure(dev, agent):
    compilers = dict(baseline=dev, candidate=agent)
    hashes = {k: compiler_hash(v) for k, v in compilers.items()}
    controls = []
    with tempfile.TemporaryDirectory() as work:
        for name, exe in compilers.items():
            root = Path(work) / name
            root.mkdir()
            controls.append(stale_control(exe, root))
    require(controls[0] == controls[1], "different_stale_control")
    paired = paired_refresh.run(compilers)
    paired_refresh.verify(paired)
    require(paired["compiler_sha256"] == hashes, "compiler_changed")
    return dict(
        schema="semaprax.agent-refresh.v1",
        profile_sha256=compiler_hash(Path(__file__).with_name("agent-profile.toml")),
        driver_sha256=compiler_hash(Path(__file__)),
        controls=dict(
            zip(("shared", "stale_SPX_G530", "recovery"), controls[0], strict=True)
        ),
        paired=paired,
        publication_authority=False,
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--dev", required=True, type=Path)
    p.add_argument("--agent", required=True, type=Path)
    args = p.parse_args()
    print(
        json.dumps(
            measure(args.dev.resolve(strict=True), args.agent.resolve(strict=True)),
            indent=2,
        )
    )
