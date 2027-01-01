# Documentation Projection v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

Audience: SEMAPRAX users, coding agents, documentation tooling authors, and
compiler contributors.

## Purpose

Handwritten documentation can drift from the compiler. `semaprax doc` renders
one module's documentation from its checked program. It uses the same graph
revision, declaration identities, signatures, ownership modes, effects and
contracts as `semaprax graph`. Readers, agents and editors can match the page
to that exact semantic graph; a gate can check that both name the same
declarations.

This is the first step of one larger rule: compiler-bundled agent material and
human documentation are generated from the same versioned semantic graph as
the installed binary.

## Command

```sh
semaprax doc <file> [--json]
```

- `<file>` is one `.spx` source file. It is parsed with its comments, then
  verified exactly as `check` verifies it. An unreadable file reports
  `SPX-I001`; parse and verification errors print the ordinary diagnostics and
  exit with status one, and nothing is written to stdout.
- Without `--json`, stdout receives the Markdown projection.
- With `--json`, stdout receives one `semaprax.doc.v1` document on one line.
- The full projection accepts exactly one file and at most one `--json`.
  The Project route additionally accepts one `--module` operand. The bounded
  queries below have their own grammar. Malformed invocations exit with status two.

The command reads a source file and writes stdout. It creates no files,
uses the input authority of its selected source or Project route. If output is redirected,
publication is the caller's action.

## Compare two standalone interfaces

```sh
semaprax doc --diff before.spx after.spx --max-bytes 65536
```

This command checks both standalone modules and prints one
`semaprax.interface-diff.v1` JSON line. No ID list or third-party
interpreter is required. Use the returned `before_digest` as
`--expect-before sha256:…` on a later comparison to reject a stale baseline.
Each digest covers the exact source bytes, including whitespace. The
compiler checks the file identities and bytes again before returning the
report. These checks detect observed changes. They cannot exclude a
change that was completely undone between reads.

The interface consists of the module name, permits and declarations
bearing an explicit `@id`. Functions include ordered parameters, ownership,
generic parameters, return type, effects and contracts. Records and variants
include ordered members and payloads. Revision-scoped declarations do
not become exports. An ordinary body edit or a comment can change a source
digest while leaving the declared interface unchanged.

Read `verdict` before using `changes`. The most severe finding wins.

| Verdict | Meaning |
| --- | --- |
| `breaking` | A declaration disappeared, a name or shape changed, or a permit or effect was added. A new variant case can break an exhaustive match. |
| `review` | Contracts, invariants, effect order or removals need review. The command does not decide logical implication. |
| `additive` | Only new declaration identities appeared. |
| `unchanged` | The compared declarations and module facts are the same. |
| `unavailable` | One side could not be read, checked or represented, or an input changed. Inspect `side` and `reason`. |

`before` and `after` summarize module names, permits and counts. Module
changes have top-level reasons. Each changed ID has a row in ID order with
its reasons, verdict and both interface descriptions. A missing declaration
is null. These findings do not grant publication authority or establish
consumer compatibility, binary compatibility or behavioral equivalence.

The supported standalone profile covers functions, records, variants,
resources, explicit host interfaces, protocols and explicit protocol
implementations. Host imports are also compared by persistent ID: their
parameter ownership, result, failure domain, transfer, effects and source
binding are boundary facts. Resource finalizers and ordered protocol methods
and bindings are compared structurally. A change does not establish semantic
or ABI compatibility. Index-selected Rust imports require prepared evidence and
remain unavailable on this standalone route. Imported modules, agents,
persistent classes, laws, resumable or session functions and quantified
function contracts remain unavailable. Each source
is limited to 1 MiB. A completed comparison exits zero even for breaking
changes. Unavailability exits one. Invalid arguments or a report above
the byte budget exit two with empty stdout. The budget counts the final
newline and defaults to 65,536 bytes, with a maximum of 1 MiB.

## Retained Project projection (SG-24)

The additive route is `semaprax doc <project> [--module <source-path>] [--json]`.
A Project input is its `semaprax.toml` or directory; `--module` selects an exact
manifest-declared source path such as `src/core.spx`. Library and importing
modules are admitted through the ordinary authenticated Project resolver and
verifier, without standalone execution or synthetic entry points. The final
held-input recheck runs before stdout receives the rendered result.

Markdown names the Project revision, graph digest, source paths/digests,
declaration identities, signatures, comments and resolved imports with module
links. JSON uses the additive `semaprax.project-doc.v1` envelope: `project`,
`project_revision`, `workspace_revision`, `graph_digest`, `entry_module`,
`test_module`, `selected_path`, `modules`, and `relationships`. Each selected
module contains `path`, `source_revision`, `source_digest` and an unchanged
`semaprax.doc.v1` `document`. Relationships always include the complete retained
graph's modules, declaration inventory and edges, including when selecting one
module. The outer source revision binds the retained canonical source including
comments; the nested document revision preserves its standalone AST identity.

