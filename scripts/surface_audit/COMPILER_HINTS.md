# Unknown calls in the compiler

When `semaprax check` reports `SPX-T203` on a function call, read the
`help` field before editing. The same field is available with `--json`.
These hints use the catalog embedded in the compiler. They work without
the [checkout search helper](LIBRARY_SEARCH.md).

| Unresolved name | What to check |
| --- | --- |
| `index_of` | `semaprax help library index_of` lists both `std.bytes.index_of` and `std.env.index-of`. Inspect the types and effects. The environment operation requires `process.environment.read`. |
| `canonicaliz` | `semaprax help library std.int.decimal.canonicalize` shows the nearest unique library spelling when no local or intrinsic competes. |
| `read_u16_xe` | Both `read_u16_le` and `read_u16_be` are one edit away. Choose the intended byte order. |
| `csv_record_field_into` | The provider `std.data.csv.decode` uses the manifest dependency `std.data.csv`. The compiler takes both names and the dependency range from the catalog. |

## How to interpret an answer

The [verifier](../../src/source_verify/hints.rs) preserves dedicated
guidance for print, variant and foreign spellings. An exact catalog
function then takes precedence over a near local spelling. A collision
shows the count and up to four provider and stable ID pairs in sorted
order, plus the exact lookup command. This is a name lookup. It does
not infer argument compatibility or grant capabilities.

Next come existing local and intrinsic suggestions. Even a tied match
here suppresses a library guess. Only when those searches find nothing
close does the compiler consider one ASCII insertion, deletion or
substitution in a 5–64 byte unknown name. Both the nearby spelling and
its provider must be unique. Ambiguous or distant spellings retain the
ordinary declaration and import guidance.

For a failed [project check](../../src/project/source_hint.rs), the
bounded scan considers explicit IDs in listed sources outside the
calling module. A single observed owner supplies the exact import. When
several owners match, a unique exact library route still survives, as
required by the existing project diagnostic contract. Otherwise the
project choices replace generic or speculative guidance. At most four
sorted pairs are shown, each limited to 160 combined bytes. The count
includes longer declarations omitted from the display. The scan inspects
up to 512 files of at most 1 MiB each and skips unreadable or unparsable
sources. Treat the results as leads, never as a complete symbol table.

The [language regressions](../../tests/language/verifier_hints.rs)
exercise collisions, fallback and precedence. The [project regressions](../../tests/project/manifest_hints.rs)
exercise actual manifest diagnostics and the four-owner display limit.
