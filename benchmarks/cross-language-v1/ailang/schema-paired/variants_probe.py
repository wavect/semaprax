"""Six schemas in one pinned AILANG invocation."""

import runpy
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from probe import literal, main  # noqa: E402

CORPUS = runpy.run_path(str(Path(__file__).resolve().parent / "variants.py"))
CASES, EXPECTED = CORPUS["CASES"], CORPUS["EXPECTED"]


def source(upstream, repeat, cases=CASES):
    marker = "module std/jsonschema\n"
    if upstream.count(marker) != 1:
        raise ValueError("module declaration drift")
    # Only the declaration changes in the copied upstream code; extra import and
    # driver are inserted around it in the scratch source.
    upstream = upstream.replace(marker, "module probe\nimport std/json (decode)\n", 1)
    groups = []
    for _, schema, document, _ in cases:
        if not groups or groups[-1][0] != schema:
            groups.append((schema, []))
        groups[-1][1].append(document)
    expression = """match decode("{\\"unknownKeyword\\":true}") {
      Err(_) => "refusal-decode-error",
      Ok(bad) => match compile(bad) {
        Ok(_) => "refusal-accepted",
        Err(_) => "refused"
      }
    }"""
    for schema, documents in reversed(groups):
        calls = ", ".join("observe(s, " + literal(doc) + ")" for doc in documents)
        expression = (
            "match decode(" + literal(schema) + ") { "
            'Err(_) => "schema-decode-error", Ok(root) => match compile(root) { '
            'Err(_) => "schema-compile-error", Ok(s) => '
            'let observations = join("|", ['
            + calls
            + "]) in let rest = ("
            + expression
            + ') in "${observations}|${rest}" } }'
        )
    return (
        upstream
        + """

pure func observe(s: Schema, raw: string) -> string =
  match decode(raw) {
    Err(_) => "decode-error",
    Ok(value) => match validateCompiled(s, value) {
      Ok(_) => "valid",
      Err(errors) => "invalid:${join(",", map(\\e. "${e.path}=${e.keyword}", errors))}"
    }
  }

export pure func main() -> string =
  """
        + expression
        + "\n"
    )


if __name__ == "__main__":
    sys.exit(main(CASES, EXPECTED, source, multiple=True))
