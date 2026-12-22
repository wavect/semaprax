# Independent graph batch v1

Status: Command reference.

Audience: SEMAPRAX developers and agent tooling authors.

`semaprax graph --batch-json` reads a single JSON array of 1–16 UTF-8
standalone source strings from standard input. Each source goes through
the ordinary parser, verification and semantic graph serializer with the
logical filename `snapshot.spx`. Each has its own declarations and
diagnostics. Sources cannot name files or resolve other entries as projects.
No source, artifact or cached result is written.

The LF-terminated JSON object has schema `semaprax.graph-batch.v1`,
`request` and `items`. The request digest covers the exact input bytes,
including optional whitespace. Each item contains its zero-based `index`,
`source` digest of decoded UTF-8 bytes and `graph` as a JSON string containing
the exact successful `semaprax graph snapshot.spx` output, including its
final LF. Digests are lowercase SHA-256 with prefix `sha256:`. Repeated inputs
produce separate items in request order. The framing preserves graph bytes
without parsing and serializing the inner graph again.

| Limit | Inclusive bound |
| --- | ---: |
| Entire request including JSON and whitespace | 10 MiB |
| Decoded source | 1 MiB |
| Combined decoded sources | 8 MiB |
| One ordinary graph with LF | 16 MiB |
| Entire encoded response with LF | 32 MiB |

The envelope is validated before compilation. A source error exits 1 with
the ordinary diagnostic on stderr. Malformed input, invalid options and
limit or transport failures exit 2. Success exits 0. No response bytes are
written until every graph and the entire escaped response fit. A failing
transport can leave a partial stream. Reject incomplete replies. These are
wire bounds. Compiler heap use and processing time depend on each source.

The [projection tests](../tests/projections/graph_batch.rs) check byte equality
against ordinary graphs, repeated sources, Unicode, late errors and input
limits. The optional [alternative review](../scripts/graph_review/BATCH.md)
checks the compiler and envelope before using grouped graphs. Independent
receipt replay continues to use the ordinary graph command.
