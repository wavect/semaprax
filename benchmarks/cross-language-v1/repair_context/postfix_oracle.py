"""Independent bounded evaluator and exact generated-source validator."""

HEADER = b'module compiled;\n\n@id("compiled.main")\nfn main() -> i64\n{\n'


class Refusal(ValueError):
    def __init__(self, reason, ordinal=None):
        super().__init__(reason)
        self.ordinal = ordinal


def evaluate(source: bytes) -> list[dict]:
    if not isinstance(source, bytes) or len(source) > 128:
        raise Refusal("source_limit")
    stack = []
    result = []
    for offset, byte in enumerate(source):
        if byte in b" \t\r\n":
            continue
        ordinal = len(result)
        if ordinal >= 31:
            raise Refusal("token_limit", ordinal)
        inputs = []
        token = chr(byte)
        if 48 <= byte <= 57:
            if len(stack) >= 8:
                raise Refusal("depth_limit", ordinal)
            value = byte - 48
        elif byte in b"+-*":
            if len(stack) < 2:
                raise Refusal("stack_underflow", ordinal)
            right, left = stack.pop(), stack.pop()
            inputs = [left[0], right[0]]
            if byte == 43:
                value = left[1] + right[1]
            elif byte == 45:
                value = left[1] - right[1]
            else:
                value = left[1] * right[1]
        elif byte == 126:
            if not stack:
                raise Refusal("stack_underflow", ordinal)
            previous = stack.pop()
            inputs = [previous[0]]
            value = -previous[1]
        else:
            raise Refusal("invalid_token", ordinal)
        stack.append((ordinal, value))
        result.append(
            {"ordinal": ordinal, "offset": offset, "token": token, "inputs": inputs, "value": value}
        )
    if not result:
        raise Refusal("empty_source")
    if len(stack) != 1:
        raise Refusal("final_depth", len(result) - 1)
    return result


def validate(source: bytes, generated: bytes) -> list[dict]:
    rows = evaluate(source)
    if not isinstance(generated, bytes) or not generated.startswith(HEADER):
        raise Refusal("header_mismatch")
    cursor = len(HEADER)
    for row in rows:
        ordinal, token, inputs = row["ordinal"], row["token"], row["inputs"]
        if not inputs:
            expr = token
        elif len(inputs) == 1:
            expr = f"0 - v{inputs[0]}"
        else:
            expr = f"v{inputs[0]} {token} v{inputs[1]}"
        line = f"    let v{ordinal} = {expr};\n".encode("ascii")
        if generated[cursor : cursor + len(line)] != line:
            raise Refusal("instruction_mismatch", ordinal)
        cursor += len(line)
    footer = f"    v{rows[-1]['ordinal']}\n}}\n".encode("ascii")
    if generated[cursor:] != footer:
        raise Refusal("footer_mismatch", rows[-1]["ordinal"])
    return rows
