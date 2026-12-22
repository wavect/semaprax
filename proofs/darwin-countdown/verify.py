"""Build and validate trusted countdown source on a Darwin arm64 host."""

import argparse
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(
    0, str(Path(__file__).resolve().parents[2] / "scripts/verification_audit")
)
import check
import prove_induction
import regression
import review
import macho
import transfer
from macho import require

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SOURCE = ROOT / "benchmarks/cross-language-v1/vera/recursion/good.spx"
TEMPLATE = "sha256:e55953acea3bb05e0cf707b2107d0debeed1be5b34f165a243643e584df28119"
THEORY = "sha256:45024536142dc9c57e92591facea1193fa50930d3ee9b089dcd39b7f0358689d"
LINKED_THEORIES = {
    "Transfer.lean": "sha256:8c84166f5814e437baf813c5f063a30bb5ae1643fdd4f51def9a208a561eb815",
    "Return.lean": "sha256:738f5b12e9a6b0b7b84a030dd5fc8a5edd70d4983ee5f8571e83cc891ebffce4",
    "Exhaustion.lean": "sha256:68da8caa61f2245414c9c248fb599e4799ce43048c1716456e1efcba9e81bf4d",
    "entry.py": "sha256:4c2df7094ab495635ebd4b153b16cc3c6d13e77c139b2dfd0836c7c6eba8c4d2",
    "arena.py": "sha256:86d9f18fd25278f83a079a2f16b741fc4410e30b94422fb522a4c671b12b14bc",
    "Entry.lean": "sha256:cbe983afb5beaf4439bb984e1a39747ab528b79681efcc8e3f8d20c5e4d4f82e",
    "Arena.lean": "sha256:4bc334dbbaabbf877400188369df11cdf04398811c9d0a6dfbc05a9fbea669cb",
    "Runtime.lean": "sha256:e728759fab240add6eebdc5bdb38e1a52d7f673fcd3f497ce69436f900042bda",
    "exit_path.py": "sha256:936c4a2e0a4694e0c357d5c524cc83f5688f119635c7902e90a188f5870b5d0c",
    "Exit.lean": "sha256:b52a21cf9cc468e59a271a71fc77d8e48aafae4e506aa4ba4bf5b3453a175c6c",
    "Outcome.lean": "sha256:26a2a5bcfc820d0b723037b37918f985a0c48bfbd49e8db68f28d2d74618c932",
    "Frame.lean": "sha256:e2022a1d0087181a5c9020f9998d986bc7eda5d1c086a49c466df15f5073af55",
    "transfer.py": "sha256:92d7f97720f498637f7313f232f718cf2a74bd8f5f88955b7ec0bed8da72d2e5",
}
STUDY = (1, 3, 17, 254, 255, 300)


def argument(data):
    matches = re.findall(rb"    down\(([1-9][0-9]{0,4})\)\n", data)
    require(
        len(matches) == 1 and int(matches[0]) <= 65535,
        "expected positive countdown literal",
    )
    require(
        review.digest(data.replace(b"down(" + matches[0] + b")", b"down(3)", 1))
        == TEMPLATE,
        "unsupported source",
    )
    return int(matches[0])


def tools(args):
    result = prove_induction.tool_ids()
    result["validation"] = {
        p.name: regression.file_digest(p)
        for p in [
            HERE / "Countdown.lean",
            HERE / "Transfer.lean",
            HERE / "Return.lean",
            HERE / "entry.py",
            HERE / "arena.py",
            HERE / "Entry.lean",
            HERE / "Arena.lean",
            HERE / "Runtime.lean",
            HERE / "exit_path.py",
            HERE / "Exit.lean",
            HERE / "Outcome.lean",
            HERE / "Frame.lean",
            HERE / "Exhaustion.lean",
            HERE / "transfer.py",
            Path(check.__file__),
            *(
                HERE / (name + ".py")
                for name in ("verify", "machine", "state", "decode", "macho")
            ),
        ]
    }
    require(
        result["validation"]["Countdown.lean"] == THEORY, "unchecked theorem source"
    )
    require(
        all(result["validation"][k] == v for k, v in LINKED_THEORIES.items()),
        "unchecked linked theorem source",
    )
    result["host"] = dict(
        system=platform.system(), machine=platform.machine(), release=platform.release()
    )
    require(
        platform.system() == "Darwin" and platform.machine() == "arm64",
        "requires Darwin arm64",
    )
    for name in ("compiler", "clang", "lean"):
        p = getattr(args, name)
        require(p.is_absolute() and p.is_file(), "absolute trusted tools required")
        result[name] = regression.file_digest(p)
    return result


