"""Compare only adjacent, successfully reviewed open snapshots."""

from pathlib import Path
import sys

from session import obj, reply, failure, uri_of, version_of
from wire import require

# Reuse the standalone comparator without exposing its sibling modules
# as a search path to later editor requests.
_paths = sys.path[:]
try:
    sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "verification_audit"))
    from lint_delta import compare
finally:
    sys.path[:] = _paths


def answer(server, ident, params):
    require(set(params) == {"textDocument", "previousVersion"})
    item = obj(params["textDocument"])
    require(set(item) == {"uri", "version"})
    uri, version = uri_of(item), version_of(item)
    previous = version_of({"version": params["previousVersion"]})
    doc = server.docs.get(uri)
    if doc is None or doc.blocked or version != doc.version:
        return failure(ident, -32801, "Current document required")
    if not doc.review or not doc.previous_review:
        return failure(ident, -32803, "No adjacent checked reviews")
    baseline, old = doc.previous_review
    if previous != baseline:
        return failure(ident, -32801, "Previous version changed")
    result = compare(old, doc.review)
    # Large detailed inventories are available via lintReview on each
    # snapshot. This response is intentionally independent of their size.
    return reply(
        ident,
        dict(
            version=version,
            previousVersion=previous,
            before=old["source"],
            after=doc.review["source"],
            complete=result["complete"],
            passed=result["passed"],
            counts=result["counts"],
            addedFunctions=len(result["added_functions"]),
            removedFunctions=len(result["removed_functions"]),
            compilerWarnings=[
                old["compiler_warnings"],
                doc.review["compiler_warnings"],
            ],
        ),
    )
