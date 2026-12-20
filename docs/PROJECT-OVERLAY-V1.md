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

## Keep a project open

Use the session command when the next edit depends on the previous answer.
It holds one authenticated on-disk project and one last accepted in-memory
revision for the lifetime of the process.

```text
semaprax check <semaprax.toml> --overlay-session [--compare-cold] --json
```

Read the ordinary on-disk revision with `check <semaprax.toml> --json`.
Start the session process with stdin and stdout pipes. Send one compact
JSON object followed by LF and read one flushed reply before sending
the next request. The following Python example runs from the repository
root and shows how to edit, recheck and restore one buffer.

```python
import json
import subprocess
from pathlib import Path

root = Path("examples/calculator-project")
check = ["semaprax", "check", str(root / "semaprax.toml")]
base = json.loads(subprocess.check_output([*check, "--json"]))["revision"]
current = base
path = "src/core.spx"
source = (root / path).read_text(encoding="utf-8")
edit = {"path": path, "source": source.replace("left + right", "left - right")}
with subprocess.Popen(
    [*check, "--overlay-session", "--compare-cold", "--json"],
    stdin=subprocess.PIPE, stdout=subprocess.PIPE,
) as process:
    for replacements, close in [([edit], []), ([], []), ([], [path])]:
        request = {
            "schema": "semaprax.project-overlay-session.v1",
            "base_revision": base,
            "expected_revision": current,
            "overlays": replacements,
            "close": close,
        }
        process.stdin.write(json.dumps(request).encode("utf-8") + b"\n")
        process.stdin.flush()
        report = json.loads(process.stdout.readline())
        if report["status"] != "verified":
            raise RuntimeError(report)
        current = report["revision"]
        print(report["frame"], report["active"], report["work"]["modules_parsed"])
    process.stdin.close()
    assert process.wait() == 0
assert current == base
```

### Delta rules

All five request fields are required. The base revision stays fixed for
the session. The expected revision must match the last accepted project,
initially the base. `overlays` contains the complete new text for each
replaced buffer. `close` contains paths to restore from the authenticated
base. The arrays may both be empty to check the current revision again.
At most 16 paths may occur across the two arrays. A repeated path or a
path occurring in both lists refuses the whole edit as `ambiguous_edit`.
Only ordinary authored manifest paths qualify.

An omitted path keeps its previously accepted text. Replacing a path with
its base bytes has the same effect as closing it. Closing an unchanged
authored path is harmless. No file changes on disk. A successful response
updates the in-memory revision only after the compiler, optional cold
comparison, report bounds, authentication and output checks succeed.

### Reading a session response

The response schema is `semaprax.project-overlay-session-report.v1`.
Each recoverable reply has a one-based `frame` number, fixed
`base_revision`, `previous_revision`, resulting `revision` and sorted
`active` paths. Active paths have bytes different from the authenticated
base. Only the first frame includes `seed_work`.

Verified replies have the same compiler evidence as a one-shot overlay.
Here `changed` and `dependencies.base` are relative to the **previous
accepted revision**. The first edit of a provider can affect several
importers. A following edit of a single caller only compares against the
already edited provider. An empty replay should parse zero modules when
all source cache entries are reusable. `work` reports the actual compiler
counts. Full admission still runs. With `--compare-cold` the separate
cold check runs for every candidate, including rejected candidates.

A rejected candidate can include diagnostics and attempted `changed` paths.
`stale_base`, `stale_revision`, `not_authored_source`, `ambiguous_edit`
and `invalid_request` identify common refusals. On either rejection or
recoverable refusal, `revision` and `active` still identify the last good
state. Subsequent requests may retry from that state. Invalid JSON on an
otherwise complete line produces a recoverable `invalid_request`.

### Authentication, recovery and limits

Each frame is bracketed by the existing held-input checks for the manifest,
source files, directories, dependencies and applicable host policy.
A successful session seed must replay the original revision exactly.
The compiler's `ProjectFrontendCache::staged_build` runs normal admission
against a private copy of the last accepted cache. The caller receives a
new cache only with a successful build. A rejected edit, failed comparison
or stale request leaves the previous cache and revision available. An
authentication failure terminates the process with a compact refusal
carrying `authentication_failed` and no candidate revision. This can also
happen at startup or during the final recheck on EOF. Start a fresh session
after on-disk changes.

Send 1 through 64 LF-terminated frames. A literal CR in the transport is
invalid. A JSON escape inside a source string is allowed. Each frame or
reply including LF is limited to 1 MiB. Cumulative limits are 8 MiB of
input and 16 MiB of replies. A framing, size or budget error terminates
the session with exit 2. Earlier complete responses remain valid. The
session exits 0 at EOF if every request succeeded. It exits 1 after
any recoverable rejection, even if the final frame succeeded, or on
authentication or output failure. There is no implicit disk cache.

The [live process regressions](../tests/cli_check_routing_v1/project_overlay_session.rs)
use the `project_overlay_session` filter. They check independent cold
agreement, retained cache work after a broken API edit, subsequent joint
repair, partial and complete restoration, stale revisions, disk drift and
bounded framing.
