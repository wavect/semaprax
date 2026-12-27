"""Private v1 native map comparison, one local clang build and one run (#3400)."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess
import sys

HERE = Path(__file__).resolve().parent
SRC = HERE.parents[3] / "src/codegen/native_emit"
BASE = "54da9584a18cf652cb66d702230c5ddbf300df91"
DRAFT = "e3e78fb4f96973729daaf10f89fee784ae4bf40a"
PINS = {
    "map_chunks.c": ("d9fdd10abc7fbb01e45810a08f5fa40a2ecc47de75ee84c518885c539ac6d9ab",
                     "4c0cd7b5a3bbb396cc10c8e5257473dc6cb1d0c3d6303bc97cf06bb16a655c6b"),
    "map_ring.c": ("4999ba9c45369da2968cb82565ced1fc0d96c194c6b93fa1e01272755ca6e004",
                   "d082b510490623b07aca29e6295e7c81435f3b7e4bd9a9a984c71bc31ad9825a"),
    "string_collections.rs": ("f85ee85bb33e614f37941462a57e4f40c49d9a1cfa6284a201366ca477b9b7fa",
                              "0c9762ff107f1fc42e966461a55868bc34e6dfd2aa5b0af5cbb77f8ef7aa2228"),
}
ARMS = ("current", "draft")


def require(ok, label):
    if not ok:
        raise ValueError(label)


def pinned(path, digest):
    data = path.read_bytes()
    require(sha256(data).hexdigest() == digest, path.name + " pin")
    return data.decode()


def inputs():
    delta = json.loads(pinned(HERE / "archive.json",
                              "b7fa9755b06ce32c2719297fb4edec448619ec6ef4fcb0699e904f4812dcb6f9"))
    sources = [{}, {}]
    for name, (base, draft) in PINS.items():
        text = pinned(SRC / name, base)
        sources[0][name] = text
        lines = text.splitlines(keepends=True)
        for start, end, replacement in reversed(delta[name]):
            lines[start:end] = replacement
        text = "".join(lines)
        require(sha256(text.encode()).hexdigest() == draft, name + " archive")
        sources[1][name] = text
    return sources


def section(text, first, after):
    start = text.index(first)
    return text[start:text.index(after, start)]


def instrument(text, draft):
    # Separate copies. Only these versions record source operations.
    text = text.replace("memcmp(held", "suffix_cmp(held").replace("memcmp(", "prefix_cmp(")
    text = text.replace("if (lead != ", "++work.orders; if (lead != ")
    if draft:
        text = text.replace("known += 8;", "++work.ties; known += 8;")
        text = text.replace("if (key.len <= shared)", "++work.leads; if (key.len <= shared)")
        # Reads of the side arrays by the lookup only. Compare expressions
        # can reread a slot, so these are logical probes, not cache misses.
        lookup = section(text, "bool spx_rows_text_search(", "/* Prepare for a new text key")
        counted = re.sub(r"\b(?:firsts|leads)\[[^\]]+\]", r"probe(\g<0>)", lookup)
        text = text.replace(lookup, counted)
        text = re.sub(r"= (spx_map_lead\(spx_ring_text\([^;]+);", r"= refresh(\1);", text)
        require(text.count("refresh(") == 3 and text.count("probe(") == 9, "draft probes")
    else:
        text = text.replace("uint64_t lead = 0;", "++work.leads; uint64_t lead = 0;")
        text = text.replace("const uint64_t len = spx_string_length_v10(held)",
                            "++work.ties; const uint64_t len = spx_string_length_v10(held)")
    for tag in ("++work.orders", "++work.leads", "++work.ties", "suffix_cmp("):
        require(text.count(tag) == 1, tag)
    return text


def arm(files, draft, counted, template):
    src = files["string_collections.rs"]
    fn = "static __attribute__((unused)) "
    text = files["map_ring.c"] + files["map_chunks.c"]
    text += section(src, "typedef struct spx_map_entry_v1", fn + "spx_status_token spx_map_failure_v1")
    text += section(src, fn + "bool spx_map_search_v1" if draft else "static inline int spx_map_entry_order_v1",
                    "/* The helpers with")
    text += section(src, fn + "spx_status_token spx_map_add_text_v1", fn + "spx_status_token spx_map_add_v1")
    text += section(src, fn + "int64_t spx_map_get_or_text_v1", fn + "int64_t spx_map_get_or_v1")
    if counted:
        text = instrument(text, draft)
    name = ARMS[draft] + ("_audit" if counted else "")
    return (f"#define DRAFT {draft}\n#define COUNTED {counted}\n"
            + re.sub(r"\bspx_(?=map_(?!failure_v1)|rows_|ring_|chunk_|trial)", name + "_", text + template)
            + "\n#undef DRAFT\n#undef COUNTED\n#undef SPX_MAP_CHUNK\n#undef SPX_MAP_SHARED\n")


def unit():
    c = (HERE / "driver.c").read_text()
    strings = pinned(SRC / "resource_strings.rs",
                     "7b385b07e563a7ff0716326909d6e29e26f9974a1514314b6086986e96764c34")
    header = section(strings, "#define SPX_SOURCE_RESOURCE_STRING_MAX_V1",
                     "static __attribute__((unused)) char *spx_string_clone")
    model = pinned(HERE / "model.inc", "f30eb12e8e6ca65461e39ba67fa05b04cbcd6ef35fed5b6186e124102baf8135")
    common, template, main = c.split("/* ARM */")
    variants = [arm(files, i, counted, template) for i, files in enumerate(inputs()) for counted in (0, 1)]
    return common.replace("/* STRING */", header).replace("/* MODEL */", model) + "".join(variants) + main


def run(root, result):
    require(root.is_absolute() and root.is_dir() and not any(root.iterdir()), "fresh absolute scratch")
    clang = Path(shutil.which("clang") or "").absolute()
    require(clang.is_file(), "missing clang")
    source = unit().encode()
    (root / "matched.c").write_bytes(source)
    result.update(base=BASE, draft=DRAFT, source_sha256=sha256(source).hexdigest(), pins=PINS,
                  clang_sha256=sha256(clang.read_bytes()).hexdigest(), host=platform.platform())
    env = dict(PATH=os.environ["PATH"], LC_ALL="C", TMPDIR=str(root), HOME=str(root),
               CLANG_MODULE_CACHE_PATH=str(root / "modules"))
    for phase, argv in [("build", [str(clang), "-std=c11", "-O2", "matched.c", "-o", "matched"]),
                        ("run", ["./matched"])]:
        proc = subprocess.run(argv, cwd=root, env=env, stdin=subprocess.DEVNULL,
                              capture_output=True, timeout=60, text=True)
        result[phase] = dict(argv=argv, status=proc.returncode, stdout=proc.stdout, stderr=proc.stderr)
        require(proc.returncode == 0, phase)
    result["binary_sha256"] = sha256((root / "matched").read_bytes()).hexdigest()
    rows = result["run"]["stdout"].splitlines()
    result["compiler"] = rows.pop(0)
    result["cases"] = cases = []
    for shape in ("mixed", "shared", "ties", "shrink"):
        for order in ("sorted", "shuffled"):
            case = dict(shape=shape, order=order)
            cases.append(case)
            for name in ARMS:
                record = json.loads(rows.pop(0))
                require(record["name"] == name and record["shape"] == shape and record["order"] == order,
                        "case order")
                case[name] = record
            case["extra_bytes"] = case["draft"]["bytes"] - case["current"]["bytes"]
            for block in range(-1, 8):
                for name in ARMS[::1 if block % 2 == 0 else -1]:
                    tag, sample, build, lookup = rows.pop(0).split()
                    require(tag == name and int(sample) == block and min(int(build), int(lookup)) > 0,
                            "timing order")
                    if block >= 0:
                        case[name].setdefault("build_ns", []).append(int(build))
                        case[name].setdefault("lookup_ns", []).append(int(lookup))
            for name in ARMS:
                for column in ("build_ns", "lookup_ns"):
                    case[name]["median_" + column] = statistics.median(case[name][column])
    require(not rows, "trailing output")


if __name__ == "__main__":
    options = argparse.ArgumentParser(description=__doc__)
    options.add_argument("--scratch", required=True, type=Path)
    receipt = {}
    try:
        run(options.parse_args().scratch, receipt)
    except Exception as exc:
        receipt["failure"] = str(exc)
    print(json.dumps(receipt, sort_keys=True, indent=2))
    sys.exit(int("failure" in receipt))
