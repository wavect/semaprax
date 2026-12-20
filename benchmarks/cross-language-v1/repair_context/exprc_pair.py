"""Compare fixed postfix expressions in SEMAPRAX and Rattle exprc notation."""

import argparse
import os
from pathlib import Path
import resource
import subprocess
import tempfile

from common import (
    CheckedFailure,
    PINNED_TOKENIZERS,
    REPO_ROOT,
    TokenCounter,
    dumps,
    file_sha256,
    sha256,
    strict_json,
)
from postfix_oracle import evaluate

CASES = (
    ("sample", b"1 2 + 7 * ~\n", -21),
    ("subtract", b"72-", 5),
    ("negative", b"2\t7\r\n-", -5),
    ("balanced", b"56-92-*", -7),
    ("zero", b"0", 0),
    ("depth", b"98765432+++++++", 44),
    ("multiplication", b"99*" + b"9*" * 14, 1853020188851841),
    ("token_limit", b"1" + b"~" * 30, 1),
    ("whitespace", b"1" + b" " * 127, 1),
)
WORDS = {"+": "add", "-": "sub", "*": "mul", "~": "neg"}
MAX_ELF = 1024 * 1024


def require(condition, detail):
    if not condition:
        raise CheckedFailure("exprc_pair", detail)


def notation(source, expected):
    rows = evaluate(source)
    require(rows[-1]["value"] == expected, "oracle value changed")
    words = [WORDS.get(row["token"], row["token"]) for row in rows]
    require(
        all(
            word in ("add", "sub", "mul", "neg") or word in "0123456789" and len(word) == 1
            for word in words
        ),
        "unknown token",
    )
    return (" ".join(words) + "\n").encode("ascii")


def layouts(source):
    tokens = [r["token"].encode("ascii") for r in evaluate(source)]
    return b" ".join(tokens) + b"\n", b"".join(tokens)


def limits():
    resource.setrlimit(resource.RLIMIT_CPU, (15, 15))
    resource.setrlimit(resource.RLIMIT_FSIZE, (MAX_ELF, MAX_ELF))
    resource.setrlimit(resource.RLIMIT_AS, (512 * 1024 * 1024, 512 * 1024 * 1024))


def run_fixed(argv, data, root):
    env = {k: os.environ[k] for k in ("PATH", "LANG", "LC_ALL") if k in os.environ}
    with tempfile.TemporaryFile(dir=root) as stdout, tempfile.TemporaryFile(dir=root) as stderr:
        try:
            process = subprocess.run(
                argv,
                input=data,
                stdin=None,
                stdout=stdout,
                stderr=stderr,
                cwd=root,
                env=env,
                timeout=30,
                preexec_fn=limits,
            )
        except (OSError, subprocess.SubprocessError) as error:
            raise CheckedFailure("exprc_execution", str(error)) from error
        require(stdout.tell() <= MAX_ELF and stderr.tell() <= 65536, "output limit")
        stdout.seek(0)
        stderr.seek(0)
        return process.returncode, stdout.read(), stderr.read()


def measure(exprc=None, counter=None):
    sample = REPO_ROOT / "proofs/postfix/sample.post"
    require(
        sample.read_bytes() == CASES[0][1]
        and sha256(CASES[0][1])
        == "sha256:7c28614451bd1f13437af0b796e2d9ea7c2304106f27131a009c2ffcfdc71d40",
        "sample bytes changed",
    )
    records = []
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        if exprc is not None:
            exprc = Path(exprc)
            require(
                exprc.is_absolute() and exprc.is_file() and os.access(exprc, os.X_OK),
                "exprc must be an absolute executable",
            )
            prior = strict_json(
                (sample.parent / "exprc-observations.json").read_bytes(), "exprc record"
            )
            require(file_sha256(exprc) == prior["exprc"], "unexpected Rattle CLI build")
            require(len(prior["cases"]) == len(CASES), "Rattle case count")
        for index, (name, source, expected) in enumerate(CASES):
            rattle = notation(source, expected)
            spaced, compact = layouts(source)

            def cost(data):
                result = {"bytes": len(data), "sha256": sha256(data)}
                if counter is not None:
                    result.update({n: counter.count(data, n) for n in PINNED_TOKENIZERS})
                return result

            row = {
                "name": name,
                "value": expected,
                "semaprax_input": cost(source),
                "rattle_input": cost(rattle),
                "semaprax_spaced": cost(spaced),
                "semaprax_compact": cost(compact),
                "rattle_compact": cost(rattle[:-1]),
                "execution": None,
            }
            if exprc is not None:
                status, elf, err = run_fixed([str(exprc)], rattle, root)
                require(
                    status == 0
                    and not err
                    and elf[:7] == b"\x7fELF\x02\x01\x01"
                    and len(elf) >= 64,
                    f"{name} compile",
                )
                require(
                    elf[18:20] == b"\x3e\x00" and elf[16:18] in (b"\x02\x00", b"\x03\x00"),
                    f"{name} architecture",
                )
                require(
                    run_fixed([str(exprc)], rattle[:-1], root) == (0, elf, b""),
                    f"{name} Rattle terminator changed the image",
                )
                pinned = prior["cases"][index]
                require(
                    pinned["name"] == name and sha256(elf) == pinned["execution"]["elf_sha256"],
                    f"{name} unrecognized Rattle executable",
                )
                artifact = root / name
                with artifact.open("xb") as out:
                    out.write(elf)
                artifact.chmod(0o500)
                require(artifact.read_bytes() == elf, f"{name} executable changed")
                status, out, err = run_fixed([str(artifact)], b"", root)
                require(
                    status == 0 and not err and out == f"{expected}\n".encode("ascii"),
                    f"{name} result",
                )
                row["execution"] = {
                    "elf_sha256": sha256(elf),
                    "elf_bytes": len(elf),
                    "stdout_sha256": sha256(out),
                }
            records.append(row)
        controls = None
        if exprc is not None:
            controls = 0
            for invalid in (b"", b"1 add\n", b"1 2\n", b"1 bad\n"):
                status, out, err = run_fixed([str(exprc)], invalid, root)
                require(status == 1 and not out and bool(err), "syntax refusal")
                controls += 1
    return {
        "schema": "semaprax.exprc-pair.v1",
        "cases": records,
        "syntax_refusals": controls,
        "exprc": file_sha256(exprc) if exprc else None,
        "tokenizers": PINNED_TOKENIZERS if counter else {},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exprc", type=Path)
    parser.add_argument("--verify-bytes", action="store_true")
    args = parser.parse_args()
    result = measure(args.exprc, None if args.verify_bytes else TokenCounter())
    print(dumps(result).decode(), end="")


if __name__ == "__main__":
    main()
