"""Reconstruct and count both languages' 40 previously observed driver files."""

import argparse
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "repair_context"))
from common import PINNED_TOKENIZERS, TokenCounter, dumps  # noqa: E402
from audit_pairs import decode, identical, valid_hash  # noqa: E402
from collection_pairs import encode, inputs, oracle, vectors  # noqa: E402
from driver_delta import WireLimit, pack, unpack  # noqa: E402
from matched_drivers import single_source, validate_vector  # noqa: E402
from verify import PIN, require, sha  # noqa: E402

KEY = b"""semaprax.driver-delta.v1 is canonical compact JSON with schema, mode, base, base_sha256, digest and ordered files. Base is exact UTF-8 bytes from the first file. Each row is [id,"r",text] for raw UTF-8, or [id,"e",start,end,text] to replace the half-open byte range of base with text. Offsets must be UTF-8 boundaries. The batch digest is SHA-256 of schema UTF-8 plus NUL, u64be file count, then for each file u64be identity byte length, identity UTF-8, u64be source byte length and source UTF-8. Preserve file order. Verify base and batch hashes and the expected identity list before use. LF ends the JSON.\n"""
RAW_KEY = b"""semaprax.driver-delta.v1 is canonical compact JSON with schema, mode, base, base_sha256, digest and ordered files. In raw mode base is empty and each row is [id,"r",text] holding exact UTF-8. The batch digest is SHA-256 of schema UTF-8 plus NUL, u64be file count, then for each file u64be identity byte length, identity UTF-8, u64be source byte length and source UTF-8. Preserve file order. Verify hashes and the expected identity list before use. LF ends the JSON.\n"""


def cost(counter, data):
    return {
        "bytes": len(data),
        "sha256": sha(data),
        **{name: counter.count(data, name) for name in PINNED_TOKENIZERS},
    }


def reconstruct(kodo):
    pair_bytes = (HERE / "local-collection-pairs.json").read_bytes()
    match_bytes = (HERE / "local-matched.json").read_bytes()
    paired, matched = decode(pair_bytes), decode(match_bytes)
    require(
        paired["schema"] == "semaprax.kodo-native-collections.v1"
        and paired["commit"] == PIN,
        "paired receipt identity",
    )
    require(
        matched["schema"] == "semaprax.kodo-matched-driver-cost.v1"
        and matched["pairs_sha256"] == sha(pair_bytes),
        "matched receipt identity",
    )
    observed = iter(matched["rows"])
    groups = []
    for (key, (task, cases)), prior in zip(
        vectors.TASKS.items(), paired["tasks"], strict=True
    ):
        _, ko, _, identity = inputs(kodo, task)
        fixture = (vectors.HERE / (key + ".spx")).read_bytes()
        require(
            all(prior[k] == v for k, v in identity.items())
            and prior["fixture_sha256"] == sha(fixture),
            "fixture identity",
        )
        languages = {"kodo": [], "semaprax": []}
        for index, (arguments, vector) in enumerate(
            zip(cases, prior["vectors"], strict=True)
        ):
            record = next(observed, None)
            require(type(record) is dict, "missing matched case")
            spx = vectors.source_for(fixture, vectors.main_source(key, arguments))
            expected = validate_vector(key, arguments, vector, spx)
            foreign = single_source(ko, key, arguments)
            require(
                record["task"] == key
                and identical(record["index"], index)
                and record["observation"]
                == ("length" if key in ("v019", "v020") else "value"),
                "case identity",
            )
            require(
                record["semaprax"]["sha256"] == sha(spx)
                and record["semaprax"]["bytes"] == len(spx)
                and record["kodo"]["sha256"] == sha(foreign)
                and record["kodo"]["bytes"] == len(foreign),
                "matched source drift",
            )
            observed_value = vector["kodo"][:1]
            allowed = identical(observed_value, expected) or (
                key == "v018"
                and len(observed_value) == 1
                and type(observed_value[0]) is int
                and 0 <= observed_value[0] < len(arguments[0])
                and arguments[0][observed_value[0]] == arguments[1]
            )
            require(
                identical(vector["expected"], oracle(key, arguments))
                and allowed
                and valid_hash(record["kodo_binary"])
                and record["kodo_stdout"] == sha(encode(observed_value)),
                "observed result drift",
            )
            identity = key + ":" + str(index)
            languages["kodo"].append((identity, foreign))
            languages["semaprax"].append((identity, spx))
        groups.append((key, languages))
    require(
        next(observed, None) is None and sum(len(g["kodo"]) for _, g in groups) == 40,
        "matched count",
    )
    return groups, sha(pair_bytes), sha(match_bytes)


