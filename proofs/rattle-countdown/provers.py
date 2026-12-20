"""Explicitly provisioned obligation checkers: a Z3 binary or pinned Lean 4.34.0."""
from __future__ import annotations

import os
import pathlib
import re
import subprocess
import tempfile

from model import Goal, eval_term

LEAN_VERSION = "4.34.0"
TIMEOUT_S = 120


class ToolError(Exception):
    def __init__(self, code: str, detail: str = "") -> None:
        super().__init__(f"{code}: {detail}")
        self.code, self.detail = code, detail


def minimal_env() -> dict:
    """No ambient home, credentials or tool configuration reach a child."""
    env = {k: os.environ[k] for k in ("PATH", "TMPDIR", "SYSTEMROOT") if k in os.environ}
    env["LC_ALL"] = "C"
    return env


def executable(path: str, label: str) -> pathlib.Path:
    p = pathlib.Path(path).resolve()
    if not (p.is_file() and os.access(p, os.X_OK)):
        raise ToolError("tool_not_executable", f"{label}: {path}")
    return p


def run_tool(argv: list, cwd: str, timeout: int = TIMEOUT_S) -> subprocess.CompletedProcess:
    try:
        return subprocess.run(argv, cwd=cwd, env=minimal_env(), capture_output=True,
                              text=True, timeout=timeout, check=False)
    except subprocess.TimeoutExpired:
        raise ToolError("tool_timeout", str(argv[0])) from None


def _vars(goal: Goal) -> list[str]:
    names: set[str] = set()

    def walk(t: tuple) -> None:
        if t[0] == "var":
            names.add(t[1])
        elif t[0] == "ediv":
            walk(t[1])
        elif t[0] not in ("int", "true", "false"):
            for a in t[1:]:
                walk(a)

    for t in goal.hyps + (goal.concl,):
        walk(t)
    for _, t in goal.post:
        walk(t)
    return sorted(names)


_SMT = {"add": "+", "sub": "-", "mul": "*", "lt": "<", "le": "<=", "gt": ">", "ge": ">=",
        "eq": "=", "and": "and", "or": "or"}
_LEAN = {"add": "+", "sub": "-", "mul": "*", "lt": "<", "le": "≤", "gt": ">", "ge": "≥",
         "eq": "=", "ne": "≠", "and": "∧", "or": "∨"}


def smt(t: tuple) -> str:
    op = t[0]
    if op == "int":
        return str(t[1]) if t[1] >= 0 else f"(- {-t[1]})"
    if op == "var":
        return f"v_{t[1]}"
    if op in ("true", "false"):
        return op
    if op == "neg":
        return f"(- {smt(t[1])})"
    if op == "not":
        return f"(not {smt(t[1])})"
    if op == "ediv":
        return f"(div {smt(t[1])} {t[2]})"
    if op == "ne":
        return f"(not (= {smt(t[1])} {smt(t[2])}))"
    return f"({_SMT[op]} {smt(t[1])} {smt(t[2])})"


def lean(t: tuple) -> str:
    op = t[0]
    if op == "int":
        return str(t[1]) if t[1] >= 0 else f"({t[1]})"
    if op == "var":
        return f"v_{t[1]}"
    if op in ("true", "false"):
        return op.capitalize()
    if op == "neg":
        return f"(-{lean(t[1])})"
    if op == "not":
        return f"(¬{lean(t[1])})"
    if op == "ediv":
        # Only ever applied to a nonnegative dividend and positive literal,
        # where Euclidean, floor and truncating division coincide.
        return f"({lean(t[1])} / {t[2]})"
    return f"({lean(t[1])} {_LEAN[op]} {lean(t[2])})"


def _sexp(text: str) -> list:
    tokens = re.findall(r"\(|\)|[^\s()]+", text)
    stack: list = [[]]
    for tok in tokens:
        if tok == "(":
            stack.append([])
        elif tok == ")":
            done = stack.pop()
            stack[-1].append(done)
        else:
            stack[-1].append(tok)
    return stack[0]


def _int(v: object) -> int:
    if isinstance(v, list) and len(v) == 2 and v[0] == "-":
        return -_int(v[1])
    if isinstance(v, str) and re.fullmatch(r"[0-9]+", v):
        return int(v)
    raise ToolError("unparseable_model_value", repr(v))


