"""Run one trusted scalar entry natively or as Web Wasm, keeping its exact status."""

import os
from pathlib import Path
import re
import subprocess
import tempfile

LANES = ("native", "wasm")
TIMEOUT = 120
ARITHMETIC = {
    1: "addition overflow",
    2: "subtraction overflow",
    3: "multiplication overflow",
    4: "invalid division",
    5: "invalid division",
    6: "invalid remainder",
    7: "invalid remainder",
    8: "negation overflow",
}
WEB_PROBE = """import {readFile} from 'node:fs/promises';
import {instantiateBytes, semanticStatus} from './semaprax.js';
const {instance} = await instantiateBytes(await readFile('./app.wasm'));
let line;
try { line = `returned ${instance.exports.semaprax_main()}`; }
catch (error) {
  const status = semanticStatus(error);
  if (!status) throw error;
  line = `failed ${status.domain_id} ${status.code}`;
}
process.stdout.write(line + '\\n');
"""


def returned(text):
    if not re.fullmatch(r"0|-?[1-9][0-9]{0,18}", text):
        return {"kind": "malformed"}
    return {"kind": "returned", "value": int(text)}


def failed(domain, code):
    return {"kind": "failed", "domain": domain, "code": code}


def native(code, out, err):
    """Decode the public result of a generated scalar executable."""
    if code == 0 and not err and out.endswith("\n"):
        return returned(out[:-1])
    if out:
        return {"kind": "malformed"}
    line, _, detail = err.partition("\n")
    header = re.fullmatch(r"semaprax\.status\.v1 ([a-z0-9_.]+) ([1-9][0-9]{0,9})", line)
    if not header or int(header[2]) > 0xFFFFFFFF:
        return {"kind": "malformed"}
    domain, number = header[1], int(header[2])
    if code == 71 and domain == "semaprax.arithmetic.v1":
        match = re.fullmatch(r"SEMAPRAX checked arithmetic failure: (.+)\n", detail)
        if match and match[1] == ARITHMETIC.get(number):
            return failed(domain, number)
    if code == 70 and domain == "semaprax.contract.v1":
        match = re.fullmatch(
            r"SEMAPRAX contract failure\n  contract: (requires|ensures) .+ in .+\n  arguments: .*\n",
            detail,
        )
        if match and number == (1 if match[1] == "requires" else 2):
            return failed(domain, number)
    if code == 73 and domain not in ("semaprax.contract.v1", "semaprax.arithmetic.v1"):
        match = re.fullmatch(
            r"(?:error: .+\n)?SEMAPRAX operation failure: ([\w.]+)/([0-9]+)(?: \([^)\n]*\))?\n",
            detail,
        )
        if match and (match[1], match[2]) == (domain, str(number)):
            return failed(domain, number)
    return {"kind": "malformed"}


def wasm(code, out, err):
    """Decode the single line that WEB_PROBE prints."""
    if err or not out.endswith("\n") or out.count("\n") != 1:
        return {"kind": "malformed"}
    parts = out[:-1].split(" ")
    if code == 0 and len(parts) == 2 and parts[0] == "returned":
        return returned(parts[1])
    if code == 0 and len(parts) == 3 and parts[0] == "failed" and re.fullmatch(r"[a-z0-9_.]+", parts[1]) and re.fullmatch(r"[0-9]+", parts[2]):
        return failed(parts[1], int(parts[2]))
    return {"kind": "malformed"}


def execute(lane, compiler, host, source):
    """Build and run once. Refusals and timeouts are kinds, never results."""
    if lane not in LANES:
        raise ValueError("unknown execution lane")
    with tempfile.TemporaryDirectory(prefix="operation-lane-") as directory:
        work = Path(directory).resolve()
        (work / "probe.spx").write_bytes(source)
        env = {"LC_ALL": "C", "TMPDIR": str(work), "PATH": "/usr/bin:/bin"}
        target, output = ("native", "app") if lane == "native" else ("web", "web")
        if lane == "native":
            # The compiler looks Clang up by name. Offer only the selected one.
            (work / "bin").mkdir()
            (work / "bin/clang").symlink_to(host)
            env["PATH"] = str(work / "bin") + os.pathsep + env["PATH"]

        def child(command, cwd):
            return subprocess.run(
                [str(part) for part in command],
                cwd=cwd,
                env=env,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                timeout=TIMEOUT,
            )

        try:
            profile = ["--profile", "native-status-v1"] if lane == "native" else []
            built = child(
                [compiler, "build", "probe.spx", "--target", target, *profile, "-o", output],
                work,
            )
            if built.returncode:
                detail = (built.stderr or built.stdout).decode("utf-8", "replace")
                return {"kind": "rejected", "detail": detail[:400]}
            if lane == "native":
                done = child([work / "app"], work)
            else:
                (work / "web/probe.mjs").write_text(WEB_PROBE)
                done = child([host, "probe.mjs"], work / "web")
        except subprocess.TimeoutExpired:
            return {"kind": "timeout"}
        text = [part.decode("utf-8", "replace") for part in (done.stdout, done.stderr)]
        result = (native if lane == "native" else wasm)(done.returncode, *text)
        if result["kind"] == "malformed":
            result["detail"] = f"exit {done.returncode}: {(text[1] or text[0])[:400]}"
        return result
