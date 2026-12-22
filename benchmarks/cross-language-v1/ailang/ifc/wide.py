"""Measure a 16-by-64 linked-label review against independent leaf reviews.

Requires the checked structured adapter and locally cached tiktoken encodings.
All work is local; output is deterministic JSON evidence, not an authority.
"""

import argparse
from pathlib import Path
import sys
import tempfile

import tiktoken

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[3] / "scripts/graph_review"))
import linked_labels as labels  # noqa: E402
import linked_matrix as matrix  # noqa: E402
import linked_review as cli  # noqa: E402

review = cli.review
require = cli.require
ROOT = "wide.root"
SINK = {"kind": "return"}


def source():
    fields = "".join(f'    @id("wide.out.f{i:02}") f{i:02}: i64,\n' for i in range(64))
    params = ", ".join(f"p{i}: i64" for i in range(16))
    values = "".join(
        f"        f{i:02}: if p{i % 16} > 0 {{ p{(i + 1) % 16} }} else {{ 7 }},\n"
        for i in range(64)
    )
    return (
        f'module ifc.wide;\n\n@id("wide.out") record Out {{\n{fields}}}\n\n'
        f'@id("{ROOT}") fn root({params}) -> Out {{\n    Out {{\n{values}    }}\n}}\n'
        '@id("wide.main") fn main() -> i64 { 0 }\n'
    ).encode()


def measure(adapter, scratch):
    require(adapter.is_absolute() and scratch.is_absolute(), "absolute paths required")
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

    with tempfile.TemporaryDirectory(dir=scratch, prefix="wide-linked-") as temp:
        src = Path(temp) / "wide.spx"
        raw_source = source()
        src.write_bytes(raw_source)
        checked = cli.checked(adapter, src, scratch, interfaces=True, structured=True)
        doc, header = checked
        description = labels.describe(doc, ROOT, SINK)
        policy = description["template"]
        policy["labels"] = [["secret"] for _ in description["interface"]["sources"]]
        policy["allow"] = [
            dict(data=[], control=[]) for _ in description["interface"]["sinks"]
        ]
        policy_raw = review.encode(policy)
        analyzed = labels.analyze(checked, policy_raw)
        trace = analyzed["trace"]
        receipt = labels.report(analyzed)
        full = labels.render(receipt)
        compact = labels.render(receipt, compact=True)
        require(receipt["decision"] == "deny", "expected denied label routes")
        require(len(trace["sources"]) == 16 and len(trace["sinks"]) == 64, "axis drift")

        policies, results = [], []
        independent_steps = independent_shape = 0
        for i, (sink, row) in enumerate(
            zip(trace["sinks"], trace["rows"], strict=True)
        ):
            question = dict(
                schema="semaprax.linked-policy.v2",
                root=ROOT,
                sources=trace["sources"],
                sink={**sink, "require_visit": True},
            )
            raw = review.encode(question)
            result = cli.evaluate(checked, raw)
            instrumented = cli.structures.Analysis(doc)
            replay = instrumented.run(question)
            require(
                replay["findings"] == result["findings"]
                and replay["work"] == result["work"],
                "instrumented replay mismatch",
            )
            independent_steps += instrumented.steps
            independent_shape += instrumented.shape_work
            require(
                row == {key: result[key] for key in ("boundaries", "findings")},
                "independent finding or witness mismatch",
            )
            require(
                all(
                    trace[k] == result[k]
                    for k in ("calls", "referenced", "modules", "work")
                ),
                "independent traversal mismatch",
            )
            require(row["boundaries"] == 1, "missing boundary")
            actual = {(f["source"], f["mode"]) for f in row["findings"]}
            expected = {(i % 16, "control"), ((i + 1) % 16, "data")}
            require(actual == expected and len(row["findings"]) == 2, "unexpected flow")
            # This explicitly checks present and absent modes for every source/sink pair.
            for j in range(16):
                require(
                    {mode for slot, mode in actual if slot == j}
                    == {mode for slot, mode in expected if slot == j},
                    "pair mismatch",
                )
            policies.append(raw)
            results.append(review.encode(result))
        routes = analyzed["evaluation"]["routes"]
        require(
            len(routes) == 128 and all(r[3:] == ["secret", 1, False] for r in routes),
            "label route mismatch",
        )
        matrix_policy = dict(
            schema="semaprax.linked-matrix-policy.v1", root=ROOT, sink=SINK
        )
        try:
            matrix.derive(doc, matrix_policy)
        except ValueError as error:
            require(
                str(error) == "derived policy size limit", "unexpected matrix refusal"
            )
            refusal = str(error)
        else:
            raise ValueError("expected expanded matrix refusal")
        work = trace["work"]
        require(
            work > 0 and trace["steps"] > 0 and trace["shape_work"] > 0,
            "missing sweep work",
        )
        # Every independent analysis traverses the same entire expression tree.
        independent_work = sum(review.decode(raw)["work"] for raw in results)
        require(
            independent_work == 64 * work and independent_work > work, "work mismatch"
        )
        require(src.read_bytes() == raw_source, "source drift")
        pins = labels.tools()
        require(pins == receipt["tools"], "tool drift")
        return dict(
            schema="semaprax.linked-wide-benchmark.v1",
            authority="none",
            source_digest=review.digest(raw_source),
            driver_digest=review._file_digest(Path(__file__)),
            subject=header,
            tools=pins,
            tokenizer_version=tiktoken.__version__,
            pairs_checked=1024,
            findings=128,
            matrix_refusal=refusal,
            work=dict(
                shared=work,
                independent=independent_work,
                steps=trace["steps"],
                shape_work=trace["shape_work"],
                independent_steps=independent_steps,
                independent_shape_work=independent_shape,
            ),
            costs=dict(
                source=cost(raw_source),
                label_policy=cost(policy_raw),
                independent_policies=total(policies),
                independent_results=total(results),
                compact_receipt=cost(compact),
                full_receipt=cost(full),
            ),
            pins=dict(
                policy=review.digest(policy_raw),
                compact=review.digest(compact),
                full=review.digest(full),
                independent=review.digest(b"".join(results)),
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
