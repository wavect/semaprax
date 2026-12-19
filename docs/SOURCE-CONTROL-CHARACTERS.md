# Reviewing invisible characters in source

Status: development source reference for the checks described below.

Audience: contributors, tool authors and reviewers.

An author can legitimately put joiners in a name inside a string, or use
direction marks in prose. These same characters can make a code review
misleading. The [source review utility](../scripts/review_source_controls.py)
reports their positions without modifying the input. It runs separately
from compilation and does not change the language's acceptance rules.

```sh
python3 scripts/review_source_controls.py example.spx --limit 8
python3 scripts/review_source_controls.py example.spx --after "$NEXT"
git show HEAD:example.spx | python3 scripts/review_source_controls.py -
```

Read one explicit file or standard input as strict UTF-8 up to 4 MiB. No
normalization, escape decoding, parsing or comment filtering occurs. The
literal ASCII characters `\u{202e}` do not count as a direction override.
The actual scalar U+202E does, even inside a comment, string or invalid
program. Output contains no filename or source excerpt. The source hash,
counts, coordinates and code points may still reveal information.

The UTF-8 JSON object has schema `semaprax.source-controls.v1`. A successful
read returns `source_sha256` over exact bytes, `total` over all findings,
`rows` in source order and `next`. The next cursor is null at the end.
Otherwise pass it unchanged to `--after`. It binds the source digest and
the number of findings already returned. A source change causes a
`stale_source` refusal. A cursor is a position, with no authority or
authentication. The default page contains up to 16 findings, configurable
from 1 through 64. Each call rescans the bounded input.

| Row field | Meaning |
| --- | --- |
| `code` | Uppercase Unicode code point, for example `U+200D` |
| `bytes` | Zero-based UTF-8 start and exclusive end |
| `scalar` | One-based compiler line and Unicode scalar column, LF line breaks |
| `utf16` | Zero-based editor line and UTF-16 code-unit column, CRLF, LF and lone CR line breaks |
| `kind` | One of the review classes below |

- `direction` covers U+061C, U+200E–200F, U+202A–202E and U+2066–2069.
- `separator` covers U+2028 and U+2029.
- `format` covers U+00AD, U+180E, U+200B–200D, U+2060–2065,
  U+206A–206F and U+FEFF.
- `control` covers U+0000–001F and U+007F–009F except tab, LF and the CR
  of a CRLF pair. A lone CR is reported.

Exit 0 means no listed findings. Exit 1 means at least one finding. Exit 2
returns the schema and a fixed `error` for invalid input, read failure,
bad arguments or a refused cursor. Inspect the intended text before editing.
Legitimate emoji and multilingual text may trigger findings. This list
does not cover all invisible characters, normalization differences, mixed
scripts, visually similar names or how a particular editor renders them.

Run `python3 -B scripts/test_review_source_controls.py` for the
[focused checks](https://github.com/wavect/semaprax/actions/runs/50540337678).
