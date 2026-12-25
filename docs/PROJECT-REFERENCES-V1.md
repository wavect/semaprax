# Project References v1

Status: Project tooling reference.

Audience: compiler and project tooling developers.

Use this query to locate a function, a record, a variant, a case or a field in
a saved Project, including the
precise import aliases used by callers. For example, compare the entry
module and the test module that both import `calculator.add`.

```sh
semaprax query examples/calculator-project references --id calculator.add
semaprax query examples/calculator-project references --at src/app.spx 43 --max-bytes 1024
```

The general form is

```text
semaprax query <project> references (--id <stable-id> | --at <source-path> <byte-offset>) [--max-bytes N] [--after <cursor>] [--json]
```

Select a Project directory or its `semaprax.toml`. Each option can appear
once. The query always returns JSON. An explicit `--json` is optional.

* `--id` takes the entire persistent identity. An alias, a prefix
  or a display name does not select a declaration by spelling.
* `--at` accepts an exact manifest source path and a zero-based UTF-8 byte
  offset. The byte must begin a scalar inside an indexed token. The closing
  boundary is excluded. No selector is opened as a separate path. A local
  binding, prose comment, unrelated string, end of file or interior byte of
  a multibyte character yields no report.
* `--max-bytes` is a decimal integer from 1 to 1048576, defaulting to 4096.
  The budget includes the final LF.

## Interpreting a page

A `semaprax.project-references.v1` line carries the resolved `target`,
`project_revision`, `graph_digest`, zero-based `offset`, full `total`,
`sites` and `next`. Sites are ordered by source path then byte offset.
Each site includes its manifest `path`, [domain-separated source digest](PROJECT-REVISION-STORE-V1.md) (`source_digest`), exact
source `text`, half-open UTF-8 byte range `start` through `end`, and the
compiler's one-based `line` and `column`.

| Site kind | Selected token |
| --- | --- |
| `declaration_id` | Quoted ID literal in the provider's `@id` |
| `declaration` | Provider's name of the function, type or member |
| `import_id` | Quoted ID literal in a function or type import |
| `alias` | Local name following `as` |
| `call` | Callee name at a checked direct call, or the method name of a method call |
| `value` | Name of a function used as a value |
| `agent_id` | Quoted ID literal of an agent operation or its wait helper |
| `law_subject` | Quoted ID literal of the function that a law contract is about |
| `use` | Name of a type or member in a signature, expression or pattern |

Call rows also carry the `caller` identity and `context` of `body`,
`requires` or `ensures`. Repeated calls and the two tokens of a declaration
or import count separately. The total counts source sites. A `use` row carries
the identity of the `owner` around it, and `shorthand` when `{ name }` stands
for both a field and a local value. The `owner` of a `law_subject` row is the
identity of the law. The `caller` of a call in an invariant clause is the record,
and its `context` is `requires`.

A null `next` marks the final page. Otherwise pass its exact value as
`--after` with the same Project and selector. The byte budget can change.
The cursor binds the schema, Project revision, graph digest, exact selector,
target and next offset. It detects drift and grants no access. Each page
reloads and rechecks the Project. Do not combine pages from different
revisions. To recover from a stale continuation, start a new query.

## Scope and refusal

This read-only projection uses the ordinary authenticated Project loader,
including its final held-input recheck before stdout. The retained per-module
HIR supplies each call target, including declarations outside the entry and
test closures. The parser and lexer supply exact source positions after
path, digest, source revision and schema checks. Import aliases must agree
with the target owner. The query has no editor overlay, rename or publication
authority. The [universal query operations](UNIVERSAL-SEMANTIC-QUERY-V1.md)
and [standalone editor profile](EDITOR-CALL-SITES-V1.md) retain their own
contracts.

The supported inventory has one retained module for each source and explicitly
identified free functions. A dependency is read only: its functions, types and
members have their declaration sites, and uses inside it are not listed. A generic function
is one target under its own identity, whatever type arguments a call has; its
instances add no sites. A class method is a target like a function. A method
call names the method that the checked receiver type selects, so a call of an
inherited method belongs to the class that declares it, and an override is a
target of its own. A call of an operation of the language, such as `len`,
is not a site either; calls in its arguments are. An invariant clause that binds names of its own, or
calls a field, and unresolved token joins refuse the inventory. The editor
report keeps to calls between free functions: a Project with methods,
invariants or law sources has none. The language server shows them. A type or member uses the occurrence proof of
[its rename](PROJECT-NOMINAL-RENAME-V1.md), so a `for own` loop, a function value and the other forms outside that proof refuse the
query instead of leaving a site out. A field name inside a literal key, as in
`"name:asc,count:desc"`, is a `use` of the field: its span covers the name only. The limits are 4096 functions, 65536 indexed sites, 256 bytes per
identity, 128 bytes per declared name and 1024 bytes per source token.
These limits apply before selecting a target.

Exit 0 returns one complete page. An invalid invocation exits 2. Source
failure, drift, an unsupported inventory, invalid target, bad continuation
or a budget too small for a complete site and envelope exits 1 with empty
stdout. The [focused tests](../tests/projections/query_projection/references.rs)
use the real calculator project and edited copies to exercise each route.
