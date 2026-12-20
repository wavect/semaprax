"""Compare a proved module compiler's fixed images with release and Rattle."""

from pathlib import Path
import tempfile

from common import REPO_ROOT, dumps, file_sha256, run_ok, sha256, strict_json
from exprc_pair import CASES, notation, require, run_fixed
from launch_pairs import measure, summarize
from postfix_oracle import validate
from production_replay import sources_for

HERE = REPO_ROOT / "proofs/postfix"
SCHEMA = "semaprax.module-pair.v1"


def receipts():
    paths = {
        name: HERE / (name + "-observations.json")
        for name in ("native-isa", "production", "exprc", "packed")
    }
    data = {name: strict_json(path.read_bytes(), name) for name, path in paths.items()}
    refs = {name: file_sha256(path) for name, path in paths.items()}
    return data, refs


def packed_index(receipt):
    index = {}
    for row in receipt["metrics"]["cases"]:
        key = row["source"]
        value = row["packed"]
        if key in index:
            require(
                index[key]["image"] == value["image"]
                and index[key]["bytes"] == value["bytes"],
                "inconsistent packed evidence",
            )
        index[key] = value
    return index


def sizes(rows, side):
    entries = [(r[side]["bytes"], r["module"]["bytes"]) for r in rows]
    return {
        "baseline": sum(a for a, _ in entries),
        "module": sum(b for _, b in entries),
        "wins": sum(b < a for a, b in entries),
        "ties": sum(b == a for a, b in entries),
        "losses": sum(b > a for a, b in entries),
    }


def compare(spx, exprc, images: list[bytes], root: Path, *, check_branch):
    spx, exprc, root = Path(spx), Path(exprc), Path(root)
    require(
        spx.is_absolute()
        and exprc.is_absolute()
        and root.is_absolute()
        and root.is_dir()
        and not any(root.iterdir()),
        "fresh root and absolute tools required",
    )
    require(type(images) is list and len(images) == len(CASES), "module image count")
    data, references = receipts()
    prod, native, rattle = data["production"], data["native-isa"], data["exprc"]
    require(
        file_sha256(spx) == prod["compiler"]["executable_sha256"]
        and file_sha256(exprc) == rattle["exprc"],
        "compiler identity",
    )
    packed = packed_index(data["packed"])
    expected_rows = prod["native"]["cases"]
    require(
        len(expected_rows)
        == len(native["cases"])
        == len(rattle["cases"])
        == len(CASES),
        "receipt inventory",
    )
    # Every timed input also has an independent encoder and proof receipt.
    for (_, source, _), image in zip(CASES, images, strict=True):
        require(
            type(image) is bytes and 64 <= len(image) <= 1024 * 1024, "image limits"
        )
        known = packed.get(sha256(source))
        require(known is not None, "missing packed receipt")
        require(
            known["image"] == sha256(image) and known["bytes"] == len(image),
            "packed image drift",
        )
    with tempfile.TemporaryDirectory(prefix="module-pair-", dir=root) as tmp:
        work = Path(tmp)
        modules = sources_for(spx, work)
        rows, rattle_pairs, release_pairs = [], [], []
        for i, ((name, source, answer), image, module, old, isa, other) in enumerate(
            zip(
                CASES,
                images,
                modules,
                expected_rows,
                native["cases"],
                rattle["cases"],
                strict=True,
            )
        ):
            require(
                old["name"] == isa["name"] == other["name"] == name
                and old["value"] == other["value"] == answer,
                "case identity",
            )
            require(
                old["source"] == other["semaprax_input"]["sha256"] == sha256(source),
                "source identity",
            )
            require(
                old["generated"] == sha256(module)
                and validate(source, module)[-1]["value"] == answer,
                "module identity",
            )
            case = work / ("case-" + str(i))
            case.mkdir()
            (case / "test.spx").write_bytes(module)
            target = case / "release"
            run_ok(
                [
                    str(spx),
                    "build",
                    "test.spx",
                    "--target",
                    "native",
                    "-o",
                    str(target),
                ],
                case,
                timeout=60,
            )
            release = target.read_bytes()
            require(
                sha256(release) == old["image"] == isa["image"]
                and len(release) == isa["bytes"]
                and (case / "test.spx").read_bytes() == module,
                "release image drift",
            )
            if isa["helper"]:
                check_branch(isa, release)
            status, foreign, err = run_fixed(
                [str(exprc)], notation(source, answer), case
            )
            require(
                status == 0
                and not err
                and sha256(foreign) == other["execution"]["elf_sha256"]
                and len(foreign) == other["execution"]["elf_bytes"],
                "Rattle image drift",
            )
            expected = f"{answer}\n".encode("ascii")
            require(
                old["stdout"]
                == other["execution"]["stdout_sha256"]
                == sha256(expected),
                "receipt output drift",
            )
            for label, blob in (
                ("module", image),
                ("rattle", foreign),
                ("release", release),
            ):
                artifact = case / (label + "-run")
                with artifact.open("xb") as stream:
                    stream.write(blob)
                artifact.chmod(0o500)
                require(
                    artifact.read_bytes() == blob
                    and run_fixed([str(artifact)], b"", case) == (0, expected, b"")
                    and artifact.read_bytes() == blob,
                    "native execution",
                )
            rows.append(
                {
                    "name": name,
                    "source": sha256(source),
                    "value": answer,
                    "stdout": sha256(expected),
                    "generated": sha256(module),
                    "packed_match": sha256(source) in packed,
                    "module": {"image": sha256(image), "bytes": len(image)},
                    "rattle": {"image": sha256(foreign), "bytes": len(foreign)},
                    "release": {"image": sha256(release), "bytes": len(release)},
                }
            )
            rattle_pairs.append((source, (foreign, image)))
            release_pairs.append((source, (release, image)))
        evidence = {
            "schema": SCHEMA,
            "references": references,
            "spx": file_sha256(spx),
            "exprc": file_sha256(exprc),
            "cases": rows,
            "sizes_against_rattle": sizes(rows, "rattle"),
            "sizes_against_release": sizes(rows, "release"),
        }
        evidence["binding"] = sha256(dumps(evidence))
        timing = {
            "schema": "semaprax.module-pair-timings.v1",
            "binding": evidence["binding"],
            "against_rattle": [
                measure(CASES, rattle_pairs, work, ["against_rattle", evidence])
                for _ in range(9)
            ],
            "against_release": [
                measure(CASES, release_pairs, work, ["against_release", evidence])
                for _ in range(9)
            ],
        }
    verify(evidence, timing)
    return evidence, timing


