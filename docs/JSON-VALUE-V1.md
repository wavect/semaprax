# JSON Value v1

Status: implemented for single files as source that the compiler provides; run by hand on the interpreter, native C11 and the web package.

Audience: language users, agent authors, and compiler contributors.

A file reads, changes and writes JSON with the type `Json`. It needs no import.

```text
fn total(text: string) -> Result<i64, string> {
    let v = json_parse(text)?;
    let mut sum = 0;
    for item in v["items"] {
        sum += item["price"].as_i64().unwrap_or(0);
    }
    Ok(sum)
}

let mut reply: Json = {"ok": true, "names": []};
reply["names"].push("Ada");
reply["count"] = 1;
println(reply);                 // {"ok":true,"names":["Ada"],"count":1}
```

## Reading

| Written | Gives |
| --- | --- |
| `json_parse(text)`, `Json::parse(text)` | `Result<Json, string>` |
| `json_parse(text).unwrap()` | the `Json`; a text that is none fails with `requires is_valid_json` and its byte |
| `v["key"]`, `v[2]`, `v["a"][0]["b"]` | the part as a `Json`; a missing one fails with `requires has_key` or `requires index < length` |
| `v.get("key")` | `Option<Json>` |
| `v.has("key")` | `bool` |
| `v.as_i64()`, `v.as_f64()`, `v.as_bool()`, `v.as_string()` | an `Option`, `None` for another kind |
| `v.as_i64().unwrap()` and its kin, `i64(v)`, `f64(v)` | the value; another kind fails |
| `v.len()` | `i64`: elements or members, and 0 for a scalar |
| `v.keys()` | `Vec<string>` in the order of the text |
| `v.kind()` | `"object"`, `"array"`, `"string"`, `"number"`, `"bool"` or `"null"`; also `v.is_null()` and so on |
| `for x in v["items"]`, `for (key, x) in v` | each element, each member |
| `println(v)`, `f"{v}"`, `v.to_string()` | the text |

A path copies nothing: `v["a"][0]["n"].as_i64()` finds the number in `v`. `v["a"]` as
a value of its own copies that part. `v[i]` walks to the element, so visit a long
list with `for`.

To distinguish an absent field from a present empty object, move the
selected value into the result and give absence its own error.

```text
@id("read")
fn read(text: string) -> Result<Json, string> {
    let v = json_parse(text)?;
    match own v.get("fields") { Some(fields) => Ok(fields), None => Err("missing"), }
}
```

The parse error passes through `?`. The selected field can also leave through
`if let Some(fields) = v.get("fields") { return Ok(fields); }` followed by
`Err("missing")`. Returning `Ok(json_object())` for absence instead triggers
[SPX-LINT024](LINT-V1.md#missing-data-that-becomes-an-empty-success).

## Building

| Written | Meaning |
| --- | --- |
| `let v: Json = {"a": 1, "b": [true, null]};` | a literal; an element may be any text, number, `bool` or `Json` |
| `json_object()`, `json_array()`, `json_null()`, `json_value(x)`, `json!({"a": x})` | a value |
| `v["key"] = x;`, `v.set("key", x);` | adds the member or replaces its value in its place |
| `v.push(x);` | adds an element |

The changes need `let mut v` and work on a part, as `v["a"]["b"] = 1;`. They do not
change a value that a loop visits. An element of a list is not replaced, no member is
removed, and there is no `v["n"] += 1`: take the number out and write it back. A `Vec`
is no `Json`: push its elements. A literal has about 100 members, as each nests one
call.

## Which texts are read

JSON as RFC 8259 has it, with these answers where it leaves a choice:

- An error reads ``expected `,` or `]` at byte 6 (line 1, column 7)``. The byte counts
  from 0, lines and columns from 1, and a column is a character.
- A text has at most 4,194,304 bytes, 128 values inside each other and 65,536 members
  in one object. More is an error with the place.
- A key that stands twice in one object is an error, also when one is written `\u0061`.
- `\ud800` without its second half is an error, as no text holds it. So is a control
  character that is not escaped.
- A number without `.` and `e` keeps its digits, also beyond `i64`: `as_i64()` is then
  `None`. Every other number is the nearest `f64`, and one beyond `f64` is an error.

## What is written

The text has no blanks, and members stay in their order. A text escapes `"`, `\`, `\b`,
`\f`, `\n`, `\r`, `\t` and other characters below U+0020 as `\u001f`; everything else is
UTF-8. An `f64` is its [shortest text](STRING-PLUS-V1.md): `0.1`, `1.0`, `1e+21`. NaN and
infinity fail with the contract of `json_f64`. Reading the text again gives the same
value.

## How it is made

`Json` is a record with the text and three numbers for each value and key: where it
starts, where it ends, and which one follows. The provided functions work on the two
fields. `fmt` prints the calls, `json_as_i64(string_as_str(v.text), v.nodes, …)`, and
leaves out the record and the functions as it does for
[`string_split`](TEXT-TOOLKIT-V1.md#split-and-lines). A file that declares a type `Json`
keeps its own, and none of this applies. In a Project each file has a `Json` of its
own: pass the text between files. A name in a file shows its type by its declaration;
bind the result of a longer expression with `let v: Json = …;` first, and a field of a
record that is a `Json` with `let v: Json = row.body;`.

The parser reads the borrowed byte length before copying input. Up to 131,072
bytes it takes the first two tokens directly from the named view, enough for a
single scalar or a one-member scalar object. When a third token is needed it
takes one stable copy for the remaining slices. This bounds repeated whole-view
validation. Larger inputs use that copy from the start. The limit of 4,194,304
bytes applies to both. The parser still scans the original bytes to compute
line and column on an error.

A file that only parses a value does not acquire the `json_cut` helper or a
byte range descriptor. A projection that needs the helper retains its normal
name conflict checks. If the compact value exceeds the 131,072-byte
`Slice<u8>` limit, the helper slices the named string view instead. This
keeps the original byte offsets, including when a small member follows a
long string. The selected bytes still form an owned result. An engine can
validate the whole view on each projection. This does not enlarge the
byte-slice, host-input or execution limits.

To check values against a JSON schema inside a program, use the source library
[compiled.spx](../scripts/json_schema/COMPILED.md). It reads the two fields of `Json`.

The gate is `language::printing_web::json_values`.
