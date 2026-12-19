"""Dynamic evidence through explicit tools: interpreter, native C O0/O2, closed Core Wasm.

Every program is generated from the authenticated fixture declarations plus a
fixed input builder and an order-sensitive fingerprint. Results are compared
with an independent Python oracle over `reversed(values)`. Refusals (call
depth, list length, fuel, build) are recorded as refusals, never as passes.
"""
from __future__ import annotations

import json
import math
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import threading
import time

import spxlist
import physical
from spxlist import Refusal, digest

SHIM = spxlist.HERE / "clang_shim.py"
WASM_RUNNER = spxlist.HERE / "wasm_runner.mjs"
I64_MIN, I64_MAX = -(1 << 63), (1 << 63) - 1
IMPLEMENTATIONS = ("reference", "fast", "control")
CALLS = {"reference": "reverse({})", "fast": "reverse_fast({})", "control": "{}"}
MODEL_ENTRY = {"reference": "reverse", "fast": "reverse_fast"}
CAT = (
    '@id("bench.cat")\n'
    "fn cat(left: List<i64>, suffix: List<i64>) -> List<i64> {\n"
    "    match list_uncons(left) {\n"
    "        ListStep::Nil {} => suffix,\n"
    "        ListStep::Cons { head, tail } => list_cons(head, cat(tail, suffix)),\n"
    "    }\n"
    "}\n"
)
FINGERPRINT = (
    '@id("bench.fingerprint")\n'
    "fn fingerprint(input: List<i64>, acc: i64) -> i64 {\n"
    "    match list_uncons(input) {\n"
    "        ListStep::Nil {} => acc,\n"
    "        ListStep::Cons { head, tail } => fingerprint(tail, (acc * 31 + head % 1000003 + 7) % 1000000007),\n"
    "    }\n"
    "}\n"
)


# ----------------------------------------------------------------- inputs

def distribution(name: str, size: int, seed: int = 0) -> list[int]:
    if name == "ramp":
        return list(range(1, size + 1))
    if name == "repeated":
        return [7] * size
    if name == "extreme":
        return [(I64_MIN, I64_MAX, 0, -1, 1)[i % 5] for i in range(size)]
    if name == "lcg":
        state, out = seed, []
        for _ in range(size):
            state = (6364136223846793005 * state + 1442695040888963407) % (1 << 64)
            out.append(state - (1 << 64) if state >= (1 << 63) else state)
        return out
    raise Refusal("unknown_distribution", name)


def literal(value: int) -> str:
    if not I64_MIN <= value <= I64_MAX:
        raise Refusal("element_out_of_i64", str(value))
    return "-9223372036854775807 - 1" if value == I64_MIN else str(value)


def chunk_literal(values: list[int]) -> str:
    expr = "list_nil()"
    for value in reversed(values):
        expr = f"list_cons({literal(value)}, {expr})"
    return expr


def library(source_text: str) -> str:
    return spxlist.declarations_slice(source_text, '@id("list.append")')


# Construct long ascending inputs without generating thousands of source
# expressions. Depth is logarithmic. Each nonempty leaf adds exactly one cell.
RAMP = """@id("bench.ramp")
fn ramp(lo: i64, hi: i64, suffix: List<i64>) -> List<i64> {
    if lo >= hi { suffix } else {
        if hi - lo == 1 { list_cons(lo, suffix) } else {
            let mid = lo + (hi - lo) / 2;
            let right = ramp(mid, hi, suffix);
            ramp(lo, mid, right)
        }
    }
}
"""


