"""Compare proof-supplied decimal ELF images with pinned Rattle exprc receipts."""

import argparse
from pathlib import Path
import tempfile

from common import CheckedFailure, REPO_ROOT, dumps, file_sha256, sha256, strict_json
from exprc_pair import CASES, notation, run_fixed
from model_guest import replay

HERE = REPO_ROOT / "proofs/postfix"
MAX_JSON = 20 * 1024 * 1024
MAX_ELF = 1024 * 1024


def require(ok, message):
    if not ok:
        raise CheckedFailure("decimal_pair", message)


def images_from_json(raw, receipt):
    require(type(raw) is bytes and len(raw) <= MAX_JSON, "image input limit")
    values = strict_json(raw, "decimal images")
    require(type(values) is list and len(values) == len(CASES), "image count")
    cases = receipt.get("cases")
    require(type(cases) is list and len(cases) == len(CASES), "receipt count")
    images = []
    for (name, source, answer), entry, value in zip(CASES, cases, values, strict=True):
        require(
            type(entry) is dict and entry.get("name") == name and entry.get("value") == answer,
            "receipt case",
        )
        require(entry.get("semaprax_input", {}).get("sha256") == sha256(source), "source drift")
        require(
            type(value) is str
            and 0 < len(value) <= MAX_ELF * 2
            and len(value) % 2 == 0
            and all(c in "0123456789abcdef" for c in value),
            "image encoding",
        )
        image = bytes.fromhex(value)
        execution = entry.get("execution")
        require(
            type(execution) is dict and sha256(image) == execution.get("elf_sha256"),
            "image not authorized by Rattle receipt",
        )
        require(
            image[:7] == b"\x7fELF\x02\x01\x01"
            and len(image) >= 64
            and image[18:20] == b"\x3e\x00",
            "image format",
        )
        require(execution.get("stdout_sha256") == sha256(f"{answer}\n".encode()), "output receipt")
        images.append(image)
    return images


def compare(runner: Path, exprc: Path, images_raw: bytes, root: Path):
    receipt_path = HERE / "exprc-observations.json"
    model_path = HERE / "model-observations.json"
    receipt = strict_json(receipt_path.read_bytes(), "exprc receipt")
    model = strict_json(model_path.read_bytes(), "model receipt")
    require(type(receipt) is dict and type(model) is dict, "receipt shape")
    images = images_from_json(images_raw, receipt)
    require(runner.is_absolute() and exprc.is_absolute(), "absolute executables required")
    require(file_sha256(exprc) == receipt.get("exprc") == model.get("exprc"), "compiler drift")
    require(file_sha256(runner) == model.get("runner"), "model runner drift")
    rows = []
    for (name, source, answer), entry, image in zip(CASES, receipt["cases"], images, strict=True):
        expected = f"{answer}\n".encode("ascii")
        status, upstream, err = run_fixed([str(exprc)], notation(source, answer), root)
        require(
            status == 0 and not err and sha256(upstream) == entry["execution"]["elf_sha256"],
            "regenerated Rattle image drift",
        )
        require(upstream == image, "SEMAPRAX and Rattle bytes differ")
        local = root / (name + "-semaprax")
        remote = root / (name + "-rattle")
        results = {}
        for label, artifact, data in (("semaprax", local, image), ("rattle", remote, upstream)):
            with artifact.open("xb") as stream:
                stream.write(data)
            artifact.chmod(0o500)
            require(artifact.read_bytes() == data, "image write drift")
            status, out, err = run_fixed([str(artifact)], b"", root)
            require(status == 0 and out == expected and not err, "native result")
            results[label] = {
                "image": sha256(data),
                "native_status": status,
                "native_stdout": sha256(out),
                "model": replay(runner, data, entry["execution"]["elf_sha256"], expected, root),
            }
        rows.append({"name": name, "value": answer, **results})
    return {
        "schema": "semaprax.decimal-pair.v1",
        "cases": rows,
        "runner": file_sha256(runner),
        "exprc": file_sha256(exprc),
        "exprc_receipt": file_sha256(receipt_path),
        "model_receipt": file_sha256(model_path),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runner", type=Path, required=True)
    parser.add_argument("--exprc", type=Path, required=True)
    parser.add_argument("--images", type=Path, required=True)
    args = parser.parse_args()
    with args.images.open("rb") as stream:
        raw = stream.read(MAX_JSON + 1)
    with tempfile.TemporaryDirectory() as work:
        result = compare(args.runner, args.exprc, raw, Path(work))
    print(dumps(result).decode(), end="")


if __name__ == "__main__":
    main()
