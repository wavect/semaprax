"""Compare a checked 64-by-64 linked-label sweep with 256 independent queries."""

import argparse
from pathlib import Path
import sys
import tempfile

import tiktoken

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[3] / "scripts/graph_review"))
import linked_review as linked  # noqa: E402
import linked_rules as rules  # noqa: E402
import linked_wide as wide  # noqa: E402

review = linked.review
require = linked.require
ROOT = "wide_inputs.root"
SINK = {"kind": "return"}


def source():
    in_fields = "".join(
        f'    @id("wide_inputs.in.f{i:02}") f{i:02}: i64,\n' for i in range(64)
    )
    out_fields = "".join(
        f'    @id("wide_inputs.out.f{i:02}") f{i:02}: i64,\n' for i in range(64)
    )
    values = "".join(
        f"        f{i:02}: if input.f{i:02} > 0 {{ input.f{(i + 1) % 64:02} }} else {{ 7 }},\n"
        for i in range(64)
    )
    return (
        f'module ifc.wide_inputs;\n\n@id("wide_inputs.in") record Input {{\n{in_fields}}}\n\n'
        f'@id("wide_inputs.out") record Output {{\n{out_fields}}}\n\n'
        f'@id("{ROOT}") fn root(input: Input) -> Output {{\n    Output {{\n{values}    }}\n}}\n'
        '@id("wide_inputs.main") fn main() -> i64 { 0 }\n'
    ).encode()