def program(library_text: str, implementation: str, values: list[int], chunk: int) -> str:
    """Chunks stay below the 128-level nesting limit; `cat` recursion depth is at most `chunk`."""
    if values == list(range(1, len(values) + 1)):
        call = CALLS[implementation].format(f"ramp(1, {len(values)+1}, list_nil())")
        return ("module bench.rattle_list;\n" + library_text + RAMP + FINGERPRINT +
                '@id("app.main")\nfn main() -> i64 {\n    fingerprint(' + call + ', 0)\n}\n')
    lines = ["module bench.rattle_list;\n", library_text, CAT, FINGERPRINT,
             '@id("app.main")\n', "fn main() -> i64 {\n"]
    chunks = [values[i:i + chunk] for i in range(0, len(values), chunk)]
    for index, part in enumerate(chunks):
        lines.append(f"    let c{index} = {chunk_literal(part)};\n")
    current = f"c{len(chunks) - 1}" if chunks else "list_nil()"
    for index in range(len(chunks) - 2, -1, -1):
        lines.append(f"    let s{index} = cat(c{index}, {current});\n")
        current = f"s{index}"
    lines.append(f"    fingerprint({CALLS[implementation].format(current)}, 0)\n}}\n")
    return "".join(lines)


def trunc_rem(a: int, b: int) -> int:
    r = abs(a) % abs(b)
    return -r if a < 0 else r


def fingerprint(values: list[int]) -> int:
    acc = 0
    for value in values:
        acc = trunc_rem(acc * 31 + trunc_rem(value, 1000003) + 7, 1000000007)
    return acc


def oracle(implementation: str, values: list[int]) -> int:
    return fingerprint(values if implementation == "control" else list(reversed(values)))


# -------------------------------------------------------------- processes

def explicit_tool(path, name: str) -> pathlib.Path | None:
    if path is None:
        return None
    p = pathlib.Path(path)
    if not p.is_absolute() or not p.is_file() or not os.access(p, os.X_OK):
        raise Refusal("tool_not_explicit", f"{name}: {path}")
    return p


def measure(cmd: list, env: dict, timeout: float, cwd=None) -> dict:
    """Run one process; report wall time, exit status and the child's peak RSS."""
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        killed: list[bool] = []
        start = time.perf_counter_ns()
        proc = subprocess.Popen([str(c) for c in cmd], stdin=subprocess.DEVNULL, stdout=out,
                                stderr=err, env=env, cwd=cwd)

        def kill() -> None:
            killed.append(True)
            proc.kill()

        timer = threading.Timer(timeout, kill)
        timer.start()
        try:
            _, status, usage = os.wait4(proc.pid, 0)
        finally:
            timer.cancel()
        elapsed = time.perf_counter_ns() - start
        proc.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        return {"returncode": proc.returncode,
                "stdout": out.read().decode("utf-8", "replace"),
                "stderr": err.read().decode("utf-8", "replace"),
                "ns": elapsed,
                "max_rss_bytes": usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024),
                "timed_out": bool(killed)}


def _excerpt(text: str) -> str:
    return text.strip()[:300]


