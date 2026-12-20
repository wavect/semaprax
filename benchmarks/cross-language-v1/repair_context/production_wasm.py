"""Bounded extraction and proof checks for production Wasm postfix output."""

MAX_MODULE = 1_048_576


class Refusal(ValueError):
    pass


def require(condition, reason):
    if not condition:
        raise Refusal(reason)


def uleb(data, start):
    result = 0
    offset = start
    for shift in range(0, 35, 7):
        require(offset < len(data), "truncated_leb")
        byte = data[offset]
        offset += 1
        result |= (byte & 127) << shift
        if byte < 128:
            require(result <= 0xFFFFFFFF and (offset - start == 1 or byte != 0), "noncanonical_leb")
            return result, offset
    raise Refusal("oversized_leb")


def sections(blob):
    require(type(blob) is bytes and len(blob) <= MAX_MODULE, "module_limit")
    require(blob[:8] == b"\x00asm\x01\x00\x00\x00", "wasm_header")
    result = {}
    cursor = 8
    previous = 0
    while cursor < len(blob):
        tag = blob[cursor]
        cursor += 1
        require(0 < tag <= 12 and tag > previous, "section_order")
        length, cursor = uleb(blob, cursor)
        end = cursor + length
        require(end <= len(blob), "section_truncated")
        result[tag] = blob[cursor:end]
        cursor = end
        previous = tag
    require(10 in result, "missing_code")
    return result


def code_bodies(payload):
    count, cursor = uleb(payload, 0)
    require(count <= 64, "function_count")
    bodies = []
    for _ in range(count):
        length, cursor = uleb(payload, cursor)
        end = cursor + length
        require(end <= len(payload) and length > 0, "body_truncated")
        bodies.append(payload[cursor:end])
        cursor = end
    require(cursor == len(payload), "trailing_code")
    return bodies


def expected_envelope(parts):
    expected = {
        1: bytes.fromhex("0460027e7e017e60017e017e60017f006000017e"),
        2: bytes.fromhex(
            "0703656e76077370785f616464000003656e76077370785f737562000003656e76077370785f6d756c000003656e76077370785f646976000003656e76077370785f72656d000003656e76077370785f6e6567000103656e76117370785f636f6e74726163745f6661696c0002"
        ),
        3: bytes.fromhex("020303"),
        6: bytes.fromhex("017f0141000b"),
        7: bytes.fromhex("010d73656d61707261785f6d61696e0008"),
    }
    require(set(parts) == {*expected, 10}, "wasm_envelope")
    for tag, payload in expected.items():
        require(parts[tag] == payload, "wasm_envelope")
    bodies = code_bodies(parts[10])
    require(len(bodies) == 2 and bodies[1] == bytes.fromhex("004100240010070b"), "wasm_wrapper")
    return bodies[0]


def lean_ops(rows):
    result = []
    for row in rows:
        token, args = row["token"], row["inputs"]
        if not args:
            result.append(f"ProductionWasm.Op.lit {token}")
        elif token == "~":
            result.append(f"ProductionWasm.Op.neg {args[0]}")
        else:
            op = {"+": "add", "-": "sub", "*": "mul"}[token]
            result.append(f"ProductionWasm.Op.{op} {args[0]} {args[1]}")
    return "[" + ", ".join(result) + "]"


def document(template, body, rows, expected, module):
    require(type(body) is bytes and len(body) <= 8192, "body_limit")
    source = (
        "set_option maxRecDepth 8192\nset_option maxHeartbeats 8000000\n"
        + template
        + "\n"
        + f"def submitted : List Nat := {list(body)}\n"
    )
    source += f"def selectedOps : List ProductionWasm.Op := {lean_ops(rows)}\n"
    source += (
        f"theorem encoding : submitted = ProductionWasm.encode selectedOps := by decide +kernel\n"
    )
    source += f"theorem source_result : ProductionWasm.run [] selectedOps = some ({expected} : Int) := by decide +kernel\n"
    source += f"theorem machine_result : ProductionWasm.machine submitted = some ({expected} : Int) := by decide +kernel\n"
    source += f"theorem checked : ProductionWasm.execute submitted selectedOps = some ({expected} : Int) := by decide +kernel\n"
    source += f"""def moduleBytes : List Nat := {list(module)}
theorem exactModule : ProductionWasm.render selectedOps = moduleBytes := by kernel_rfl
theorem projection : ProductionWasm.meaning moduleBytes selectedOps exactModule = some ({expected} : Int) := by decide +kernel
theorem equivalent : ProductionWasm.machine submitted = ProductionWasm.meaning moduleBytes selectedOps exactModule :=
  machine_result.trans projection.symm
#print axioms exactModule
#print axioms projection
#print axioms equivalent
"""
    source += "#print axioms encoding\n#print axioms source_result\n#print axioms machine_result\n#print axioms checked\n"
    return source.encode()


def verify(spx, lean, sources, root):
    from pathlib import Path
    import shutil
    from common import run_ok, file_sha256, sha256
    from exprc_pair import CASES
    from postfix_oracle import validate
    from build_roots import RUNNER, observe
    from variant_cases import NODE_FLAG

    spx, lean, root = Path(spx), Path(lean), Path(root)
    require(spx.is_absolute() and lean.is_absolute() and root.is_absolute(), "absolute_paths")
    require(root.is_dir() and not any(root.iterdir()), "root_not_empty")
    require(len(sources) == len(CASES), "source_count")
    node = shutil.which("node")
    require(node is not None, "node_missing")
    template = (
        Path(__file__).resolve().parents[3] / "proofs/postfix/ProductionWasm.lean"
    ).read_text()
    evidence = []
    for i, ((name, source, answer), generated) in enumerate(zip(CASES, sources, strict=True)):
        rows = validate(source, generated)
        require(rows[-1]["value"] == answer, "oracle_value")
        work = root / str(i)
        work.mkdir()
        (work / "test.spx").write_bytes(generated)
        run_ok([str(spx), "build", "test.spx", "--target", "wasm", "-o", "web"], work, timeout=90)
        blob = (work / "web/app.wasm").read_bytes()
        body = expected_envelope(sections(blob))
        text = document(template, body, rows, answer, generated)
        from process_proof import audit, lean_run

        text += b"""theorem rejected : ProductionWasm.machine (submitted.set (submitted.length - 2) 1) = none := by decide +kernel
#print axioms rejected
"""
        log = lean_run(lean, work, "Check.lean", text.decode())
        axioms = audit(
            log,
            [
                "encoding",
                "source_result",
                "machine_result",
                "checked",
                "rejected",
                "exactModule",
                "projection",
                "equivalent",
            ],
        )
        require(
            (work / "test.spx").read_bytes() == generated
            and (work / "web/app.wasm").read_bytes() == blob,
            "input drift",
        )
        observe(
            [node, NODE_FLAG, str(RUNNER), str(work / "web/app.wasm"), "1"], work, "wasm", answer
        )
        evidence.append(
            {
                "name": name,
                "value": answer,
                "source": sha256(source),
                "generated": sha256(generated),
                "wasm": sha256(blob),
                "body": sha256(body),
                "body_bytes": len(body),
                "lean": sha256(text),
                "mutation_refused": True,
                "axioms": axioms,
            }
        )
    return {
        "schema": "semaprax.production-wasm.v1",
        "compiler": file_sha256(spx),
        "lean": file_sha256(lean),
        "proof": sha256(template.encode()),
        "runner": file_sha256(RUNNER),
        "cases": evidence,
    }