def measure(adapter, scratch):
    require(
        adapter.is_absolute() and scratch.is_absolute() and scratch.is_dir(),
        "absolute paths required",
    )
    encodings = {
        name: tiktoken.get_encoding(name) for name in ("o200k_base", "cl100k_base")
    }

    def cost(raw):
        text = raw.decode("utf-8")
        return {
            "bytes": len(raw),
            **{
                name: len(enc.encode(text, disallowed_special=()))
                for name, enc in encodings.items()
            },
        }

    def total(messages):
        sizes = [cost(raw) for raw in messages]
        return {key: sum(row[key] for row in sizes) for key in sizes[0]}

    with tempfile.TemporaryDirectory(dir=scratch, prefix="wide-inputs-") as temp:
        src = Path(temp) / "wide_inputs.spx"
        raw_source = source()
        src.write_bytes(raw_source)
        checked = linked.checked(
            adapter, src, scratch, interfaces=True, structured=True
        )
        doc, header = checked
        description = wide.describe(doc, ROOT, SINK)
        interface, policy = description["interface"], description["template"]
        sources, sinks = interface["sources"], interface["sinks"]
        require(len(sources) == len(sinks) == 64, "axis drift")
        require(
            sources
            == [dict(index=0, field=f"wide_inputs.in.f{i:02}") for i in range(64)],
            "source selector order",
        )
        require(
            sinks
            == [
                dict(kind="return", field=f"wide_inputs.out.f{i:02}") for i in range(64)
            ],
            "sink selector order",
        )
        policy["labels"] = [["secret"] for _ in sources]
        policy["allow"] = [
            dict(
                data=["secret"] if i % 2 == 0 else [],
                control=["secret"] if i % 2 else [],
            )
            for i in range(64)
        ]
        policy_raw = review.encode(policy)
        result = wide.analyze(checked, policy_raw)
        full = wide.render(result)
        compact = wide.render(result, compact=True)
        replay = wide.analyze(
            linked.checked(adapter, src, scratch, interfaces=True, structured=True),
            policy_raw,
        )
        wide.render(replay, prior=full)
        wide.render(replay, compact=True, prior=compact)
        parts = result["parts"]
        require(len(parts) == 4, "partition count")
        expected_routes = []
        policies, answers = [], []
        independent_work = independent_steps = independent_shape = 0
        for part_index, part in enumerate(parts):
            offset = part_index * 16
            part_sources = sources[offset : offset + 16]
            require(
                part["sources"] == part_sources
                and part["sinks"] == sinks
                and len(part["rows"]) == 64,
                "partition axes",
            )
            for i, sink in enumerate(sinks):
                question = dict(
                    schema="semaprax.linked-policy.v2",
                    root=ROOT,
                    sources=part_sources,
                    sink={**sink, "require_visit": True},
                )
                raw = review.encode(question)
                answer = linked.evaluate(checked, raw)
                instrumented = linked.structures.Analysis(doc)
                replay = instrumented.run(question)
                require(
                    replay["findings"] == answer["findings"]
                    and replay["work"] == answer["work"],
                    "independent replay drift",
                )
                require(
                    part["rows"][i]
                    == {key: answer[key] for key in ("boundaries", "findings")},
                    "partition finding drift",
                )
                require(
                    all(
                        part[k] == answer[k]
                        for k in ("calls", "referenced", "modules", "work")
                    ),
                    "partition traversal drift",
                )
                require(answer["boundaries"] == 1, "boundary count")
                actual = {(f["source"] + offset, f["mode"]) for f in answer["findings"]}
                expected = {(i, "control"), ((i + 1) % 64, "data")}
                expected = {
                    (j, mode) for j, mode in expected if offset <= j < offset + 16
                }
                require(
                    actual == expected and len(answer["findings"]) == len(expected),
                    "pair or multiplicity mismatch",
                )
                single = dict(
                    sources=part_sources,
                    sinks=[sink],
                    rows=[
                        dict(
                            boundaries=answer["boundaries"], findings=answer["findings"]
                        )
                    ],
                )
                evaluation = rules.evaluate(
                    single, policy["labels"][offset : offset + 16], [policy["allow"][i]]
                )
                for _, local_source, mode, label, count, allowed in evaluation[
                    "routes"
                ]:
                    expected_routes.append(
                        [i, local_source + offset, mode, label, count, allowed]
                    )
                independent_work += answer["work"]
                independent_steps += instrumented.steps
                independent_shape += instrumented.shape_work
                policies.append(raw)
                answers.append(review.encode(answer))
        expected_routes.sort()
        evaluation = result["evaluation"]
        require(
            evaluation
            == dict(decision="deny", visits=[1] * 64, routes=expected_routes),
            "combined decision or multiplicity mismatch",
        )
        require(
            len(expected_routes) == 128
            and any(r[5] for r in expected_routes)
            and any(not r[5] for r in expected_routes),
            "allow/deny coverage",
        )
        for i in (15, 16, 31, 32, 47, 48, 63, 0):
            require(
                any(
                    r[0] == i and r[1] == (i + 1) % 64 and r[2] == "data"
                    for r in expected_routes
                ),
                "partition boundary data",
            )
            require(
                any(
                    r[0] == i and r[1] == i and r[2] == "control"
                    for r in expected_routes
                ),
                "partition boundary control",
            )
        require(
            src.read_bytes() == raw_source and linked.pins(adapter) == header["tools"],
            "input or adapter drift",
        )
        return dict(
            schema="semaprax.linked-wide-inputs-benchmark.v1",
            authority="none",
            source_digest=review.digest(raw_source),
            driver_digest=review._file_digest(Path(__file__)),
            subject=header,
            tokenizer_version=tiktoken.__version__,
            sources=64,
            sinks=64,
            pairs_checked=4096,
            independent_queries=256,
            routes=len(expected_routes),
            allowed=sum(r[5] for r in expected_routes),
            denied=sum(not r[5] for r in expected_routes),
            work=dict(
                shared=sum(p["work"] for p in parts),
                independent=independent_work,
                steps=sum(p["steps"] for p in parts),
                shape_work=sum(p["shape_work"] for p in parts),
                independent_steps=independent_steps,
                independent_shape_work=independent_shape,
            ),
            costs=dict(
                source=cost(raw_source),
                policy=cost(policy_raw),
                independent_policies=total(policies),
                independent_results=total(answers),
                compact_receipt=cost(compact),
                full_receipt=cost(full),
            ),
            pins=dict(
                policy=review.digest(policy_raw),
                compact=review.digest(compact),
                full=review.digest(full),
                independent=review.digest(b"".join(answers)),
            ),
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--adapter", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    sys.stdout.buffer.write(review.encode(measure(args.adapter, args.scratch)))


if __name__ == "__main__":
    main()
