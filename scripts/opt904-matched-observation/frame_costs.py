"""Offline diagnostic only. Both historical runs failed qualification."""
import gzip
import io
import json
from pathlib import Path
import runpy
import sys

HERE = Path(__file__).resolve().parent
EVIDENCE = HERE.parents[1] / "docs/evidence/opt-legacy-20261227"
sys.path.insert(0, str(HERE.parent))
try:
    import opt904_registered as registered
    runner = runpy.run_path(str(HERE.with_suffix(".py")))
finally:
    sys.path.pop(0)

require = runner["require"]
digest = runner["digest"]
LOG = "b166bbe44331969bff33f443fe2d8bdc2b73599d7efb9800e59c2ec47cbcea52"
# Exact registered image from #3286. The original, unregistered observer
# missed the earlier requests. Its empty arrays cannot supply any capacity.
REGISTERED = {
    "observation_source_sha256": "ec34b978fb5984b8eac6b3a4772a28e44fdf9d8359eb577063011fd7558e1bc0",
    "compiled_primary_source_sha256": "59f5f2f83a7771c189259198f3577f616a1bcd5a120b105fae43c74da75ee298",
    "source_binding_sha256": "633bf151fd9cc275cee572c7e98fe4a3f378497d4e63c2c4cf15e3aa0cbdd5af",
}


class Archive:
    """Give the existing reader independent passes over the same bounded bytes."""
    def __init__(self, raw):
        require(digest(raw) == LOG, "registered log drift")
        self.raw = raw

    def open(self, *, encoding):
        return io.StringIO(self.raw.decode(encoding))


def observations():
    require(runner["file_digest"](Path(registered.__file__)) == runner["REGISTERED_SHA"],
            "registered reader drift")
    raw = (HERE / "manifest.json").read_bytes()
    require(digest(raw) == registered.MANIFEST, "image manifest drift")
    manifest = json.loads(raw)
    old, later = manifest["images"]
    receipt = registered.receipt()
    for image in (old, later):
        retained = receipt[image["name"]]
        require(retained["base"] == image["base"] and retained["patched_tree"] == image["patched_tree"]
                and retained["status"] == 101 and retained["qualified"] is False, "image drift")
    image = dict(old, record_bindings={**old["record_bindings"], **REGISTERED})
    with gzip.open(EVIDENCE / "registered-frame.log.gz") as stream:
        archive = Archive(stream.read(507605))
    read = runner["calls_last_records"]
    try:
        read(archive, image, manifest)
    except RuntimeError as error:
        if str(error) != "ambiguous observation JSON fields":
            raise
    else:
        raise RuntimeError("strict reader accepted the rejected graph")
    groups, refusal = read(archive, image, manifest, frame_only=True)
    registered.compare(groups, refusal, receipt["old"])
    return groups, receipt


def backing(row, size):
    sequence = row["requested_capacities"]
    require(type(sequence) is list and sequence and all(type(n) is int and n > 0 for n in sequence),
            "missing positive frame sequence")
    total = sum(sequence) * size
    require((row["frame_size"], row["frame_align"]) == (size, 8)
            and row["full_frame_backing"] == total, "frame invoice drift")
    return total


def reconcile(groups, receipt):
    # The later summary lacks raw acquired arrays and unit prices. Bind its
    # entire retained record, including case outcomes and the replacement bill.
    require(json.dumps(receipt, sort_keys=True) == json.dumps(registered.receipt(), sort_keys=True),
            "retained fields changed")
    old, later = receipt["old"], receipt["current"]
    sources = runner["diagnostic_sources"]()
    rows = []
    for source, (key, cases), original, new in zip(
            sources[:-1], groups.items(), old["records"], later["records"], strict=True):
        prior = cases["full"]
        require(key == digest(source.encode()) == original["source_sha256"] == new["source_sha256"]
                == prior["source_sha256"] and prior["source"] == source
                and new["source_bytes"] == original["source_bytes"] == len(source.encode()),
                "source mismatch")
        require("accepted_graph" not in prior and prior["accepted_graph_sha256"]
                == original["accepted_graph_sha256"] == new["accepted_graph_sha256"],
                "graph identity or exclusion drift")
        require(prior["requested_capacities"] == prior["acquired_capacities"]
                == cases["exact"]["requested_capacities"] == cases["exact"]["acquired_capacities"],
                "registered replay differs")
        require(prior["paid"] == original["paid"] and prior["replacement_bill"] == 0,
                "earlier payment drift")
        before, after = backing(prior, 224), backing(new, 144)
        rows.append({
            "fixture": source.split(";", 1)[0].removeprefix("module "),
            "source_sha256": key, "graph_sha256": prior["accepted_graph_sha256"],
            "graph_status": "rejected" if key == runner["REJECTED_SOURCE"] else "unique_fields",
            "earlier": prior["requested_capacities"], "later": new["requested_capacities"],
            "same_sequence": prior["requested_capacities"] == new["requested_capacities"],
            "earlier_backing": before, "later_backing": after,
            "backing_delta": after - before, "replacement_bill": new["replacement_bill"],
            "component_delta": after - before + new["replacement_bill"],
            "earlier_paid": original["paid"], "later_paid": new["paid"],
            "caller_delta": new["paid"] - original["paid"],
        })
    return {
        "qualified": False, "application_admission_proven": False,
        "opt904_only_total_invoice_savings_proven": False,
        "earlier_base": old["base"], "later_base": later["base"],
        "calls64_refusals": [old["calls64_refusal"], later["calls64_refusal"]],
        "observations": rows,
    }


if __name__ == "__main__":
    print(json.dumps(reconcile(*observations()), indent=2))
