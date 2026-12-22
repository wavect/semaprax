"""Plan code reuse for large v2 schemas. Preserve each occurrence's diagnostics."""

import json

REBASE = """@id("schema.generated.rebase")
fn rebase(code: i64, first: i64, stop: i64, delta: i64) -> i64
{
    if code >= first && code < stop { code + delta } else { code }
}"""


def plan(generator):
    # Admission visits syntactic children in preorder, and the emitter assigns
    # errors in that order. Precompute contiguous intervals without sharing.
    starts = {}
    paths = list(generator.schema.nodes)
    for path in paths:
        starts[path] = len(generator.rows)
        for _ in generator.body(generator.schema.nodes[path], path):
            pass
    # Never relocate a referenced address or a subtree containing one. Thus
    # $ref failures always fall outside the interval being translated.
    fixed = {""}
    for path in generator.schema.refs.values():
        while path:
            fixed.add(path)
            path = path.rpartition("/")[0]
    shared = {}
    previous = {}
    for i, path in enumerate(paths):
        if path in fixed:
            continue
        if generator.schema.structural:
            from structural import render

            key = render(generator.schema.nodes[path])
        else:
            key = json.dumps(
                generator.schema.nodes[path], sort_keys=True, ensure_ascii=True
            )
        if key not in previous:
            previous[key] = path
            continue
        original = previous[key]
        stop = next(
            (starts[p] for p in paths[i + 1 :] if not p.startswith(path + "/")),
            len(generator.rows),
        )
        delta = starts[path] - starts[original]
        shared[path] = original, starts[original], stop - delta, delta
    return shared, generator.rows