class Z3:
    kind = "z3"

    def __init__(self, path: str) -> None:
        self.path = executable(path, "z3")
        self.workdir = tempfile.mkdtemp(prefix="rattle-countdown-z3-")
        out = run_tool([str(self.path), "--version"], self.workdir)
        if out.returncode != 0 or not out.stdout.startswith("Z3 version"):
            raise ToolError("z3_version_unreadable", out.stdout.strip() or out.stderr.strip())
        self.version = out.stdout.strip()

    def _query(self, goal: Goal, names: list, tail: str) -> list[str]:
        lines = ["(set-option :timeout 20000)"]
        lines += [f"(declare-const v_{n} Int)" for n in names]
        lines += [f"(assert {smt(h)})" for h in goal.hyps]
        lines += [f"(assert (not {smt(goal.concl)}))", tail]
        script = pathlib.Path(self.workdir, "goal.smt2")
        script.write_text("\n".join(lines) + "\n", encoding="utf-8")
        out = run_tool([str(self.path), "-smt2", str(script)], self.workdir)
        return out.stdout.strip().splitlines()

    def prove_all(self, goals: list[Goal]) -> list[dict]:
        return [self._prove(goal) for goal in goals]

    def _prove(self, goal: Goal) -> dict:
        names = _vars(goal)
        answer = (self._query(goal, names, "(check-sat)") or ["no-output"])[0]
        if answer == "unsat":
            return {"status": "proved"}
        if answer != "sat":
            return {"status": "unproved", "detail": f"z3:{answer}"}
        get = f"(check-sat)\n(get-value ({' '.join('v_' + n for n in names)}))"
        objective = f"(minimize (+ 0 {' '.join(f'(abs v_{n})' for n in names)}))"
        lines = self._query(goal, names, objective + "\n" + get)
        minimized = bool(lines) and lines[0] == "sat"
        if not minimized:
            lines = self._query(goal, names, get)
        if not lines or lines[0] != "sat":
            return {"status": "refuted", "counterexample": None}
        pairs = _sexp("\n".join(lines[1:]))[0]
        pre = {name[2:]: _int(value) for name, value in pairs}
        fact = {"pre": pre, "minimized": minimized}
        if goal.post:
            fact["post"] = {n: eval_term(t, pre) for n, t in goal.post}
        return {"status": "refuted", "counterexample": fact}


class Lean:
    kind = "lean"

    def __init__(self, path: str) -> None:
        self.path = executable(path, "lean")
        self.workdir = tempfile.mkdtemp(prefix="rattle-countdown-lean-")
        out = run_tool([str(self.path), "--version"], self.workdir)
        if f"version {LEAN_VERSION}" not in out.stdout:
            raise ToolError("lean_version_mismatch",
                            f"require Lean {LEAN_VERSION}, found {out.stdout.strip() or out.stderr.strip()}")
        self.version = out.stdout.strip()

    def prove_all(self, goals: list[Goal]) -> list[dict]:
        """One Lean file; each theorem's line span attributes its errors."""
        lines, spans = [], []
        for i, goal in enumerate(goals):
            start = len(lines) + 1
            binders = " ".join(f"v_{n}" for n in _vars(goal))
            hyps = " ".join(f"(h{j} : {lean(h)})" for j, h in enumerate(goal.hyps))
            lines.append(f"theorem goal_{i} ({binders} : Int) {hyps} :")
            lines.append(f"    {lean(goal.concl)} := by")
            lines.append("  omega")
            lines.append("")
            spans.append((start, len(lines)))
        source = pathlib.Path(self.workdir, "Obligations.lean")
        source.write_text("\n".join(lines), encoding="utf-8")
        out = run_tool([str(self.path), source.name], self.workdir, timeout=TIMEOUT_S * 5)
        errors: dict[int, str] = {}
        for line in (out.stdout + out.stderr).splitlines():
            m = re.match(r"^.*?Obligations\.lean:(\d+):\d+: error: (.*)$", line)
            if m:
                row = int(m.group(1))
                for i, (lo, hi) in enumerate(spans):
                    if lo <= row <= hi:
                        errors.setdefault(i, m.group(2).strip())
        if out.returncode != 0 and not errors:
            raise ToolError("lean_failed_without_attribution", (out.stderr or out.stdout).strip()[:400])
        return [{"status": "unproved", "detail": f"lean:{errors[i]}"} if i in errors
                else {"status": "proved"} for i in range(len(goals))]
