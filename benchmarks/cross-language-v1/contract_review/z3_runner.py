"""Explicitly provisioned Z3 transport with closed, distinct verdicts.

Only an absolute path to an existing file is accepted; there is no PATH lookup
or default location. The child gets an empty environment, cwd `/`, the script
on stdin, z3's own hard timeout (`-T`) and an outer wall clock. A `sat`
answer is usable only with a strictly parsed `get-value` model.
"""

import hashlib
import os
import subprocess

STATUSES = ("sat", "unsat", "unknown", "timeout", "capacity_exceeded", "crash", "malformed")


def file_sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return "sha256:" + digest.hexdigest()


def _subprocess_runner(argv, data, timeout_s):
    done = subprocess.run(argv, input=data, capture_output=True, timeout=timeout_s,
                          env={}, cwd="/", check=False)
    return done.returncode, done.stdout, done.stderr


def parse_sexprs(text, max_items=100_000):
    tokens, i, n = [], 0, len(text)
    while i < n:
        ch = text[i]
        if ch.isspace():
            i += 1
        elif ch in "()":
            tokens.append(ch)
            i += 1
        elif ch == '"':
            j = text.find('"', i + 1)
            while j != -1 and j + 1 < n and text[j + 1] == '"':
                j = text.find('"', j + 2)
            if j == -1:
                raise ValueError("unterminated string")
            tokens.append(text[i:j + 1])
            i = j + 1
        else:
            j = i
            while j < n and not text[j].isspace() and text[j] not in '()"':
                j += 1
            tokens.append(text[i:j])
            i = j
        if len(tokens) > max_items:
            raise ValueError("too many tokens")
    stack, out = [[]], None
    for token in tokens:
        if token == "(":
            stack.append([])
            if len(stack) > 64:
                raise ValueError("nesting")
        elif token == ")":
            if len(stack) == 1:
                raise ValueError("unbalanced")
            done = stack.pop()
            stack[-1].append(done)
        else:
            stack[-1].append(token)
    if len(stack) != 1:
        raise ValueError("unterminated list")
    out = stack[0]
    return out


def _literal(item, ty):
    if ty == "bool":
        if item in ("true", "false"):
            return item == "true"
        raise ValueError("bool value")
    sign, digits = 1, item
    if isinstance(item, list):
        if len(item) != 2 or item[0] != "-":
            raise ValueError("int value")
        sign, digits = -1, item[1]
    if not isinstance(digits, str) or not digits.isdigit() or not digits.isascii():
        raise ValueError("int value")
    return sign * int(digits)


def parse_values(item, decls):
    if not isinstance(item, list) or len(item) != len(decls):
        raise ValueError("get-value shape")
    model = {}
    for entry, (name, ty) in zip(item, decls):
        if not isinstance(entry, list) or len(entry) != 2 or entry[0] != name:
            raise ValueError("get-value entry")
        model[name] = _literal(entry[1], ty)
    return model


class Z3:
    def __init__(self, path, timeout_ms=10_000, max_output_bytes=1 << 20, runner=None):
        if not isinstance(path, str) or not os.path.isabs(path):
            raise ValueError("z3 path must be absolute")
        if not os.path.isfile(path):
            raise ValueError("z3 path is not an existing file")
        if not isinstance(timeout_ms, int) or not 1 <= timeout_ms <= 600_000:
            raise ValueError("timeout_ms must be 1..600000")
        self.path, self.timeout_ms, self.max_output = path, timeout_ms, max_output_bytes
        self.runner = runner or _subprocess_runner
        self._identity = None

    def identity(self):
        if self._identity is None:
            try:
                rc, out, _ = self.runner([self.path, "--version"], b"", 5)
                version = out.decode("ascii", "replace").strip()[:200] if rc == 0 else "unavailable"
            except (OSError, subprocess.TimeoutExpired):
                version = "unavailable"
            self._identity = {"path": self.path, "sha256": file_sha256(self.path), "version": version}
        return self._identity

    def solve(self, text, decls):
        seconds = max(1, -(-self.timeout_ms // 1000))
        argv = [self.path, "-in", "-smt2", f"-T:{seconds}"]
        try:
            rc, out, err = self.runner(argv, text.encode("ascii"), seconds + 2)
        except subprocess.TimeoutExpired:
            return {"status": "timeout"}
        except OSError as exc:
            return {"status": "crash", "detail": type(exc).__name__}
        if len(out) > self.max_output or len(err) > self.max_output:
            return {"status": "capacity_exceeded"}
        try:
            items = parse_sexprs(out.decode("ascii"))
        except (UnicodeDecodeError, ValueError):
            return {"status": "malformed"}
        head = items[0] if items else None
        if head in ("unsat", "unknown", "timeout"):
            return {"status": head}
        if head != "sat":
            return {"status": "crash" if rc != 0 else "malformed"}
        if rc != 0:
            return {"status": "crash"}
        if len(items) != (2 if decls else 1):
            return {"status": "malformed"}
        try:
            model = parse_values(items[1], decls) if decls else {}
        except ValueError:
            return {"status": "malformed"}
        return {"status": "sat", "model": model}
