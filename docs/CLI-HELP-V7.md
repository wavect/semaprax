# CLI Help v7 — Find a library API by intent

Status: Command reference.

Audience: SEMAPRAX developers and agent tooling authors.

Run `semaprax help library find` for the installed guide. The search uses
the [standard library catalog](../std/catalog.json) embedded in that
compiler. It needs no checkout, project, workspace index or network.
It returns short lists of stable declaration IDs. Use an exact lookup
after selecting an ID to see the signature, dependency and profile.

```sh
semaprax help library find:strings+has:0
semaprax help library std.text.contains
```

The first command returns

```text
matches 1 start 0
std.text.contains
complete
```

To look up a unique match in one command, run
`semaprax help library pick:strings+has`. This prints the exact same
card as `semaprax help library std.text.contains`. The shortcut searches
the entire catalog and returns a card only when exactly one declaration
matches and its complete card, including usage guidance, fits both page
limits. Otherwise it prints the same first page as `find:<words>:0`.
Follow any `next` command as usual. For a single oversized match, use
its exact ID to request the full card.

V7 reserves the previously unmatched selectors `find`, `find:…` and `pick:…`.
Other queries retain the [exact lookup contract](CLI-HELP-V4.md) and
the [authoring guidance](CLI-HELP-V6.md) remains available. Bare
`help library` lists modules, `help library <module|name|stable-id>`
performs exact lookup and `help library all` prints the full catalog.
Use `help language find:<word>:<offset>` when a case-sensitive substring
in a signature may be useful. For additional target, profile and effect
filters in a checkout, see the [catalog search helper](../scripts/surface_audit/LIBRARY_SEARCH.md).

## Examples

| Selector after `help library` | What to expect in this catalog |
| --- | --- |
| `find:vector+push:0` | `std.collections.vec.push` |
| `find:file+read:0` | `std.fs.read` |
| `find:json+decoded_token_eq:0` | Both the decoder and query declarations |
| `find:get:0` | Both exact names, then `std.bytes.get_or` |
| `find:Map.has:0` | Zero matches |
| `find:std:0` | First page of all declarations |

The names come from this compiler's catalog. An alias only helps find
a declaration. It creates no alternate spelling in source and grants no
capability or profile admission. Zero matches means the search found
no catalog entry under these rules. Other language features or differently
named APIs may still solve the task.

## Matching and ranking

Supply `find:<words>:<offset>` or `pick:<words>` without an offset.
Use 1 to 64 ASCII bytes
for the query, with nonempty alphanumeric words joined by any of
`+`, `.`, `_` or `-`. A query beginning with `std.` in any ASCII case
reserves the entire query for case-sensitive exact ID or module lookup.
A missing qualified ID never falls back to word matching.

For other queries, split the module name, declaration ID and declaration
name the same way. Fold ASCII case, then require a match for every
distinct query word. Word order and repetitions do not change which
declarations qualify. Only whole words match. The following aliases
also count in the indicated direction.

| Query word | Additional acceptable words |
| --- | --- |
| str, string | text |
| strings | text, string |
| has, membership, substring | contains |
| buffers | bytes |
| vector, list | vec |
| file, files, filesystem | fs |
| environment | env |

Rank case-sensitive exact name matches first. Within each group, prefer
fewer distinct query words requiring an alias. Break ties in ascending
stable ID order. Keep all matching declarations, including collisions.
For example, both `std.collections.vec.get` and `std.mem.box.get` have
the exact name `get`.

## Paging and refusals

The offset is a zero-based canonical unsigned decimal index. Start at
`0`. Each page begins with `matches <total> start <offset>`, followed by
one complete ID per line. A `next semaprax help library find:…` footer
gives the next command. The final page ends with `complete`. That marker
means there are no later matches. Starting at a nonzero offset omits
earlier results. Continue with the same compiler and selector to keep
ranking stable. Offsets carry no version or authority.

The search caps each page at 1,024 UTF-8 bytes and 192 SEMAPRAX
[lexical units](../src/agent_economics.rs), including the header,
continuation and final newline. The lexical count is a local measure.
Model-specific tokenizers may give different counts.

An empty result at offset zero is successful and explicitly reports
zero matches. Invalid syntax, an offset outside the matching inventory
or a row exceeding the page budget returns exit 2 with a diagnostic on
stderr and no partial page. The focused [CLI integration tests](../tests/cli_help_surface_v1.rs)
use the `library_find_` filter. They traverse all pages and compare the
result with the embedded catalog independently of the ranking code.
