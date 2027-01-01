# Repair field declarations and type names

Status: Diagnostic guide.

Audience: SEMAPRAX developers and editor integrators.

## Start with the highlighted prefix

For record fields, class fields and variant payload fields, `SPX-P106`
points to the first misplaced word when up to three recognized modifiers
precede a field name and colon. In `@id("p.x") pub let x: i64;`, remove
`pub let`, retain the ID and use a comma after the type.

```text
@id("p.x") x: i64,
```

The parser already stopped at the first syntax error. Its previous location
was the word after the first modifier. The new [recognizer](../src/parser/hints.rs)
runs only after the parser fails to find a colon. Names like `pub: i64,`
and `private: bool,` remain valid. The parser still reads `let: bool,` as a
field, and the verifier rejects its reserved name with `SPX-S110`. The hint
does not rewrite source or change what parses.

For a field named `let`, the reserved-name help suggests a legal spelling
such as `let_`. Change the declaration, construction and field reads together
while preserving the persistent ID. When matching an existing type, use its
actual legal field name. This help does not change the grammar.

```text
@id("example.value")
record Value {
    @id("example.value.field")
    let_: i64,
}

let value = Value { let_: 1 };
value.let_
```

The field name `timeout` is legal in SEMAPRAX. In a local check with official
AILANG 1.10.0, the following module produced `PAR_NO_PREFIX_PARSE` at 2:49.
This reproduces the record literal error reported in
[AILANG issue 3051](https://github.com/sunholo-data/ailang/issues/3051).

```text
module defaults
export pure func f(n: int) -> int = { let r = { timeout: n }; r.timeout }
```

A lone semicolon after the type now gets specific replacement advice. If
the next field or its `@id` appears directly after a type, insert the
missing comma before that token. The last comma before `}` remains optional
for records and variant payloads. Class fields still require a comma.

## Resolve the type before declaring a resource

When ordinary type lookup fails, [the verifier](../src/source_verify/hints.rs)
now gives one repair direction for each of these `SPX-T001` cases.

| Unknown spelling | First step |
| --- | --- |
| `json.Json` | Check the local type name. A project dependency requires an explicit `use type` declaration with the type's actual stable ID and module. |
| `Widget<i64>` | Check for a generic declaration accepting one argument, or import it in a project. |
| `Json` or `JSON` | Check for an authored type. For JSON processing, use [strict scanning](STRICT-JSON-SCAN-V1.md) on bytes or a [project record codec](APPLICATION-JSON-CODECS-V1.md). |
| `Int` or `String` | For the default integer use `i64`. Owned text is `string`. |

Qualified names take precedence over generic applications. The ordinary
unknown-name message remains for a plain unresolved `Widget`. Type parameter
scope errors retain `SPX-T220`. A successful lookup takes precedence over
all spelling hints, so programs can still declare a record named `Json`.

## Focused regression tests

The [parser cases](../tests/language/foreign_syntax_hints.rs) check byte
locations after a multibyte comment, malformed lookalikes and corrected
round trips. The [verifier cases](../tests/language/verifier_hints.rs)
check alternative spellings, precedence and authored names. Run both
filters in the shared language harness.

```sh
cargo test --locked -p semaprax --test language foreign_syntax_hints:: verifier_hints::
```
