# Compile a schema inside an app

Status: experimental source library for single files. The focused test is
`language::printing_web::compiled_schema`.

[compiled.spx](compiled.spx) validates [`Json` values](../../docs/JSON-VALUE-V1.md)
in a running SEMAPRAX program. It is pure source without capabilities, a host
process or generated code. Put its declarations in your file and call:

```text
let source: Json = json_parse(schema_text).unwrap();
let schema = schema_compile(source);
match schema_state(schema) {
    SchemaState::Ready {} => 0,
    SchemaState::Malformed {} => 1,
    SchemaState::Unsupported {} => 2,
    SchemaState::TooLarge {} => 3,
}
let verdict = schema_validate(schema, value);
```

`schema_validate` borrows both arguments, so one compiled schema serves any
number of values. It reads the compiled table and the decoded value; it parses
neither the schema nor the value again.

## Answers

| Call | Answer |
| --- | --- |
| `schema_state(schema)` | `Ready`, `Malformed`, `Unsupported` or `TooLarge` |
| `schema.path` | JSON Pointer to the refused part of the schema |
| `schema_outcome(verdict)` | `Valid`, `Invalid`, `ValueTooLarge` or `NotReady` |
| `schema_rule(verdict)` | the broken rule as a `SchemaRule` |
| `verdict.path` | JSON Pointer to the part of the value |
| `verdict.name` | the missing member, for `Required` |

A schema that is not `Ready` never accepts a value: the outcome is `NotReady`.

A verdict has the **first** failure only. Values are visited level by level, in
document order within a level. One value is checked in the order type, `enum`,
`const`, its bounds, missing members, members that are not allowed.
`AdditionalProperties` points to the member, `Required` to the object.

## Keywords

- `true`, `false` and `{}`; `type` as a name or a list of unique names
- `enum` and `const` with null, booleans, strings and `i64` integers
- `minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum` with `i64` integers
- `minLength` and `maxLength`, in Unicode scalar values
- `items`, `minItems`, `maxItems`
- `properties`, `required`, `additionalProperties`
- `title`, `description`, `$comment`, and at the root `$schema` of Draft 2020-12

Every other keyword is `Unsupported`, as are `$ref`, `pattern`, `allOf` and its
kin, fractional bounds and compound constants. A known keyword with a wrong
value is `Malformed`, as is an empty or duplicate-valued `enum` or a name that `required` repeats.
Use the [generator](README.md) or the [runtime engine](RUNTIME.md) for those.

`1.0` is an integer and equals `1`. Integers compare exactly, also beyond `i64`.
A number with a point or an exponent is the nearest `f64`, as `Json` holds it.

## Limits

| Part | Most |
| --- | --- |
| Schema nodes in `Json`, counting keys | 4,096 |
| Schemas inside one schema | 256 |
| Schemas inside each other | 32 |
| Members in `properties`, names in `required` | 64 each |
| Values in one `enum` | 256 |
| Value nodes in `Json`, counting keys | 16,384 |

More is `TooLarge` or `ValueTooLarge`. Compilation and validation keep a work
list and do not recurse, so depth uses no call stack. Each value is checked by
at most one schema. An object costs its members times the named properties.
The step and memory limits of the engine still apply, and `json_parse` has its
own limits.

`Json` belongs to one file. In a Project, keep the library and the decoded
values in the same module. There is no `std` package yet.