def verify(evidence, timing):
    data, refs = receipts()
    require(
        type(evidence) is dict
        and evidence.get("schema") == SCHEMA
        and evidence.get("references") == refs,
        "evidence identity",
    )
    binding = evidence.get("binding")
    require(
        binding == sha256(dumps({k: v for k, v in evidence.items() if k != "binding"})),
        "binding drift",
    )
    require(
        evidence["spx"] == data["production"]["compiler"]["executable_sha256"]
        and evidence["exprc"] == data["exprc"]["exprc"],
        "compiler identity",
    )
    rows = evidence.get("cases")
    require(type(rows) is list and len(rows) == len(CASES), "case count")
    packed = packed_index(data["packed"])
    for (name, source, answer), row, old, isa, other in zip(
        CASES,
        rows,
        data["production"]["native"]["cases"],
        data["native-isa"]["cases"],
        data["exprc"]["cases"],
        strict=True,
    ):
        require(
            row["name"] == name == old["name"] == isa["name"] == other["name"]
            and row["value"] == answer == old["value"] == other["value"],
            "case identity",
        )
        require(
            row["source"]
            == sha256(source)
            == old["source"]
            == other["semaprax_input"]["sha256"]
            and row["generated"] == old["generated"],
            "source identity",
        )
        require(
            row["stdout"]
            == sha256(f"{answer}\n".encode())
            == old["stdout"]
            == other["execution"]["stdout_sha256"],
            "outcome",
        )
        require(
            row["release"] == {"image": isa["image"], "bytes": isa["bytes"]}
            and isa["image"] == old["image"],
            "release identity",
        )
        require(
            row["rattle"]
            == {
                "image": other["execution"]["elf_sha256"],
                "bytes": other["execution"]["elf_bytes"],
            },
            "Rattle identity",
        )
        known = packed.get(sha256(source))
        require(row["packed_match"] == (known is not None), "packed availability")
        require(known is not None, "missing packed receipt")
        require(
            row["module"] == {"image": known["image"], "bytes": known["bytes"]},
            "module image drift",
        )

    require(
        evidence["sizes_against_rattle"] == sizes(rows, "rattle")
        and evidence["sizes_against_release"] == sizes(rows, "release"),
        "summary drift",
    )
    require(
        type(timing) is dict
        and timing.get("schema") == "semaprax.module-pair-timings.v1"
        and timing.get("binding") == binding,
        "timing identity",
    )
    for key in ("against_rattle", "against_release"):
        require(
            type(timing.get(key)) is list and len(timing[key]) == 9, "timing rounds"
        )
        for result in timing[key]:
            require(
                result["schema"] == "semaprax.postfix-linux-launch.v1"
                and result["comparison"] == sha256(dumps([key, evidence]))
                and result["summary"] == summarize(CASES, result["samples"]),
                "timing replay",
            )
            require(
                result["platform"][::2] == ["Linux", "x86_64"]
                and result["clock"] == "perf_counter_ns"
                and result["warmups_per_side"] == 1
                and result["even_order"] == "ABBA BAAB"
                and result["odd_order"] == "BAAB ABBA",
                "timing method",
            )
    return True