VS Code resolves the active file's owning Project using the same saved-source
routing as diagnostics, passes its manifest and relative `--module` path, and
requires a saved buffer. The actual Extension Host integration witness is in
`editors/vscode/test/extension-host/index.js`, focused through
`scripts/test-project-doc-editor.py --compiler <binary> --vscode-app <app>`;
the CLI revision/import/selection
regressions are in `tests/projections/doc_projection.rs`. Standalone schema and
renderings remain compatible. This route creates no workspace generation and
provides no publication authority.

## Budgeted overview

```sh
semaprax doc examples/calculator-project --max-bytes 4096
```

This is the first call for an unfamiliar project. It prints plain text: the
project name and revision, then each module with its path, and one line per
declaration with its identity, canonical header, members and effects. Contracts
follow on their own lines. `(entry)` and `(tests)` mark the two module roles.
A single source file and `--module <source-path>` work too.

`--max-bytes N` is an integer from 1 through 1048576 and covers all of stdout.
If the complete overview does not fit, detail is dropped for the whole
overview, one class at a time, in this order:

1. descriptions (leading comments)
2. contracts (`requires`, `ensures`, record invariants)
3. members (fields, cases, imports, protocol methods)
4. effects (`uses` and `permits`)
5. signatures; kind and name remain
6. declarations; a count per module remains

The last line then names the dropped classes and the budget the complete
overview needs. If the module list alone does not fit, the command prints
nothing to stdout and reports `SPX-V213` with the smallest working budget.
Equal inputs and budgets give equal bytes. The overview is text only; `--json`
with `--max-bytes` and no query is refused. Native law sources appear as
`laws <path>` lines.

## Contracts view

```sh
semaprax doc <file|project> --contracts [--module <source-path>] [--json]
```

For a reader who reviews what a module promises. It prints, for each
declaration with a declared `@id` in source order, the kind and name, the
description, the canonical header, the identity and the `requires`, `ensures`
and invariants. It prints no body, member list or relationship. A function or
method without `requires` and `ensures` is marked `Contracts: none`, and the
head of each module counts them.

With `--json` one module is a `semaprax.doc-contracts.v1` document on one line:
`module`, `revision` and `declarations`, each with `id`, `kind`, `name`,
`description`, `signature`, `requires`, `ensures` and `invariants`. A Project
is a `semaprax.project-doc-contracts.v1` document with `project`,
`project_revision`, `selected_path` and `modules`, each a `path` and its
`document`. Equal inputs give equal bytes. `--contracts` refuses `--id`,
`--links` and `--max-bytes` with status two.

## Exact lookup and checked references

```sh
semaprax doc examples/effects.spx --id clock.logical_tick
semaprax doc examples/calculator-project --id calculator.add --module src/core.spx
semaprax doc examples/calculator-project --links --max-bytes 8192
```

