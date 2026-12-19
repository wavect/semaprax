"""Compare pinned Rattle and independently compiled portable plans."""

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

from common import PINNED_TOKENIZERS, REPO_ROOT, TokenCounter, file_sha256, sha256, strict_json
from exprc_pair import CASES, layouts, limits, notation, require, run_fixed
from portable_grammar import expected_plan
from postfix_grammar import CORPUS_COUNT, CORPUS_SHA256, corpus, corpus_digest
from postfix_oracle import Refusal, evaluate


def accepted_corpus():
    words = corpus()
    require(len(words) == CORPUS_COUNT and corpus_digest(words) == CORPUS_SHA256, "corpus drift")
    result = []
    for word in words:
        try:
            rows = evaluate(word)
        except Refusal:
            continue
        result.append((word, rows[-1]["value"]))
    require(len(result) == 356, "accepted corpus drift")
    return result


def cases() -> list[tuple[str, bytes, int]]:
    result = list(CASES)
    seen = {source for _, source, _ in result}
    for index, (source, answer) in enumerate(accepted_corpus()):
        if source not in seen:
            result.append((f"corpus-{index:03d}", source, answer))
            seen.add(source)
    for name, source in (
        ("noncorpus-size-511", b"11+" + b"1+" * 13),
        ("noncorpus-size-512", b"11*" + b"1+" * 13),
    ):
        if source not in seen:
            result.append((name, source, evaluate(source)[-1]["value"]))
            seen.add(source)
    return result


def new_summary():
    return {
        encoding: {
            layout: {"semaprax": 0, "rattle": 0, "win": 0, "loss": 0, "tie": 0}
            for layout in ("minimal", "spaced")
        }
        for encoding in PINNED_TOKENIZERS
    }


def update_summary(summary, counter, layout, ours, upstream):
    for encoding in PINNED_TOKENIZERS:
        a, b = counter.count(ours, encoding), counter.count(upstream, encoding)
        row = summary[encoding][layout]
        row["semaprax"] += a
        row["rattle"] += b
        row["win" if a < b else "loss" if a > b else "tie"] += 1


def full_control(artifact, root):
    with open("/dev/full", "wb", buffering=0) as full:
        try:
            process = subprocess.run(
                [str(artifact)],
                stdin=subprocess.DEVNULL,
                stdout=full,
                stderr=subprocess.PIPE,
                cwd=root,
                timeout=30,
                preexec_fn=limits,
            )
        except (OSError, subprocess.SubprocessError) as error:
            raise RuntimeError("write-failure control could not run") from error
    require(process.returncode == 1, "write failure was not signaled")


def compare(exprc: Path, plans: Path, encoder: Path, images: list[bytes], root: Path) -> dict:
    from independent_proof import encode

    exprc, plans, encoder, root = map(Path, (exprc, plans, encoder, root))
    for executable in (exprc, plans, encoder):
        require(
            executable.is_absolute() and executable.is_file() and os.access(executable, os.X_OK),
            "expected an absolute executable",
        )
    require(root.is_dir(), "missing work directory")
    receipt_path = REPO_ROOT / "proofs/postfix/exprc-observations.json"
    prior = strict_json(receipt_path.read_bytes(), "exprc record")
    require(file_sha256(exprc) == prior["exprc"], "unexpected Rattle CLI build")
    records = cases()
    require(len(images) == len(records), "missing approved images")
    corpus_words = {word for word, _ in accepted_corpus()}
    fixed_words = {source for _, source, _ in CASES}
    counter = TokenCounter()
    totals = {group: new_summary() for group in ("fixed_nine", "accepted_corpus")}
    digest = hashlib.sha256()
    artifact = root / "independent-pair-elf"
    plan_input = root / "independent-pair-source"
    full_checks = 0
    for index, ((name, source, answer), image) in enumerate(zip(records, images, strict=True)):
        require(isinstance(image, bytes), "approved image must be bytes")
        fixed = source in fixed_words
        in_corpus = source in corpus_words
        expected_output = f"{answer}\n".encode("ascii")
        rattle = notation(source, answer)
        spaced, minimal = layouts(source)
        for layout, input_bytes, rattle_bytes in (
            ("minimal", minimal, rattle[:-1]),
            ("spaced", spaced, rattle),
        ):
            status, upstream, err = run_fixed([str(exprc)], rattle_bytes, root)
            require(
                (status, err) == (0, b"") and upstream == image, f"{name} Rattle image mismatch"
            )
            plan_input.write_bytes(input_bytes)
            status, plan, err = run_fixed([str(plans), str(plan_input)], b"", root)
            require(
                (status, plan, err) == (0, expected_plan(input_bytes.decode("ascii")), b""),
                f"{name} plan mismatch",
            )
            with tempfile.TemporaryDirectory(dir=root) as work:
                ours = encode(encoder, plan, Path(work))
            require(ours == image, f"{name} SEMAPRAX image mismatch")
            for label, blob in (("rattle", upstream), ("semaprax", ours)):
                artifact.write_bytes(blob)
                artifact.chmod(0o500)
                status, out, err = run_fixed([str(artifact)], b"", root)
                require(
                    (status, out, err) == (0, expected_output, b""), f"{name} {label} execution"
                )
                if fixed and layout == "minimal":
                    full_control(artifact, root)
                    full_checks += 1
                artifact.unlink()
            for group, present in (("fixed_nine", fixed), ("accepted_corpus", in_corpus)):
                if present:
                    update_summary(totals[group], counter, layout, input_bytes, rattle_bytes)
            for data in (
                source,
                layout.encode(),
                input_bytes,
                rattle_bytes,
                plan,
                image,
                expected_output,
            ):
                digest.update(len(data).to_bytes(8, "big"))
                digest.update(data)
        if name == "noncorpus-size-511":
            require(len(image) == 511, "511-byte boundary image mismatch")
        if name == "noncorpus-size-512":
            require(len(image) == 512, "512-byte boundary image mismatch")
    require(full_checks == 18, "missing checked-write controls")
    return {
        "schema": "semaprax.postfix-independent-pair.v1",
        "cases": len(records),
        "fixed_nine": len(CASES),
        "accepted_corpus": len(corpus_words),
        "noncorpus_boundaries": 2,
        "layouts_per_case": 2,
        "full_checks": full_checks,
        "tokenizers": PINNED_TOKENIZERS,
        "totals": totals,
        "transcript_sha256": digest.hexdigest(),
        "exprc": file_sha256(exprc),
        "plans": file_sha256(plans),
        "encoder": file_sha256(encoder),
        "exprc_receipt": file_sha256(receipt_path),
    }
