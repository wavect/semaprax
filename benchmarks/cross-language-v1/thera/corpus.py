"""Independent expectations and offline source measurements for the Thera study."""

import math
import os
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "scripts/verification_audit"))
import backends as be  # noqa: E402
from backends import require  # noqa: E402
from review import digest, read  # noqa: E402

THERA = "f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592"
ORDER = "tests/lang/functions/arg_eval_order.thera"
# Change just one call-site literal. Keep the two languages' edits identical.
PAIRS = {
    "clip": ("27, 21", "11, 21", min(27, 21), min(11, 21)),
    "factorial": ("(6)", "(5)", math.factorial(6), math.factorial(5)),
    "gcd": ("84, 36", "84, 35", math.gcd(84, 36), math.gcd(84, 35)),
    "squares": (
        "(9)",
        "(7)",
        sum(i * i for i in range(1, 10)),
        sum(i * i for i in range(1, 8)),
    ),
    "guarded": ("40, 0", "40, 8", 0, 1),
    "bucket": ("(17)", "(25)", 2, 3),
}
# A field expression appends its own digit to n, then captures n.
# For y before x, y captures 2 and x captures 21. Positional calls
# instead put the first capture in x even when it appended digit 2.
ORDER_CASES = {
    "fields_xy": 112,
    "fields_yx": 2102,
    "args_xy": 112,
    "args_yx": 221,
    "first_pre": "requires",
    "first_post": "ensures",
    "lazy_or": 9,
    "lazy_and": 4,
}
VOCAB = {
    "cl100k_base": (
        "9b5ad71b2ce5302211f9c61530b329a4922fc6a4",
        "223921b76ee99bde995b7ff738513eef100fb51d18c93597a113bcffe865b2a7",
    ),
    "o200k_base": (
        "fb374d419588a4632f3f557e76b4b70aebbca790",
        "446a9538cb6c348e3516120d7c08b09f57c36495e2acfffe59a5bf8b0cfb1a2d",
    ),
}


def encoders():
    import tiktoken

    require(tiktoken.__version__ == "0.12.0", "need pinned tiktoken")
    cache = Path(os.environ["TIKTOKEN_CACHE_DIR"])
    require(cache.is_absolute(), "local tokenizer cache required")
    for name, pin in VOCAB.values():
        require(
            digest(read(cache / name, 5 << 20)) == "sha256:" + pin, "vocabulary drift"
        )
    return {k: tiktoken.get_encoding(k) for k in VOCAB}


def programs():
    for key, (a, b, x, y) in PAIRS.items():
        raw = {
            ext: read(HERE / "cases" / f"{key}.{ext}", 4096) for ext in ("spx", "thera")
        }
        require(
            all(v.count(a.encode()) == 1 for v in raw.values()), "ambiguous literal"
        )
        yield key, x, raw
        yield (
            key + "-edited",
            y,
            {k: v.replace(a.encode(), b.encode()) for k, v in raw.items()},
        )
    for key, expect in ORDER_CASES.items():
        yield key, expect, {"spx": read(HERE / "cases" / f"{key}.spx", 4096)}


def measure(raw, enc):
    return {
        "sha256": digest(raw),
        "bytes": len(raw),
        **{k: len(e.encode_ordinary(raw.decode("utf-8"))) for k, e in enc.items()},
    }


def totals(rows):
    return {
        phase: {
            lang: {
                unit: sum(rows[k + suffix]["source"][lang][unit] for k in PAIRS)
                for unit in ("bytes", *VOCAB)
            }
            for lang in ("spx", "thera")
        }
        for phase, suffix in [("original", ""), ("edited", "-edited")]
    }


def expected(value):
    return {"returned": str(value)} if type(value) is int else {"failure": value}


def agree(lanes, value):
    require(
        be.decision(lanes) in ("agreed_failure", "agreed_return")
        and all(row["outcome"] == expected(value) for row in lanes.values()),
        "independent expectation mismatch",
    )
