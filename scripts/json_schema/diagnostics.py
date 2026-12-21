"""Bound diagnostic words to their table and document for offline rendering."""

import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from admission import Refusal, expect  # noqa: E402
from instance_paths import locations  # noqa: E402
from responses import compact  # noqa: E402
from table import digest, encode, pack, unpack  # noqa: E402

WIRE = "spx.diagnostics.1"
LIMIT = 1 << 20
MESSAGES = {
    "document": "The input is not a strict JSON document.",
    "limit": "The input exceeds the validator's size or number limits.",
    "type": "Use a value of an allowed type.",
    "integer": "Use a number with no fractional part.",
    "required": "A required member is missing.",
    "dependentRequired": "A member required by another member is missing.",
    "additionalProperties": "Remove this unrecognized member.",
    "false": "The schema forbids this location.",
    "enum": "Choose one of the listed values.",
    "const": "Use the value specified by the schema.",
    "pattern": "The string does not match the required pattern.",
    "minLength": "The string has too few characters.",
    "maxLength": "The string has too many characters.",
    "minProperties": "The object has too few members.",
    "maxProperties": "The object has too many members.",
    "minItems": "The array has too few elements.",
    "maxItems": "The array has too many elements.",
    "uniqueItems": "The array contains duplicate values.",
    "contains": "No array element matches the required schema.",
    "minContains": "Too few array elements match the required schema.",
    "maxContains": "Too many array elements match the required schema.",
    "minimum": "The number is below the minimum.",
    "exclusiveMinimum": "The number must exceed the lower bound.",
    "maximum": "The number exceeds the maximum.",
    "exclusiveMaximum": "The number must be below the upper bound.",
    "multipleOf": "Use a multiple of the specified divisor.",
    "anyOf": "At least one alternative must match.",
    "oneOf": "Exactly one alternative must match.",
    "not": "The value matches a forbidden schema.",
}


def checked_report(report, binding):
    try:
        expect(
            type(report) is dict
            and report.get("protocol")
            in ("semaprax.schema.v5", "semaprax.schema.v6", "semaprax.schema.v7"),
            "protocol",
        )
        expect(unpack(pack(report), binding) == report, "table")
        for row in report["errors"][3:]:
            compact(row)
            expect(row[0] in MESSAGES, "rule")
    except Refusal:
        raise
    except (KeyError, TypeError, IndexError, ValueError, AttributeError):
        raise Refusal("table") from None


def checked_words(words, report, document, truncated):
    expect(type(words) is list and len(words) <= 64, "words")
    expect(type(truncated) is bool and (not truncated or len(words) == 64), "truncated")
    expect(all(type(w) is int and w > 0 for w in words), "words")
    if any(w in (1, 2) for w in words):
        expect(len(words) == 1 and not truncated, "words")
        return {}
    expect(type(document) is bytes and len(document) <= 4096, "document-size")
    positions = locations(document)
    for word in words:
        code, offset = divmod(word, 4096)
        expect(3 <= code < len(report["errors"]), "unknown-code")
        expect(offset in positions, "offset")
    return positions


def packet(report, document, words):
    """Seal up to 64 failures and indicate whether a 65th was observed."""
    expect(type(document) is bytes and len(document) <= LIMIT, "document-size")
    try:
        binding = report["binding"]
    except (TypeError, KeyError):
        raise Refusal("table") from None
    checked_report(report, binding)
    expect(type(words) is list and 1 <= len(words) <= 65, "words")
    expect(all(type(w) is int and w >= 0 for w in words), "words")
    truncated = len(words) == 65 and all(w > 0 for w in words)
    if truncated:
        selected = words[:64]
        # Validate the overflow word too, without retaining its location.
        expect(words[64] >= 3 * 4096, "words")
        checked_words([words[64]], report, document, False)
    else:
        expect(words[-1] == 0 and all(w > 0 for w in words[:-1]), "words")
        selected = words[:-1]
    checked_words(selected, report, document, truncated)
    raw = encode([WIRE, binding, digest(document), truncated, selected])
    expect(len(raw) <= LIMIT, "packet-size")
    return raw


def expand(raw, report, binding, document):
    """Render a canonical packet only against its exact table and document."""
    expect(type(raw) is bytes and 0 < len(raw) <= LIMIT, "packet-size")
    expect(type(document) is bytes and len(document) <= LIMIT, "document-size")
    checked_report(report, binding)
    try:
        data = json.loads(raw.decode("ascii"))
        expect(type(data) is list and len(data) == 5 and data[0] == WIRE, "packet")
        _, claimed, doc_hash, truncated, words = data
        expect(claimed == binding and doc_hash == digest(document), "stale")
        expect(encode(data) == raw, "noncanonical")
        positions = checked_words(words, report, document, truncated)
        errors = []
        for word in words:
            if word in (1, 2):
                keyword = report["errors"][word][0]
                path, offset, schema_path = "", None, ""
            else:
                code, offset = divmod(word, 4096)
                keyword, schema_path = report["errors"][code]
                path = positions[offset]
            errors.append(
                dict(
                    keyword=keyword,
                    message=MESSAGES[keyword],
                    instancePath=path,
                    schemaPath=schema_path,
                    offset=offset,
                )
            )
        rendered = encode(dict(truncated=truncated, errors=errors))
        expect(len(rendered) <= LIMIT, "output-limit")
        return rendered
    except Refusal:
        raise
    except (ValueError, RecursionError, TypeError, IndexError):
        raise Refusal("packet") from None


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--table", required=True)
    parser.add_argument("--binding", required=True)
    parser.add_argument("--document", required=True)
    args = parser.parse_args()
    try:
        with open(args.table, "rb") as f:
            report = unpack(f.read(LIMIT + 1), args.binding)
        with open(args.document, "rb") as f:
            document = f.read(LIMIT + 1)
        result = expand(
            sys.stdin.buffer.read(LIMIT + 1), report, args.binding, document
        )
    except Refusal as error:
        sys.stderr.buffer.write(encode(dict(error=error.code, path=error.path)))
        return 1
    except OSError:
        sys.stderr.buffer.write(encode(dict(error="io", path="")))
        return 1
    sys.stdout.buffer.write(result)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
