### Formatting fields and JSON values

| Function | Signature |
| --- | --- |
| `string_format` | `(literal, fields...) -> string`; literal-only template, up to 32 fields; `{}`, `{:.2}`, `{:>8}`, `{:<8}`, `{:-^8}`, `{:08}` |
| `json_parse(text)` | `Result<Json, string>`; `v["user"][0]`, `v["n"].as_i64()`, `v["n"] = 3;`, `v.push(x);`, `println(v)`, `let v: Json = {"a": [1]};` ([JSON Value](JSON-VALUE-V1.md)) |
