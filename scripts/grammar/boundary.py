"""Find a generated entry's boundary without repairing or formatting its source."""

from __future__ import annotations

import re

import check

# Use the grammar's identifier and whitespace rules. Even malformed and
# unfinished literals hide their contents until the unescaped closing quote.
# The compiler still decides whether the escape sequences are legal.
_TOKEN = re.compile(
    rf"(?P<trivia>{check.SPACE}+|//[^\n]*)"
    r'''|"(?:[^"\\]|\\[\s\S])*(?:"|\\?\Z)'''
    r"""|'(?:[^'\\]|\\[\s\S])*(?:'|\\?\Z)"""
    rf"|{check.NAMED['IDENT']}|==|!=|<=|>=|=>|->|[\s\S]"
)
_PAIRS = {"(": ")", "[": "]", "{": "}"}
_MARKER = re.compile(rf"\[end of text\]{check.SPACE}*\Z")


def _outer(text):
    """Emit balanced groups as single tokens with their original end offsets."""
    stack = []
    for match in _TOKEN.finditer(text):
        if match.lastgroup == "trivia":
            continue
        token = match[0]
        if token in _PAIRS:
            stack.append(token)
        elif token in _PAIRS.values():
            if not stack or _PAIRS[stack[-1]] != token:
                return
            group = stack.pop()
            if not stack:
                yield group + token, match.end()
        elif not stack:
            yield token, match.end()


def _body(tokens):
    """After the parameter group, skip the signature and its clause groups."""
    previous = None
    expression = False
    pending_blocks = 0
    for token, end in tokens:
        if token == ";":
            return end if expression else None
        if expression:
            continue
        if token == "=":
            expression = True
        elif token in ("if", "elif", "elseif", "match"):
            # A contract condition may itself contain a conditional or match.
            pending_blocks += 1
        elif token == "{}":
            if pending_blocks:
                pending_blocks -= 1
            elif previous not in ("uses", "requires", "ensures", "decreases", "else"):
                return end
        elif token == "fn" and previous != "->":
            # Never borrow the body of the next declaration.
            return None
        previous = token
    return None


def main_end(text: str) -> int | None:
    """Exclusive character offset of the first top-level main body, if closed."""
    tokens = _outer(text)
    previous = None
    for token, _ in tokens:
        if previous == "fn" and token == "main":
            group, _ = next(tokens, (None, None))
            if group == "<":
                for part, _ in tokens:
                    if part == ">":
                        break
                    if part in ("{}", "()", ";"):
                        return None
                group, _ = next(tokens, (None, None))
            if group == "()":
                return _body(tokens)
            return None
        previous = token
    return None


def candidate(raw: str) -> tuple[str, bool]:
    """Use the same exact prefix for generation and replay, including trivia."""
    end = main_end(raw)
    if end is not None:
        return raw[:end], True
    marker = _MARKER.search(raw)
    if marker and any(m.start() == marker.start() for m in _TOKEN.finditer(raw)):
        # Only the final transport suffix beginning at a token boundary.
        # A marker inside a comment or an unfinished literal is source.
        return raw[:marker.start()], False
    return raw, False