def summary(samples: list[int]) -> dict | None:
    if not samples:
        return None
    s, n = sorted(samples), len(samples)
    median = s[n // 2] if n % 2 else (s[n // 2 - 1] + s[n // 2]) // 2
    return {"n": n, "min": s[0], "median": median, "p90": s[max(0, math.ceil(0.9 * n) - 1)], "max": s[-1]}


def classify_interpreter(run: dict) -> dict:
    if run["timed_out"]:
        return {"status": "timeout"}
    try:
        envelope = json.loads(run["stdout"])
    except ValueError:
        return {"status": "diagnostic", "detail": _excerpt(run["stderr"] or run["stdout"])}
    payload = envelope.get("payload") if isinstance(envelope, dict) else None
    if not isinstance(payload, dict):
        return {"status": "diagnostic", "detail": _excerpt(run["stdout"])}
    outcome = payload.get("outcome") or {}
    steps = (payload.get("fuel") or {}).get("steps_used")
    steps = int(steps) if isinstance(steps, (int, str)) and str(steps).isdigit() else None
    kind = outcome.get("kind")
    if kind == "returned":
        return {"status": "returned", "value": int(outcome["value"]), "steps": steps}
    if kind == "failed":
        return {"status": "failed", "detail": outcome.get("status"), "steps": steps}
    return {"status": kind or "unknown", "steps": steps}


def classify_native(run: dict) -> dict:
    if run["timed_out"]:
        return {"status": "timeout"}
    if run["returncode"] == 0:
        try:
            return {"status": "returned", "value": int(run["stdout"].strip())}
        except ValueError:
            return {"status": "malformed_output", "detail": _excerpt(run["stdout"])}
    if "call depth exceeded" in run["stderr"]:
        return {"status": "call_depth_exceeded"}
    match = re.search(r"operation failure: (\S+)", run["stderr"])
    if match:
        return {"status": "operation_failure", "detail": match.group(1)}
    return {"status": "abnormal_exit", "returncode": run["returncode"], "detail": _excerpt(run["stderr"])}


def slope(points: list[tuple[int, int]]) -> float | None:
    points = [(n, d) for n, d in points if n > 0 and d > 0]
    if len(points) < 2:
        return None
    xs, ys = [math.log(n) for n, _ in points], [math.log(d) for _, d in points]
    mx, my = sum(xs) / len(xs), sum(ys) / len(ys)
    den = sum((x - mx) ** 2 for x in xs)
    return None if den == 0 else round(sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / den, 4)


# ------------------------------------------------------------------ bench

class Bench:
    def __init__(self, semaprax, node, clang, out: pathlib.Path, source_text: str, plan: dict) -> None:
        self.semaprax = explicit_tool(semaprax, "semaprax")
        if self.semaprax is None:
            raise Refusal("tool_not_explicit", "semaprax is required")
        self.node, self.clang = explicit_tool(node, "node"), explicit_tool(clang, "clang")
        self.out, self.source_text, self.plan = out, source_text, plan
        self.library = library(source_text)
        self.timeout = float(plan["process_timeout_seconds"])
        self.counter = 0
        self.backends = ["interpreter"]
        self.not_run = {}
        if self.clang:
            self.backends += ["native-O0", "native-O2"]
            self._shim_dir = self._fresh("clang-shim")
            shim = self._shim_dir / "clang"
            shim.write_text('#!/bin/sh\nexec "$RATTLE_PYTHON" -I "$RATTLE_SHIM" "$@"\n', encoding="utf-8")
            shim.chmod(0o755)
        else:
            self.not_run["native-O0"] = self.not_run["native-O2"] = "not_run: no --clang supplied"
        if self.node:
            self.backends.append("wasm")
        else:
            self.not_run["wasm"] = "not_run: no --node supplied"

    def _fresh(self, stem: str) -> pathlib.Path:
        self.counter += 1
        path = self.out / "work" / f"{self.counter:05d}-{stem}"
        path.mkdir(parents=True)
        return path

    def _env(self, work: pathlib.Path, **extra: str) -> dict:
        env = {"PATH": os.defpath, "TMPDIR": str(work)}
        for key in ("DEVELOPER_DIR", "SDKROOT"):  # explicit Apple toolchain selection only
            if key in os.environ:
                env[key] = os.environ[key]
        env.update(extra)
        return env

    def interpreter(self, src: pathlib.Path, reps: int) -> dict:
        samples, last = [], None
        for _ in range(reps):
            last = measure([self.semaprax, "run", src, "--json", "--max-steps", str(self.plan["max_steps"])],
                           self._env(src.parent), self.timeout, cwd=src.parent)
            samples.append(last["ns"])
            if last["returncode"] != 0 or last["timed_out"]:
                break
        record = classify_interpreter(last)
        record.update(process_elapsed_ns=summary(samples), process_max_rss_bytes=last["max_rss_bytes"])
        return record

    def native(self, src: pathlib.Path, level: str, reps: int) -> dict:
        work = src.parent
        exe, kept = work / f"native{level}", work / f"native{level}.c"
        env = self._env(work, PATH=f"{self._shim_dir}{os.pathsep}{os.defpath}", RATTLE_PYTHON=sys.executable,
                        RATTLE_SHIM=str(SHIM), RATTLE_REAL_CLANG=str(self.clang), RATTLE_OPT=level,
                        RATTLE_KEEP_C=str(kept))
        built = measure([self.semaprax, "build", src, "--target", "native", "-o", exe], env, self.timeout, cwd=work)
        if built["returncode"] != 0 or built["timed_out"]:
            return {"status": "build_refused", "detail": _excerpt(built["stderr"] + built["stdout"]),
                    "build_ns": built["ns"]}
        samples, rss, last = [], [], None
        for _ in range(reps):
            last = measure([exe], {"PATH": os.defpath}, self.timeout, cwd=work)
            samples.append(last["ns"])
            rss.append(last["max_rss_bytes"])
            if last["returncode"] != 0 or last["timed_out"]:
                break
        record = classify_native(last)
        record.update(build_ns=built["ns"], process_elapsed_ns=summary(samples), max_rss_bytes=max(rss),
                      c_source_sha256=digest(kept.read_bytes()) if kept.is_file() else None)
        return record

    def wasm(self, src: pathlib.Path, reps: int) -> dict:
        work = src.parent
        package = work / "wasm"
        built = measure([self.semaprax, "build", src, "--target", "wasm", "-o", package],
                        self._env(work), self.timeout, cwd=work)
        if built["returncode"] != 0 or built["timed_out"]:
            return {"status": "build_refused", "detail": _excerpt(built["stderr"] + built["stdout"]),
                    "build_ns": built["ns"]}
        run = measure([self.node, WASM_RUNNER, package / "app.wasm", str(reps)], {"PATH": os.defpath},
                      self.timeout, cwd=work)
        lines = run["stdout"].strip().splitlines()
        try:
            result = json.loads(lines[-1])
        except (IndexError, ValueError):
            return {"status": "runner_error", "detail": _excerpt(run["stderr"] or run["stdout"]),
                    "build_ns": built["ns"], "timed_out": run["timed_out"]}
        record = {key: value for key, value in result.items() if key not in ("values", "elapsed_ns")}
        if result.get("status") == "returned":
            values = result.get("values") or []
            if len(set(values)) != 1:
                record["status"] = "nondeterministic"
            else:
                record["value"] = int(values[0])
        record.update(build_ns=built["ns"], engine_elapsed_ns=summary(result.get("elapsed_ns") or []),
                      node_max_rss_bytes=run["max_rss_bytes"],
                      wasm_sha256=digest((package / "app.wasm").read_bytes()))
        return record

    def case(self, implementation: str, dist: str, size: int, backends: list[str],
             library_text: str | None = None, seed: int = 0, reps: int | None = None) -> dict:
        values = distribution(dist, size, seed)
        work = self._fresh(f"{implementation}-{dist}-{size}")
        src = work / "program.spx"
        text = program(library_text or self.library, implementation, values, int(self.plan["chunk"]))
        src.write_text(text, encoding="utf-8")
        expected = oracle(implementation, values)
        reps = int(self.plan["repetitions"]) if reps is None else reps
        record = {"implementation": implementation, "distribution": dist, "seed": seed, "size": size,
                  "source_sha256": digest(text.encode("utf-8")), "oracle": expected,
                  "beyond_spine_bound": size > spxlist.MAX_LENGTH, "backends": {}}
        for backend in backends:
            if backend == "interpreter":
                result = self.interpreter(src, min(reps, int(self.plan["interpreter_repetitions"])))
            elif backend == "wasm":
                result = self.wasm(src, reps)
            else:
                result = self.native(src, backend.removeprefix("native"), reps)
            result["matches_oracle"] = result.get("value") == expected if result["status"] == "returned" else None
            if library_text is None:
                physical.observe(work, self, backend, result, values, implementation)
            record["backends"][backend] = result
        return record

    def boundaries(self, cases: list[dict]) -> dict:
        out = {}
        for implementation in IMPLEMENTATIONS:
            for backend in self.backends:
                ladder = sorted(((c["size"], c["backends"][backend]) for c in cases
                                 if c["implementation"] == implementation and c["distribution"] == "ramp"),
                                key=lambda item: item[0])
                low = high = refusal = None
                for size, result in ladder:
                    if result["status"] == "returned" and result["matches_oracle"]:
                        low = size
                    else:
                        high, refusal = size, result["status"] if result["status"] != "returned" else "mismatch"
                        break
                probes = []
                while low is not None and high is not None and high - low > 1:
                    mid = (low + high) // 2
                    result = self.case(implementation, "ramp", mid, [backend], reps=1)["backends"][backend]
                    probes.append({"size": mid, "status": result["status"], "matches_oracle": result["matches_oracle"],
                                   "physical": result.get("physical")})
                    if result["status"] == "returned" and result["matches_oracle"]:
                        low = mid
                    else:
                        high, refusal = mid, result["status"] if result["status"] != "returned" else "mismatch"
                out[f"{implementation}/{backend}"] = {"largest_success": low, "first_refusal": high,
                                                      "refusal_status": refusal, "probes": probes}
        return out

    def model_counts(self, sizes: list[int]) -> list[dict]:
        defs, _ = spxlist.admitted(self.source_text)
        model, rows = spxlist.Model(defs), []
        for size in sizes:
            if size > int(self.plan["model_max_size"]):
                continue
            values = distribution("ramp", size)
            for implementation, entry in MODEL_ENTRY.items():
                result = model.run(entry, values)
                rows.append({"implementation": implementation, "size": size, "cons": model.cons,
                             "uncons": model.uncons, "calls": dict(sorted(model.calls.items())),
                             "matches_oracle": result == list(reversed(values))})
        return rows

    def mutants(self) -> dict:
        out = {}
        for name in sorted(spxlist.MUTANTS):
            source = spxlist.mutant_source(name, self.source_text)
            try:
                spxlist.admitted(source)
                static = "admitted_by_host_profile"
            except Refusal as refusal:
                static = f"host_refusal:{refusal.code}"
            rows = []
            # An unsupported interpreter cannot distinguish a bad algorithm.
            # Only score actual wrong outputs on an admitted execution lane.
            backend = "wasm" if self.node else ("native-O2" if self.clang else "interpreter")
            if static == "admitted_by_host_profile":
                for dist, size in self.plan["mutant_cases"]:
                    result = self.case("fast", dist, size, [backend], library(source), reps=1)["backends"][backend]
                    rows.append({"distribution": dist, "size": size, "status": result["status"],
                                 "matches_oracle": result["matches_oracle"],
                                   "physical": result.get("physical")})
            out[name] = {"static": static, "cases": rows, "backend": backend,
                         "dynamically_rejected": any(r["matches_oracle"] is False for r in rows)}
        return out


def gates(report: dict, slope_min: int) -> dict:
    cases = report["cases"] + report["held_out"]
    results = [(c, b, r) for c in cases for b, r in c["backends"].items()]
    wrong = [f"{c['implementation']}/{c['distribution']}/{c['size']}/{b}"
             for c, b, r in results if r["status"] == "returned" and not r["matches_oracle"]]
    unbounded = [f"{c['implementation']}/{c['size']}/{b}" for c, b, r in results
                 if c["beyond_spine_bound"] and r["status"] == "returned"]
    model_ok = all(
        row["matches_oracle"] and (
            (row["cons"], row["uncons"]) == (row["size"], row["size"] + 1) if row["implementation"] == "fast"
            else (row["cons"], row["uncons"]) == (row["size"] * (row["size"] + 1) // 2,
                                                  row["size"] * (row["size"] + 1) // 2 + row["size"] + 1))
        for row in report["model_counts"])
    steps: dict[tuple[str, int], int] = {}
    for c in report["cases"]:
        r = c["backends"].get("interpreter", {})
        if c["distribution"] == "ramp" and r.get("status") == "returned" and r.get("matches_oracle") \
                and r.get("steps") is not None:
            steps[(c["implementation"], c["size"])] = r["steps"]
    slopes = {}
    for implementation in ("fast", "reference"):
        points = [(size, steps[(implementation, size)] - steps[("control", size)])
                  for (impl, size) in sorted(steps) if impl == implementation and size >= slope_min
                  and ("control", size) in steps]
        slopes[implementation] = {"points": points, "loglog_slope": slope(points)}
    fast, ref = slopes["fast"]["loglog_slope"], slopes["reference"]["loglog_slope"]
    slopes["verdict"] = "insufficient_data" if fast is None or ref is None else \
        ("linear_vs_quadratic" if fast <= 1.25 and ref >= 1.6 else "not_demonstrated")
    domain = {}
    for backend in report["backends_run"]:
        b_ref = report["boundaries"].get(f"reference/{backend}", {}).get("largest_success")
        b_fast = report["boundaries"].get(f"fast/{backend}", {}).get("largest_success")
        domain[backend] = None if b_ref is None or b_fast is None else b_fast >= b_ref
    common = [b["largest_success"] for key, b in report["boundaries"].items()
              if key.split("/")[0] in ("reference", "fast")]
    return {
        "results_match_oracle": not wrong and any(r["status"] == "returned" for _, _, r in results), "mismatches": wrong,
        "spine_bound_enforced": not unbounded, "unbounded_successes": unbounded,
        "model_counts_linear_fast_quadratic_reference": model_ok,
        "interpreter_step_growth": slopes,
        "fast_domain_not_shrunk": domain,
        "largest_common_admitted_size": min(common) if common and None not in common else None,
        "mutants_rejected_dynamically": all(m["dynamically_rejected"] for m in report["mutants"].values() if m["cases"]) and any(m["cases"] for m in report["mutants"].values()),
        "fast_default_eligible": False,  # No change to the public API or default implementation.
    }


LIMITATIONS = (
    "original entry returns an i64 fingerprint. Separate private observation copies check every node of successful native and Wasm results",
    "logical cons/uncons counts come from the Python model of the authenticated definitions, not backend counters",
    "interpreter steps are real fuel counts; attributable work subtracts the control program at the same size",
    "native elapsed times are whole-process wall times including exec and runtime setup",
    "Native RSS is process-wide. The separate probe counts list cells at root release. Wasm uses one private heap cursor per call",
    "Core Wasm memory is linear-memory bytes after the run (bump cells are never freed within a root call)",
    "native -O0 replaces the CLI's fixed -O2 through an explicit clang shim; the C source is unchanged and recorded",
    "no tail-call elimination is assumed; the accumulator helper still recurses once per element",
    "boundary probes use the ramp distribution only; other distributions use the frozen secondary ladder",
)


def run(semaprax, node, clang, out: pathlib.Path, quick: bool) -> dict:
    spxlist.check_pins()
    source_text = spxlist.check_fixture()
    plan = spxlist.load_json(spxlist.PLAN)
    bench = Bench(semaprax, node, clang, out, source_text, plan)
    sizes = plan["quick_ladder"] if quick else plan["ladder"]
    cases = [bench.case(impl, "ramp", size, bench.backends, reps=1 if quick else None)
             for size in sizes for impl in IMPLEMENTATIONS]
    if not quick:
        cases += [bench.case(impl, dist, size, bench.backends)
                  for dist, dist_sizes in plan["secondary"].items() for size in dist_sizes
                  for impl in IMPLEMENTATIONS]
    boundaries = bench.boundaries(cases)
    held = plan["held_out"]
    held_out = [] if quick else [bench.case(impl, held["distribution"], held["size"], bench.backends,
                                            seed=held["seed"]) for impl in IMPLEMENTATIONS]
    report = {
        "schema": "semaprax.rattle-list-bench.v1",
        "evidence_class": "dynamic",
        "mode": "quick" if quick else "full",
        "plan_sha256": digest(spxlist.PLAN.read_bytes()),
        "fixture_sha256": digest(source_text.encode("utf-8")),
        "tools": {name: None if path is None else {"path": str(path), "sha256": digest(path.read_bytes())}
                  for name, path in (("semaprax", bench.semaprax), ("node", bench.node), ("clang", bench.clang))},
        "backends_run": bench.backends,
        "backends_not_run": bench.not_run,
        "cases": cases,
        "boundaries": boundaries,
        "held_out": held_out,
        "model_counts": bench.model_counts(sizes),
        "mutants": bench.mutants(),
        "limitations": list(LIMITATIONS),
    }
    report["gates"] = gates(report, 3 if quick else int(plan["slope_min_size"]))
    return report
