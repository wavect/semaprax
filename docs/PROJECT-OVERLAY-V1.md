# Check unsaved project sources

An editor can check several open buffers together against a verified project
without writing them to disk. Use a single request for changes that must land
together, such as a function signature and all of its callers.

```text
semaprax check <semaprax.toml> --overlay [--compare-cold] --json
```

Pass the manifest explicitly. Send one UTF-8 JSON object on stdin and close
the stream. The object has exactly three fields.

| Field | Value |
| --- | --- |
| `schema` | `semaprax.project-overlay.v1` |
| `base_revision` | The `revision` from `semaprax check <semaprax.toml> --json` for the on-disk project, in `sha256:` form with 64 lowercase hex digits. |
| `overlays` | An array of 1 through 16 objects, each with a unique `path` and a complete canonical `source` string. |

## Example

From the repository root, the following commands use `jq` to change one
operation in the [calculator example](../examples/calculator-project/src/core.spx)
in memory. The command checks the project and compares the candidate against
an independent cold build. It never runs the calculator or its tests.

```sh
manifest=examples/calculator-project/semaprax.toml
base=$(semaprax check "$manifest" --json | jq -er .revision) &&
  jq -n --arg base "$base" --rawfile source examples/calculator-project/src/core.spx '
  {
    schema: "semaprax.project-overlay.v1",
    base_revision: $base,
    overlays: [{
      path: "src/core.spx",
      source: ($source | sub("left [+] right"; "left - right"))
    }]
  }' | semaprax check "$manifest" --overlay --compare-cold --json
```

The expected `changed` array contains `src/core.spx`. Its direct importers
are `src/app.spx` and `src/tests.spx`. Both consumers retain unchanged source
ASTs. Compiler counters identify any actual checked-HIR reuse. A verified
result says the edited calculator meets the project admission checks.
Subtraction in place of addition illustrates why that alone cannot guarantee
the intended answer.

## Authority and bounds

The command accepts an explicit manifest path of at most 1,024 UTF-8 bytes.
The request and output each have a 1 MiB limit, including any trailing LF.
Additional fields, duplicate keys, positional arrays in place of objects,
repeated paths and malformed revisions fail before project admission.
Each selector must match an ordinary path from the manifest's `sources`
exactly. Paths are limited to 240 bytes. No request path is opened. Alternate
spellings, nonmembers, dependencies and native law modules cannot be selected.
The normal project source and profile limits still apply.

The project on disk must first pass ordinary authenticated admission. The
request must match its project revision. A fresh invocation-local
[semantic cache](PROJECT-SEMANTIC-CACHE-V1.md) is seeded from those exact
sources. The seed must reproduce the project and workspace revisions, every
source record and the complete semantic graph. Replacements enter together.
Source verification, HIR validation, cross-file checks, linking and project
profile admission still run. The ordinary project loader rechecks the held
inputs before releasing a report. A change during analysis prevents release
of the candidate identity.

These checks do not publish edits, persist the cache, execute programs,
create artifacts or read files named by the overlay. To close a buffer,
omit it from the next request. To check only on-disk sources, use ordinary
`check`. A request can include an unchanged source to measure a warm replay.

## Reading the report

The CLI emits a single `semaprax.project-overlay-report.v1` JSON object
for an admitted request. A successful report has `status` equal to
`verified` and includes these fields.

| Field | Meaning |
| --- | --- |
| `base_revision`, `revision`, `graph` | Authenticated on-disk revision, admitted candidate revision and candidate semantic graph digest. |
| `changed` | Sorted authored paths whose submitted bytes differ from the base. |
| `invalidated_sources` | Invalidation reported by the frontend cache. |
| `seed_work`, `work` | Compiler work counters for the seed and candidate passes respectively. |
| `dependencies.base`, `dependencies.candidate` | Direct and transitive importers of the changed files before and after the edit. |
| `dependencies.added`, `dependencies.removed` | Sorted `[importer_path, provider_path]` pairs gained or lost. |
| `cold` | Null by default. With `--compare-cold`, a successful comparison records `matched` and independent `work` counters. |

Dependency reporting projects `function_import` and `type_import` edges
from each retained compiler graph. Multiple imports from one provider
collapse to a single file pair. Direct importers are one hop away.
Transitive importers are at least two hops away by the shortest route.
The two lists are disjoint and exclude changed files. Importer lists
describe possible effects of an edit. They do not predict which HIR
entries a compiler can reuse, and they never skip a check.

The counters describe the individual frontend passes. Total invocation
cost also includes authenticating the on-disk project, extracting the
graph edges, final drift checks and optional cold comparison. Edited
provider spans can invalidate checked consumer presentations even when the
consumer text stays unchanged. An unchanged AST can therefore coexist with
a fresh HIR resolution.

`--compare-cold` uses a separate empty [frontend cache](PROJECT-FRONTEND-CACHE-V1.md)
without checked-HIR reuse. It compares the complete source records, workspace
and project revisions and full graph bytes. If both builds fail, the
ordered compiler diagnostics must agree exactly before truncation for
display. This compares two compiler paths sharing the same language rules.

## Failures and verification

Exit 0 means verified. Exit 1 covers compiler rejection, stale inputs,
failed parity, or a report exceeding its output bound. A `refused` report
carries a stable `reason` such as `stale_base`, `not_authored_source`,
`base_replay_mismatch` or `cold_mismatch`. A `rejected` report contains
`total` and the first 16 diagnostic summaries. Each summary has code,
severity, path, line, column, up to 512 characters of message and a
`truncated` flag. A rejected candidate can include its `base_revision`,
`changed` and cold diagnostic agreement. No unsuccessful report carries
a candidate revision. Exit 2 covers malformed arguments or requests.
Invalid requests and oversized reports emit no partial JSON.

The [CLI routing tests](../tests/cli_check_routing_v1.rs) use the
`project_overlay_` filter. They cover changed and unchanged sources,
a direct and transitive import chain, added and removed edges, a rejected
API change followed by a joint repair, order independence, stale revisions,
input bounds, source preservation and parity with ordinary on-disk checks.
