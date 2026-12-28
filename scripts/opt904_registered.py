"""One diagnostic-only delta to the frozen earlier #904 observer."""
import hashlib
import json
from pathlib import Path

import source_byte_inverse


MANIFEST = "fadd111481712be4e04c5b2714cbf37d9e1845f850bb1fe4dab5e795849a0964"
RECEIPT = "c709fe2dd55556463c3d52bd2b39243b9b8600f290b1ea47ebf4a0e5c1cfc0f0"
ROOT = "src/hir/validation.rs"
LEXICAL = "src/hir/validation/lexical_exit.rs"
BINDING = "src/hir/validation/lexical_exit/matched_observation.json"
OBSERVER = "src/hir/validation/lexical_exit/matched_observation.rs"

# Run inside the selected inverse test, outside all measured accounts.
CONTROL = """    let capture = Capture::begin();
    observe_frame_request::<u64>(1);
    observe_frame_acquired::<u64>(1);
    observe_frame_layout(std::any::type_name::<u64>(), 8, 8);
    observe_frame_request::<i64>(2);
    observe_frame_acquired::<i64>(2);
    observe_frame_request::<u64>(4);
    observe_frame_acquired::<u64>(4);
    let (frame, log) = capture.finish();
    assert!(!frame.overflow);
    assert_eq!((frame.requests, frame.requested_capacity, frame.acquired_capacity), (1, 4, 4));
    assert_eq!(&log.requested[..log.requests], &[4]);
    assert_eq!(&log.acquired[..log.acquisitions], &[4]);
    let repeated = Capture::begin();
    observe_frame_request::<u64>(8);
    observe_frame_acquired::<u64>(8);
    observe_frame_layout(std::any::type_name::<u64>(), 8, 8);
    observe_frame_layout(std::any::type_name::<i64>(), 8, 8);
    let (conflict, log) = repeated.finish();
    assert!(conflict.overflow);
    assert_eq!((log.requests, log.acquisitions), (0, 0));
"""


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def replace(data, before, after):
    require(data.count(before) == 1, "unexpected observation splice")
    return data.replace(before, after)


def inverse(data, row):
    require(len(data) == row["length"] and digest(data) == row["sha256"], "observer source drift")
    original = source_byte_inverse.replay(data, (
        (e["start"], e["end"], e["before"], e["current"]) for e in row["edits"]
    ))
    require(len(original) == row["before_length"] and digest(original) == row["before_sha256"],
            "observer inverse drift")
    return original


def overlay(image, sources, calls_last):
    """Keep the original inverse, relocating literal spans for the extra hooks."""
    require(image["name"] == "old", "registered diagnostic requires earlier image")
    for row in image["sources"]:
        data = sources[row["path"]]
        require(len(data) == row["bytes"] and digest(data) == row["sha256"], "frozen source drift")
    binding = json.loads(sources[BINDING])
    rows = binding["rows"]
    originals = {path: inverse(sources[path], row) for path, row in rows.items()}
    call = rows[ROOT]["edits"][0]["current"]
    registered = replace(call, "observe_frame_layout(",
                         "observe_frame_layout(std::any::type_name::<Frame<'static>>(), ")
    changed = {ROOT: replace(sources[ROOT], call.encode(), registered.encode())}
    rows[ROOT]["edits"][0]["current"] = registered

    text = sources[LEXICAL].decode()
    extra = []
    for before, after, count in (
        ("struct FrameRequests {", "struct FrameRequests {\n    registered: Option<&'static str>,", 1),
        ("fn observe_frame_layout(size:", "fn observe_frame_layout(label: &'static str, size:", 1),
        ("            report.size = size;", """            if report.registered.is_some_and(|prior| prior != label) {
                report.overflow = true;
            }
            report.registered = Some(label);
            report.size = size;""", 1),
        ('''    if !std::any::type_name::<T>().ends_with("::validate_expr_iterative_effects::Frame") {''',
         """    if !FRAME_REQUESTS.with(|cell| {
        cell.get().and_then(|report| report.registered) == Some(std::any::type_name::<T>())
    }) {""", 2),
    ):
        require(text.count(before) == count, "unexpected earlier type filter")
        text = text.replace(before, after)
        extra.extend(dict(current=after, before=before) for _ in range(count))
    changed[LEXICAL] = text.encode()
    rows[LEXICAL]["edits"].extend(extra)

    for path, data in changed.items():
        row = rows[path]
        starts = {}
        for edit in row["edits"]:
            literal = edit["current"].encode()
            start = data.index(literal, starts.get(literal, 0))
            starts[literal] = start + len(literal)
            edit.update(start=start, end=start + len(literal))
        row["edits"].sort(key=lambda e: e["start"])
        row.update(length=len(data), sha256=digest(data))
        require(inverse(data, row) == originals[path], "changed predecessor")
    changed[BINDING] = (json.dumps(binding, indent=2) + "\n").encode()
    observer = replace(calls_last(sources[OBSERVER], image),
                       digest(sources[BINDING]).encode(), digest(changed[BINDING]).encode())
    anchor = b"fn complete_actual_image_source_and_observer_inverse_refuse_drift() {\n"
    changed[OBSERVER] = replace(observer, anchor, anchor + CONTROL.encode())
    return changed


def receipt():
    raw = (Path(__file__).resolve().parents[1] /
           "docs/evidence/opt-legacy-20261227/calls-last.json").read_bytes()
    require(digest(raw) == RECEIPT, "retained diagnostic drift")
    return json.loads(raw)


def compare(groups, refusal, retained):
    require(refusal == retained["calls64_refusal"], "earlier calls64 refusal changed")
    records = retained["records"]
    require(list(groups) == [r["source_sha256"] for r in records], "earlier fixture order changed")
    for prior, cases in zip(records, groups.values()):
        full = cases["full"]
        # The old observer missed both capacity fields. Keep allocator metrics
        # independent, compare all outcomes and the complete accepted graph hash.
        for key in ("source_bytes", "accepted_graph_sha256", "frame_size", "frame_align",
                    "replacement_bill", "joins", "variant_views", "arm_views", "finishes", "paid"):
            require(full[key] == prior[key], f"earlier full observation changed: {key}")
        for case, row in cases.items():
            outcome = prior["cases"][case]
            require({key: row[key] for key in outcome} == outcome, f"earlier outcome changed: {case}")
