# Thera follow-up with the installed compiler

Status: Comparative review.

Audience: compiler and agent tooling contributors.

The [first comparison](THERA-REVIEW.md) found three obstacles for agents.
Creating a file with persistent IDs took extra text, library names were
hard to guess and one checked example could not run in the interpreter.
This pass tested the compiler CLI directly. See the [reproduction
instructions](../benchmarks/cross-language-v1/thera/INSTALLED.md) for all
four sets of observations and their offline checks.

## What it costs to create six programs

Each column counts one complete set of the six [integer
programs](../benchmarks/cross-language-v1/thera/cases). Changing one
literal in each produced six different answers at the same token totals.
Count each file separately, including the final LF.

| Text sent or received | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Canonical Thera source | 1,089 | 366 | 366 |
| Canonical SEMAPRAX source, also the CLI reply | 1,089 | 430 | 430 |
| SEMAPRAX draft keeping function layout | 855 | 354 | 354 |
| Same draft plus creation command | 1,065 | 414 | 414 |
| Compact Thera source | 866 | 288 | 288 |
| Compact SEMAPRAX draft | 636 | 277 | 280 |
| Compact draft plus creation command | 846 | 337 | 340 |

The [installed route](EDITOR-CREATE-V1.md) replaces the module and ID
lines with one header. It checks the expanded program, formats it,
checks the emitted bytes and verifies the ordered IDs and formatting
again. Both draft forms regenerated all twelve targets byte for byte.
Use this route only for fresh standalone programs. Reusing an old
prefix on a rename can break identity outside the file. The compiler
cannot inspect a project on this stdin route.

