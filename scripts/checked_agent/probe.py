"""Run one local independent-client trial, then discard credentials and scratch."""

import json
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading

sys.path.insert(0, str(Path(__file__).resolve().parent))
from serve import Executor, Server, options


def main():
    args = options()
    tokens = {name: secrets.token_urlsafe(32) for name in ("alice", "bob")}
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        args.scratch = Path(root)
        executor = Executor(**vars(args))
        with Server(executor, tokens) as server:
            thread = threading.Thread(target=server.serve_forever)
            thread.start()
            try:
                result = subprocess.run(
                    [shutil.which("node"), Path(__file__).with_name("independent_client.mjs").resolve()],
                    input=(json.dumps({"base": server.base, **tokens}) + "\n").encode(),
                    cwd=root, env={"LC_ALL": "C", "TMPDIR": root},
                    capture_output=True, timeout=150,
                )
            finally:
                server.shutdown()
                thread.join()
        if list(Path(root).iterdir()):
            raise RuntimeError("child left scratch behind")
        if result.stderr:
            raise RuntimeError("unexpected client stderr")
        report = json.loads(result.stdout)
        print(json.dumps({**report, **executor.pins, "scratchEmpty": True}))
        if result.returncode or report.get("ok") is not True:
            raise SystemExit(1)


if __name__ == "__main__":
    main()
