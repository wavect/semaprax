"""Start the private checker before importing the editor transport."""

import os
import subprocess


def validate(compiler, scratch):
    if (
        not os.path.isabs(compiler)
        or not os.path.isfile(compiler)
        or not os.path.isabs(scratch)
        or not os.path.isdir(scratch)
    ):
        raise ValueError("compiler and scratch must be absolute existing paths")


def project_args(manifest, wide, contracts):
    return [
        "check",
        str(manifest),
        "--editor-project",
        *(["--contracts"] if contracts else []),
        "--session",
        *(["--wide"] if wide else []),
        "--json",
    ]


def spawn(compiler, scratch, *, args=("check", "--session-json", "--editor-json")):
    validate(compiler, scratch)
    proc = subprocess.Popen(
        [compiler, *args],
        cwd=scratch,
        env={"PATH": os.defpath, "HOME": scratch, "TMPDIR": scratch, "LC_ALL": "C"},
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
    )
    try:
        for pipe in (proc.stdin, proc.stdout, proc.stderr):
            os.set_blocking(pipe.fileno(), False)
    except BaseException:
        reap(proc)
        raise
    return proc


def reap(proc):
    if proc.poll() is None:
        proc.kill()
    proc.wait()
    for pipe in (proc.stdin, proc.stdout, proc.stderr):
        if pipe is not None:
            pipe.close()