def theorem(lean, work):
    env = {"LC_ALL": "C", "TMPDIR": str(work), "PATH": "/usr/bin:/bin"}
    code, version, err = check.run_command([lean, "--version"], work, env=env)
    require(
        code == 0 and not err and version.startswith(b"Lean (version 4.34.0,"),
        "Lean 4.34.0 required",
    )
    code, out, err = check.run_command(
        [lean, "-j1", HERE / "Countdown.lean"], work, env=env
    )
    expected = []
    for name in (
        "frame_sound",
        "frame_total",
        "success_iff",
        "depth_failure_iff",
        "entry_boundary",
    ):
        axioms = (
            "propext, Quot.sound"
            if name == "frame_total"
            else "propext, Classical.choice, Quot.sound"
        )
        expected.append(f"'Countdown.{name}' depends on axioms: [{axioms}]")
    require(
        code == 0 and not err and out.decode().splitlines() == expected,
        "Lean proof or axiom inventory drift",
    )
    return dict(version=version.decode().strip(), output=review.digest(out))


def validate(args, data, work):
    # Z3 was selected by prove_induction.tool_ids before importing the executor.
    import machine

    n = argument(data)
    source = work / "probe.spx"
    source.write_bytes(data)
    proof = prove_induction.generate(args.compiler, source)
    require(
        proof["status"] == "proved"
        and {r["id"] for r in proof["functions"]} == {"app.main", "lib.down"},
        "source induction failed",
    )
    info = proof["input"]
    obs = regression.evaluate(
        args.compiler,
        work,
        data,
        info,
        dict(id="app.main", name="main", params=[], return_type_id="i64"),
        [],
    )
    expected = (
        dict(kind="returned", type="i64", value="0")
        if n < 255
        else dict(kind="call_depth_exceeded")
    )
    require(obs["outcome"] == expected, "unexpected interpreter outcome")
    (work / "bin").mkdir()
    (work / "bin/clang").symlink_to(args.clang)
    env = {
        "LC_ALL": "C",
        "TMPDIR": str(work),
        "PATH": str(work / "bin") + os.pathsep + "/usr/bin:/bin",
    }
    code, _, err = check.run_command(
        [args.compiler, "build", "probe.spx", "--target", "native", "-o", "app"],
        work,
        env=env,
    )
    require(code == 0 and not err, "native build refused")
    app = work / "app"
    require(
        not app.is_symlink()
        and app.resolve().parent == work
        and source.read_bytes() == data,
        "unexpected build output",
    )
    raw = review.read(app, macho.MAX_FILE)
    image = macho.parse(raw)
    result = machine.verify(image, n)
    linked_transfer = transfer.check(image, args.lean, work, argument=n)
    require(app.read_bytes() == raw, "linked image drift")
    code, out, err = check.run_command([app], work)
    require(
        (code, out, err)
        == ((0, b"0\n", b"") if n < 255 else (73, b"", machine.FORMAT % 256))
        and code == result["exit"],
        "native disagreement",
    )
    require(
        app.read_bytes() == raw and source.read_bytes() == data,
        "input or executable drift",
    )
    text = b"".join(
        image.word(pc).to_bytes(4, "little")
        for pc in range(image.text_start, image.text_end, 4)
    )
    return dict(
        input=info,
        induction=review.digest(review.encode(proof)),
        interpreter=obs["interpreter"],
        outcome=obs["outcome"],
        native=dict(exit=code, stdout=out.decode(), stderr=err.decode()),
        linked=review.digest(raw),
        text=review.digest(text),
        entry=image.entry,
        helper=image.symbols[machine.HELPER],
        validation=result,
        linked_transfer=linked_transfer,
    )


def generate(args):
    source = SOURCE if args.study else args.source
    data = review.read(source, 4096)
    n = argument(data)
    require(not args.study or n == 3, "study fixture drift")
    ids = tools(args)
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        lean = theorem(args.lean, Path(root))
        cases = []
        for i in STUDY if args.study else (n,):
            with tempfile.TemporaryDirectory(dir=root) as work:
                row = validate(
                    args,
                    data.replace(b"down(3)", f"down({i})".encode())
                    if args.study
                    else data,
                    Path(work),
                )
                require(row["input"]["compiler"] == ids["compiler"], "compiler drift")
                cases.append(row)
    require(
        tools(args) == ids and review.read(source, 4096) == data, "source or tool drift"
    )
    return dict(
        schema="semaprax.darwin-countdown.v4",
        authority="none",
        profile="linked-arm64-countdown.v4",
        assumptions=[
            "trusted-source-and-tools",
            "modeled-A64-subset",
            "disjoint-aligned-storage",
            "sufficient-stack",
            "ordinary-dyld-and-ABI",
            "modeled-status-push-and-ASCII-domain",
            "ABI-preserved-live-arena-and-stack",
            "successful-libc-and-IO",
            "unchanged-stack-guard",
        ],
        whole_backend_proved=False,
        tools=ids,
        lean=lean,
        cases=cases,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "clang", "lean", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--source", type=Path)
    mode.add_argument("--study", action="store_true")
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute private scratch required",
        )
        args.scratch = args.scratch.resolve()
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire = review.encode(generate(args))
        require(prior is None or prior == wire, "receipt drift")
        sys.stdout.buffer.write(wire)
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Countdown validation refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