def choose_packet(files, tokenizer, *, cold=True, counter=None):
    """Return mode, decoder description, exact wire and charged token count."""
    require(
        type(tokenizer) is str and tokenizer in PINNED_TOKENIZERS, "unknown tokenizer"
    )
    require(type(cold) is bool, "invalid decoder setting")
    if counter is None:
        counter = TokenCounter()
    require(
        counter.identity(tokenizer)["package_version"] == "0.12.0", "tokenizer version"
    )
    best = None
    for mode, description in (("raw", RAW_KEY), ("delta", KEY)):
        try:
            wire = pack(files, raw_only=mode == "raw")
        except WireLimit:
            continue
        key = description if cold else b""
        tokens = counter.count(key + wire, tokenizer)
        if best is None or tokens < best[3]:
            best = (mode, key, wire, tokens)
    if best is None:
        raise WireLimit("no packet fits")
    require(
        unpack(best[2], [name for name, _ in files]) == files, "chosen packet drift"
    )
    return best


def choices(counter, files):
    rows = {}
    for name in PINNED_TOKENIZERS:
        mode, key, wire, tokens = choose_packet(files, name, counter=counter)
        rows[name] = dict(mode=mode, tokens=tokens, sha256=sha(key + wire))
    return rows


def account(counter, files):
    ids = [name for name, _ in files]
    delta = pack(files)
    raw = pack(files, raw_only=True)
    require(unpack(delta, ids) == unpack(raw, ids) == files, "batch roundtrip")
    singles = []
    for item in files:
        a, b = pack([item], raw_only=True), pack([item])
        require(
            unpack(a, [item[0]]) == unpack(b, [item[0]]) == [item], "single roundtrip"
        )
        singles.append(
            {
                "id": item[0],
                "selected": choices(counter, [item]),
                "source": cost(counter, item[1]),
                "raw": cost(counter, a),
                "delta": cost(counter, b),
                "raw_cold": cost(counter, RAW_KEY + a),
                "delta_cold": cost(counter, KEY + b),
            }
        )

    def totals(field):
        return {
            key: sum(item[field][key] for item in singles)
            for key in ("bytes", *PINNED_TOKENIZERS)
        }

    raw_key, delta_key = cost(counter, RAW_KEY), cost(counter, KEY)
    repeated = {}
    for label, field, key in [("raw", "raw", raw_key), ("delta", "delta", delta_key)]:
        repeated[label] = {
            n: totals(field)[n] + key[n] for n in ("bytes", *PINNED_TOKENIZERS)
        }
    return {
        "cases": singles,
        "selected": choices(counter, files),
        "cold_raw": totals("raw_cold"),
        "cold_delta": totals("delta_cold"),
        "repeated": repeated,
        "batch_raw": cost(counter, RAW_KEY + raw),
        "batch_delta": cost(counter, KEY + delta),
        "raw_packet": cost(counter, raw),
        "delta_packet": cost(counter, delta),
    }


def measure(kodo):
    require(kodo.is_absolute() and kodo.is_dir(), "absolute checkout required")
    groups, paired, matched = reconstruct(kodo)
    counter = TokenCounter()
    pins = [counter.identity(name) for name in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins), "tokenizer version"
    )
    rows = [
        {
            "task": key,
            "kodo": account(counter, arms["kodo"]),
            "semaprax": account(counter, arms["semaprax"]),
        }
        for key, arms in groups
    ]
    return {
        "schema": "semaprax.kodo-driver-delta-cost.v1",
        "upstream": PIN,
        "paired_sha256": paired,
        "matched_sha256": matched,
        "tokenizers": pins,
        "key": cost(counter, KEY),
        "raw_key": cost(counter, RAW_KEY),
        "tasks": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kodo", type=Path, required=True)
    args = parser.parse_args()
    print(dumps(measure(args.kodo)).decode(), end="")


if __name__ == "__main__":
    main()
