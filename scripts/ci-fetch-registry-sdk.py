#!/usr/bin/env python3
"""Provision the frozen URL closure for offline registry and borrowed SDK tests."""

import argparse
import os
from pathlib import Path
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ('[package]\nname="ri06-url-owner"\nversion="0.1.0"\nedition="2021"\npublish=false\n'
            '\n[lib]\npath="src/lib.rs"\n\n[workspace]\n\n[dependencies]\n'
            'url_alias={package="url",version="=2.5.8"}\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offline", action="store_true", help="verify the provisioned cache without network")
    arguments = parser.parse_args()
    lock = (ROOT / "crates/semaprax-toolchain/src/fixtures/ri06-url-2.5.8.Cargo.lock").read_bytes()
    # This is a dependency-provisioning step, never a build or a lock update.
    with tempfile.TemporaryDirectory(prefix="semaprax-registry-sdk-fetch-", dir=os.environ.get("RUNNER_TEMP")) as directory:
        fixture = Path(directory)
        (fixture / "src").mkdir()
        (fixture / "src/lib.rs").write_text("// Dependency provisioning only.\n")
        (fixture / "Cargo.toml").write_text(MANIFEST)
        (fixture / "Cargo.lock").write_bytes(lock)
        command = [os.environ.get("CARGO", "cargo"), "fetch", "--locked"]
        if arguments.offline:
            command.append("--offline")
        for attempt in range(3):
            try:
                subprocess.run(command, cwd=fixture, check=True)
                break
            except subprocess.CalledProcessError:
                if attempt == 2:
                    raise
                time.sleep(15)
        if (fixture / "Cargo.lock").read_bytes() != lock:
            raise RuntimeError("registry SDK provisioning changed the frozen lock")


if __name__ == "__main__":
    main()
