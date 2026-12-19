"""Audit NUL-delimited tracked paths for common Windows checkout hazards."""

import json
import sys

MAX_BYTES = 32 * 1024 * 1024
MAX_PATHS = 500_000
MAX_FINDINGS = 10_000
MAX_PATH_BYTES = 16_384
MAX_DEPTH = 128
MAX_PREFIX_BYTES = 64 * 1024 * 1024
MAX_OUTPUT_BYTES = 8 * 1024 * 1024
SCHEMA = "semaprax.checkout-paths.v1"
DEVICES = {
    "CON",
    "PRN",
    "AUX",
    "NUL",
    *(f"COM{i}" for i in "123456789¹²³"),
    *(f"LPT{i}" for i in "123456789¹²³"),
}


class Refusal(ValueError):
    pass


def audit(raw):
    if len(raw) > MAX_BYTES:
        raise Refusal("input_limit")
    if raw and not raw.endswith(b"\0"):
        raise Refusal("missing_nul")
    if raw.count(b"\0") > MAX_PATHS:
        raise Refusal("path_limit")
    try:
        paths = [part.decode("utf-8") for part in raw[:-1].split(b"\0")] if raw else []
    except UnicodeDecodeError as error:
        raise Refusal("non_utf8_path") from error
    if len(paths) > MAX_PATHS:
        raise Refusal("path_limit")
    if any(not path for path in paths) or len(set(paths)) != len(paths):
        raise Refusal("empty_or_duplicate_path")
    paths.sort(key=lambda path: path.encode("utf-8"))
    findings = []
    groups = {}
    seen_findings = set()
    prefix_bytes = 0
    output_bytes = 128

    def add(kind, path, other=None):
        nonlocal output_bytes
        identity = (kind, path, other)
        if identity in seen_findings:
            return
        seen_findings.add(identity)
        if len(findings) >= MAX_FINDINGS:
            raise Refusal("finding_limit")
        finding = {"kind": kind, "path": path}
        if other is not None:
            finding["other"] = other
        output_bytes += (
            len(json.dumps(finding, ensure_ascii=True, separators=(",", ":")).encode("ascii")) + 1
        )
        if output_bytes > MAX_OUTPUT_BYTES:
            raise Refusal("output_limit")
        findings.append(finding)

    for path in paths:
        if len(path.encode("utf-8")) > MAX_PATH_BYTES:
            raise Refusal("path_length_limit")
        parts = path.split("/")
        if len(parts) > MAX_DEPTH:
            raise Refusal("depth_limit")
        if any(part in ("", ".", "..") for part in parts):
            raise Refusal("invalid_path")
        for index, part in enumerate(parts):
            prefix = "/".join(parts[: index + 1])
            prefix_bytes += len(prefix.encode("utf-8"))
            if prefix_bytes > MAX_PREFIX_BYTES:
                raise Refusal("prefix_limit")
            if any(ord(char) < 32 or char in '<>:"\\|?*' for char in part):
                add("forbidden_character", prefix)
            if part.endswith((".", " ")):
                add("trailing_dot_or_space", prefix)
            if part.split(".", 1)[0].rstrip(" .").upper() in DEVICES:
                add("reserved_device_name", prefix)
            key = tuple(component.casefold() for component in parts[: index + 1])
            kind = "file" if index == len(parts) - 1 else "directory"
            previous = groups.get(key)
            if previous is None:
                groups[key] = (prefix, kind)
            elif previous != (prefix, kind):
                add("case_or_type_collision", prefix, previous[0])
    findings.sort(
        key=lambda item: (
            item["path"].encode("utf-8"),
            item["kind"],
            item.get("other", "").encode("utf-8"),
        )
    )
    result = {"schema": SCHEMA, "paths": len(paths), "findings": findings}
    if (
        len(json.dumps(result, ensure_ascii=True, separators=(",", ":")).encode("ascii")) + 1
        > MAX_OUTPUT_BYTES
    ):
        raise Refusal("output_limit")
    return result


def main():
    try:
        result = audit(sys.stdin.buffer.read(MAX_BYTES + 1))
    except Refusal as error:
        print(json.dumps({"schema": SCHEMA, "error": str(error)}, separators=(",", ":")))
        return 2
    print(json.dumps(result, ensure_ascii=True, separators=(",", ":")))
    return int(bool(result["findings"]))


if __name__ == "__main__":
    sys.exit(main())