The [whitespace control](../benchmarks/cross-language-v1/thera/compact.py)
removed blank lines and redundant horizontal spaces in both languages.
It preserved nonempty line boundaries. The upstream [formatter](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/fmt.thera#L17-L29)
retains some line breaks. Each compact Thera input ran with the expected
answer and formatted back to its original bytes. This rewrite is specific
to the pinned fixtures. It does not handle arbitrary strings and comments.

On `o200k_base` the compact draft saves 150 tokens relative to canonical
SEMAPRAX and eight relative to compact Thera. Each literal
`semaprax editor-buffer create 4096` command and LF costs ten tokens.
Counting all six commands leaves a 90-token saving against writing our
canonical files and a **52-token disadvantage** against compact Thera
source. A client reading every reply also pays for 430 tokens of generated
source. These counts omit shell framing, model tool schemas and the cost
of writing files in either language. An editor that supplies the command
can avoid making the model generate it. For a client that must echo all
canonical output into context, writing the code directly can cost less.

Thera's [own pilot](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/docs/agent-productivity-results.md#L1-L40)
measured agents on six task clusters. It reported high completion with
higher generated-token effort than Python and Go in the tested configurations.
Its [harness lives separately](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/docs/agent-productivity-study.md).
Our integer fixtures test spelling, formatting and execution. They cannot
predict how often a model repairs a program, its bill or its success rate.
No paid model or speed trial was run here.

## Finding an API and correcting a call

Thera's [workspace symbol search](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/workspace_symbols.thera#L13-L32)
matches part of a declaration name and returns a source location.
Its [code actions](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/code_action.thera#L1-L42) share
transformations with lint. The [checker](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/checker/checker.thera#L4190-L4207)
already teaches the qualified spelling of a bare enum variant. The
[editor issue](https://github.com/thera-lang/thera/issues/192) illustrates
why a helpful message in one client does not establish parity across clients.

The [SDK guide request](https://github.com/thera-lang/thera/issues/130)
and [membership example](https://github.com/thera-lang/thera/issues/210)
suggest a different starting point for an agent without an open workspace.
The compiler now searches its embedded catalog by complete terms and a
small documented alias list. The [installed results](../benchmarks/cross-language-v1/thera/installed.json)
give these `o200k_base` counts for the first page.

| Query | Request | Reply | Result |
| --- | ---: | ---: | --- |
| `strings+has` | 13 | 13 | `std.text.contains` |
| `file+read` | 12 | 13 | `std.fs.read` |
| `vector+push` | 13 | 14 | `std.collections.vec.push` |
| `get` | 10 | 24 | Two exact names before `get_or` |
| `json+decoded_token_eq` | 15 | 27 | Both decoder and query owners |
| `Map.has` | 12 | 9 | Empty, no invented API |

For `strings+has` the exact follow-up costs another nine request and
38 reply tokens. Going straight to the known ID costs 47 tokens. Discovering
it first costs 73. The [CLI tests](../tests/cli_help_surface_v1.rs)
traversed all 886 identities once under the 1,024-byte page cap. A page
uses a lexical budget as well. Lexical units are distinct from BPE tokens.
The [selection contract](CLI-HELP-V7.md) defines offsets, ranking and
qualified-name refusals. Selecting a result confers no file or process access.

Thera issues [85](https://github.com/thera-lang/thera/issues/85) and
[86](https://github.com/thera-lang/thera/issues/86) describe missing-name
recovery and owner ambiguity. Our [diagnostic probes](../scripts/surface_audit/COMPILER_HINTS.md)
exercised four `SPX-T203` failures. Each check command cost ten tokens,
with source and JSON counted separately.

| Call | Source | JSON reply | What the agent learns |
| --- | ---: | ---: | --- |
| `canonicaliz` | 20 | 80 | One nearest library name and exact help command |
| `index_of` | 20 | 96 | Byte and environment operations have different owners |
| `read_u16_xe` | 23 | 97 | No guess between little and big endian |
| `canonicaliz` beside local `canonicalizz` | 37 | 56 | The local suggestion wins and the repaired file passes |

A single matching project declaration supplies its import. For multiple
matches, the manifest scan offers up to four sorted owner and ID pairs
in place of speculative advice. A unique exact catalog route retains its
previous precedence when project providers tie. The scan is bounded,
and name matches alone do not prove type or effect compatibility.

## Execution and evidence

The [paired replay](../benchmarks/cross-language-v1/thera/integrated.json)
used [Thera f2e29db](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/README.md), the same self-compiled frontend
and Rust 1.98 runtime build as before, and a fresh unoptimized SEMAPRAX
CLI on Darwin arm64. Thera pins Rust 1.100. All twelve paired outcomes
matched. Eight additional SEMAPRAX probes covered field and argument
order, failure selection and lazy booleans. Each of the twenty SEMAPRAX
programs agreed with its expected outcome on the interpreter, native C
and Wasm. Thera's upstream named-argument regression still printed `x`
then `y` where its fixture expects the reverse. Its empty test file
reported zero tests and exited successfully. See the [original experiment](THERA-REVIEW.md)
for differences in language semantics and the limits of those comparisons.

The [guide example](../scripts/guide_examples/ORACLE.md) exposed two
independent `SPX-F102` refusals. First the interpreter rejected a Copy
record update. Then it rejected a scalar read from a temporary class
returned by a method. The [new admission rules](INTERPRETER-V1.md)
check declaration identity, layout and ownership before evaluation.
The class exception applies only to scalar reads. Collection admission
and owned transfers retain their existing restrictions. The example
now returns 30 from area 20, counter 2 and two additional values of 4.
All eleven selected [guide results](../benchmarks/cross-language-v1/thera/guide.json)
replayed. The [parity tests](../tests/interpreter_v1/copy_records.rs)
also check the old value after an update, replacement order and competing
failure statuses. Finite execution checks leave production machine-code
correctness unproved.

## Work tracked on SEMAPRAX

- Interpreter admission, parity, guide execution and class projections —
  [#1834](https://github.com/wavect/semaprax/issues/1834), [#1835](https://github.com/wavect/semaprax/issues/1835), [#1836](https://github.com/wavect/semaprax/issues/1836), [#1848](https://github.com/wavect/semaprax/issues/1848).
- Catalog owners, project owners and unique spelling repairs —
  [#1837](https://github.com/wavect/semaprax/issues/1837), [#1838](https://github.com/wavect/semaprax/issues/1838), [#1839](https://github.com/wavect/semaprax/issues/1839).
- Intent search, bounded pages and API documentation —
  [#1840](https://github.com/wavect/semaprax/issues/1840), [#1841](https://github.com/wavect/semaprax/issues/1841), [#1842](https://github.com/wavect/semaprax/issues/1842).
- Stdin creation, invalid input handling and measured creation costs —
  [#1843](https://github.com/wavect/semaprax/issues/1843), [#1844](https://github.com/wavect/semaprax/issues/1844), [#1845](https://github.com/wavect/semaprax/issues/1845).
- Discovery costs, paired replay and whitespace controls —
  [#1846](https://github.com/wavect/semaprax/issues/1846), [#1847](https://github.com/wavect/semaprax/issues/1847), [#1849](https://github.com/wavect/semaprax/issues/1849).
- Preserve the native diagnostic inventory under the file-size limit —
  [#1850](https://github.com/wavect/semaprax/issues/1850).
