# Bounded YAML configuration

Partial alloc-tier package. Five focused tests passed locally on macOS arm64
with the interpreter, native C11 and Core Wasm. A separate PyYAML 6.0.3
check compared the admitted fixture documents with their canonical forms.
It uses BaseLoader for text structure. The package tests check scalar types.

`std.yaml` reads one document in a block-style subset of YAML 1.2 from a
`borrow Slice<u8>`, and writes it back either with one scalar replaced or in one
canonical form. It is ordinary checked source with no effects: it opens no path,
constructs no objects and runs nothing.

Use it from an `owned-data-api.v1` project with `std.yaml = "^0.1.0"` in
`[dependencies]`. [examples.spx](src/examples.spx) changes the image of a
deployment manifest and keeps its comment.

`parse(document, limits)` returns an owned `Tree`. Check `parse_fault(tree)`
first; a refused document has no nodes. The tree holds offsets, not text, so pass
the same document bytes to the later calls. Nodes are numbered from 0, the root,
in document order.

| Function | Result |
| --- | --- |
| `default_limits()` | `Limits { bytes, depth, nodes }` at the ceilings below |
| `parse_fault(tree)`, `fault_offset(tree)` | fault code or 0; byte offset or -1 |
| `line_at`, `column_at` `(document, offset)` | line and byte column, from 1 |
| `node_count(tree)`, `node_kind(tree, node)` | `i64`; kind 1 mapping, 2 sequence, 3 scalar, 0 no such node |
| `node_offset(tree, node)` | byte offset where the node is written |
| `node_parent`, `first_child`, `next_sibling` `(tree, node)` | node or -1 |
| `find_key(document, tree, mapping, name)` | value node of this key, or -1 |
| `key_is(document, tree, node, name)`, `scalar_is(document, tree, node, expected)` | `bool` without allocating |
| `scalar_type(document, tree, node)` | 1 null, 2 boolean, 3 integer, 4 float, 5 string, 0 no scalar |
| `read_key`, `read_scalar` `(document, tree, node)` | `Content` with the decoded text |
| `replace_text(document, tree, node, value)` | `Content`: the document with this scalar as a double-quoted string |
| `replace_plain(document, tree, node, value)` | the same with a null, boolean or number written as given |
| `encode(document, tree)` | `Content`: the canonical form |

`Content { data, fault }` holds the result bytes, or empty data and a fault.

## Dialect

- Block mappings and sequences, comments, one leading `---` line, LF or CRLF.
- Plain, single-quoted and double-quoted scalars on one line.
- Literal blocks `|`, `|-` and `|+` for text over several lines. At the top level
  their text needs at least one space of indentation.
- Flow sequences of scalars on one line, such as `[main, 'release/**']`, and `{}`.
- Escapes `\0 \a \b \t \n \v \f \r \e \" \/ \\`, escaped space and tab, `\xXX`,
  `\uXXXX` and `\UXXXXXXXX`.

Plain scalars have YAML 1.2 core schema types. `on`, `off`, `yes` and `no` are
strings. Numbers are never converted, so `1.50`, `03` and integers of any length
keep their digits. Keys are read as text, and two keys with the same text are
duplicates even when one is quoted.

## Writing

`replace_text` and `replace_plain` change only the bytes of one scalar. Comments,
order and layout stay, except that a comment on a replaced literal header is
dropped. An absent value after `key:` or `-` can be replaced too.

`encode` writes block style, two spaces per level and a final line feed. Strings
and string keys are double quoted, so a YAML 1.1 reader also sees `"on"` as text.
Nulls, booleans and numbers keep their source text; an absent value becomes
`null`. Comments are dropped. Encoding the result again gives the same bytes.

## Faults

| Code | Meaning |
| --- | --- |
| 1 | Malformed UTF-8, a byte order mark, a control character, U+2028 or U+2029, or a carriage return without a line feed |
| 2 | A limit is exceeded, or a requested limit is above its ceiling |
| 3 | Malformed syntax or indentation, including tabs as indentation; `replace_plain` with text that is not a null, boolean or number |
| 4 | YAML outside this subset: folded blocks, indentation digits, scalars or flow sequences over several lines, nested flow collections, filled flow mappings, `? ` keys, directives, `...`, a second document, and the escapes `\N \_ \L \P` |
| 5 | Tag, anchor, alias or merge key |
| 6 | Duplicate key; the offset is that of the later key |
| 8 | No such node, or a document of another length (`Content` only) |

Limits and characters are checked over the whole document first. After that the
first fault from top to bottom is reported, at the start of the refused token.

## Limits

| Subject | Ceiling |
| --- | --- |
| Document (`bytes`) and each written result | 65,536 bytes |
| Nested mappings and sequences (`depth`) | 32 |
| Mappings, sequences and scalars (`nodes`) | 2,048 |
| Entries of one mapping | 512 |
| Keys with one 24-bit fingerprint in a mapping | 8, with exact decoded-text comparison |
| Decoded key | 170 bytes |

The first three can be lowered per call. Aliases are refused, so nothing is
expanded, and decoded text is never longer than its source.

## Restrictions

- There is no builder. Assemble a new document as text, then `parse` it and
  `encode` or replace values.
- A replaced value must itself pass the character check of fault 1.
- Replacing a whole mapping or sequence, adding or removing entries, and decoding
  numbers to machine types are outside this package.
- The caller keeps the document and the tree together. Another document of the
  same length is not detected; it gives wrong answers or a checked failure.
- `parse` and each `Content` function allocate, so they cannot be called in a
  `while` loop (`SPX-T267`). One path admits 2,097,152 bytes; `parse` is charged
  61,470 and a `Content` up to 65,537.
- The interpreter's default budget of 1,000,000 steps suits short documents.
  Raise `--max-steps` for larger ones.