Choose exactly one of `--id <persistent-id>` and `--links`. Both print one
complete JSON line. An explicit `--json` is optional. They accept
`--max-bytes N`, a decimal integer from 1 through 1048576. The default 4096
bytes include final LF. Without a query, `--max-bytes` selects the
[overview](#budgeted-overview). Each option can appear once.

`--id` returns `semaprax.doc-lookup.v1` for one exact, explicit identity.
The `declaration` contains its module, path, ID, persistence, kind, name,
enclosing declaration ID if present, signature, attached description lines
and source location. Locations use one-based line and column and zero-based
half-open byte offsets for the declaration name or item. A member uses its
own source text and leading comments. A method carries its class owner.
A display name or an automatic identity cannot select a declaration.

`--links` checks literal `[spx:ID]` markers in attached declaration and
member descriptions, including multiple markers on one line. The first
closing bracket ends a marker. An empty ID, a control character, an embedded
opening bracket or a missing terminator yields `malformed`.

The scanner skips markers in inline code delimited by equal-length runs of
backticks. An unmatched run hides the remainder of that line. A leading run
of at least three backticks or tildes after whitespace opens a fenced example.
Only a run of the same character at least as long, alone on a line apart from
whitespace, closes the fence. An unclosed fence ends with the description.
An odd number of backslashes before the opening bracket escapes it. A closing
bracket immediately followed by `(` marks a Markdown link label and suppresses
that reference. These rules cover a limited Markdown subset. The scanner
follows no URLs and opens no paths from comments. File headers, trailing
comments and function bodies are outside the description inventory.
When a comment follows another declaration, leave a blank line between
that declaration and the comment. The [canonical placement rules](CANONICAL-COMMENTS-V1.md)
treat an immediately following comment as trailing the previous item.

The `semaprax.doc-links.v1` report carries `valid` and an ordered `links`
array. Each row gives the source item's identity and location, the literal
`reference`, and the one-based `description_line` and UTF-8 `byte_column`
of the opening bracket within the description after stripping the comment
prefix and one optional space. A `resolved` link includes the target identity,
owner, source path and location. The other statuses are `unresolved`,
`automatic`, `ambiguous` and `malformed`, with a null target. A duplicate
identity rejected by verification prevents any report.

Standalone queries bind the input path, exact source digest and document
revision. Project queries bind the project and workspace revisions, graph
digest and selected path. They reuse the authenticated Project checks above.
An optional Project `--module` restricts the requested declaration or
sources of links. Targets can still resolve across the complete documented
Project inventory. The lookup also carries the owning source digest and
source revision, which account for changes to comments.

Exit 0 means the lookup succeeded or all links resolved. Broken links return
the complete report with `valid: false` and exit 1. A failed source check,
missing or ambiguous lookup, input drift, invalid module selection or
insufficient byte budget exits 1 with empty stdout. The
[projection tests](../tests/projections/doc_projection.rs) exercise both
routes, including exact byte boundaries and corrected source bindings.

## The model

Both renderings are functions of one model, built by `semaprax::doc::document`:

- `module`, `permits`, and the module's `use` lines;
- `revision`, the value of `semaprax::graph::revision` for the program, which
  is the revision `graph` prints for the same file;
- one entry per declaration in canonical order: types (records, variants,
  classes, resources), class methods, interfaces, protocols, session
  protocols, implementations, then functions.

Every entry carries its kind, stable identity, display name, whether the
identity is persistent (written with `@id`) or automatic and revision-scoped,
its description, its signature, its facts, and its members.

- The description is the declaration's leading `//` comments, one line each,
  as [Canonical Comments v1](CANONICAL-COMMENTS-V1.md) places them, without
  the comment marker and one leading space.
- The signature is the declaration header in canonical source syntax with
  bodies omitted: the `@id` line when explicit, the lines of a test's
  [declared inputs](PROJECT-TEST-CASES-V1.md#declared-inputs), the `fn`, `record`, `variant`,
  `class`, `resource`, `interface`, `protocol`, `session protocol`, or `impl`
  header, `uses`, `requires`, and `ensures` lines, fields, cases, lifecycles,
  imports, and method headers. A `session protocol`'s signature is its full
  canonical body (states, initial, terminals with cleanup, and every
  transition), since its transitions carry no persistent identity of their
  own and so are never members.
- Facts are labelled lists: `Type parameters`, `Parameters` (canonical
  `name: mode Type` text, so ownership modes are visible), `Returns`,
  `Effects`, `Test inputs` (a test's `@given_…` and `@expect_…` attributes in
  source order), `Requires`, `Ensures`, `Invariants` (a record's `requires`
  clauses), `Extends`, `Methods`, `Owner`, `Permits`,
  `Protocol`, `Receiver`, and, for a `session_protocol` entry only, `States`,
  `Initial`, `Terminals`, and `Authority` (always `none`; see
  [Session/protocol types v1](SESSION-PROTOCOL-TYPES-V1.md)). A fact with no
  values is omitted, except `Returns`.
- Members are the identified parts of a declaration: fields, cases, case
  fields, drop lifecycles, imports, protocol methods, and implementation
  bindings, each with its identity, persistence, and canonical text.

## Markdown rendering

The Markdown page starts with `` # Module `<module>` ``, a fixed three-line
paragraph naming the source of the facts, then bullets for the graph revision,
permits, and `use` lines. Entries are grouped under `## Records`, `## Variants`,
`## Classes`, `## Methods`, `## Resources`, `## Interfaces`, `## Protocols`,
`## Session protocols`, `## Implementations`, and `## Functions`, in that
order, omitting empty groups.
Each entry is `` ### `<name>` ``, the description lines, the signature in a
`spx` fenced block, an `Identity` bullet, one bullet per fact, and one bullet
per member kind with the members nested under it, each followed by its
identity.

The [fourth review](RATTLE-FOURTH-REVIEW.md) records the branch checks for unusual delimiters.

For generated inline code, use one more backtick than the longest run in
the displayed value, with a minimum of one. Pad both sides inside the span
if the content starts or ends with a backtick or both ends are spaces and
the content contains a non-space. This preserves significant boundary
characters under CommonMark trimming. Display controls and directional
formatting marks as visible escapes. Identity spans double literal
backslashes before escaping controls. Project imports use the same rules.

The signature fence has at least three backticks and exceeds the longest
backtick run in the signature. The signature itself is unchanged. Authored
description lines remain Markdown and may contain markup. Consumers that
render untrusted prose still need a safe Markdown renderer. The JSON model
retains the original identities, fact values and signature strings.

## JSON rendering

```json
{"schema":"semaprax.doc.v1","module":"...","revision":"sha256:...","permits":[...],
 "uses":[{"kind":"function","id":"...","module":"...","alias":"..."}],
 "declarations":[{"kind":"function","id":"...","name":"...","persistent":true,
   "description":["..."],"signature":"...","location":{"line":6,"column":4,"start":78,"end":90},
   "facts":[{"label":"Returns","values":["i64"]}],
   "members":[{"kind":"field","id":"...","name":"...","persistent":true,"text":"x: i64",
     "location":{"line":8,"column":5,"start":120,"end":121}}]}]}
```

`location` is where the declaration or member is written: the one-based line
and column and the byte offsets of its name token (of the whole item for an
implementation, binding, or drop lifecycle), exactly as diagnostics report
locations, so an editor can move to a declaration by stable identity. The
Markdown page does not print locations.

Key order is fixed, strings are escaped with the compiler's own JSON quoting,
and the document ends with one newline. It is the same model as the Markdown
page, so a tool that consumes the JSON and a person who reads the page see the
same declarations.

## Determinism and binding

The renderings are deterministic functions of the canonical program and its
comments. Formatting-only changes to the source do not change the revision,
the identities, or the facts; only the descriptions can change when comments
change. Bodies are not read, so a body edit that preserves the canonical
declaration header leaves the entry unchanged except for the revision bullet.

## Executable gate

`tests/projections/doc_projection.rs` in the `projections` harness:

- pins the exact Markdown bytes for `examples/effects.spx` and proves the CLI
  prints the library's bytes on stdout with status zero and empty stderr;
- proves the JSON rendering is one line, parses, names the graph revision, and
  lists the same declarations, signatures, and member counts as the model,
  through both argument orders;
- proves leading comments become descriptions for a class, a method, and a
  function;
- for every `examples/*.spx`, proves that every documented identity of a
  graph-carried kind (functions and methods, records and fields, variants and
  cases and case fields, classes, resources and drops, interfaces and imports)
  is a node of `semaprax graph` with the same kind and persistence, that every
  explicit declaration of those kinds in the graph is documented, and that
  the module, permits, and revision agree;
- proves invalid source, a missing file, and every malformed grammar fail
  closed with no stdout.

Protocols and implementations are documented from source but are not compared
with the program graph's `nodes`, because that graph stays protocol-free
([Static Protocol Conformance v1](STATIC-PROTOCOL-CONFORMANCE-V1.md)). A
declared `session protocol` is documented the same uncompared way; it does
gain a graph fact, but as the per-source graph's own trailing
`session_protocols` section (`semaprax.graph.v48`) and the Workspace Semantic
Graph's equivalent (`semaprax.workspace-semantic-graph.v2`), never as a
`nodes` entry -- see
[Session/protocol types v1](SESSION-PROTOCOL-TYPES-V1.md).

## Bundled catalog

The standard-library catalog that `semaprax help library` prints and
`std/catalog.json` carries for tools is rendered from this model by
`tests/project.rs::standard_library`: each declaration's head is the entry's
signature without its `@id` line, cross-checked against the source text, and
each declaration's description is the entry's leading comments. The language
shapes catalog that `semaprax help shapes` prints is rendered the same way by
`tests/projections.rs::shapes_catalog` from every committed example, with an
ordered `docs/LANGUAGE-SHAPES-CATALOG.json` companion for exact kind,
stable-ID, and source-disambiguated lookups. The
bundled agent material therefore derives from the same facts as `doc` and
`graph`; only the hand-written rules of the agent quick reference remain
prose, and its code blocks are compiler-checked.
`semaprax help library <module|name|stable-id>` derives its compact exact
dependency/profile/head response from that JSON rather than maintaining a
second library index.
`semaprax help shapes <kind|stable-id|path#stable-id>` likewise derives its
bounded canonical exemplar or exact match from the generated shapes companion.
The diagnostic-index table in the compiler-checked agent quick reference is
the source for `docs/AGENT-DIAGNOSTIC-HELP.json`.
`tests/documentation.rs::agent_quick_reference` renders and pins that ordered
`semaprax.agent-diagnostic-help.v1` companion and proves every marked failing
example has a table row. `semaprax help diagnostic <SPX-code|codes>` derives
its closed inventory and compact exact corrections from that companion rather
than duplicating the hand-written fixes in the CLI.

## Non-claims

`doc` documents one file. It does not resolve a project manifest, follow `use`
lines into other modules, render bodies, execute anything, publish files, or
generate agent skills. It does not replace `graph` or `context` as the exact
machine authority; the JSON projection is a documentation surface whose
identities and revision are proven to agree with the graph.
