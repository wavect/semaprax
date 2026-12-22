# Resident editor project snapshots

Status: Editor guide.

Audience: editor and language server developers.

An editor can keep one SEMAPRAX compiler process open while requesting
project navigation and diagnostics. Each process accepts one explicit
manifest path. The default [editor snapshot command](EDITOR-PROJECT-V1.md)
still returns one result per invocation.

```text
semaprax check <semaprax.toml> --editor-project --session [--wide] --json
```

Send a UTF-8 JSON object and LF, then read one flushed reply before sending
the next object. No startup banner or final summary is printed. The first
request opens the selected project. Close stdin when finished.

## Poll a saved project

A short example prints the initial snapshot and a conditional poll of the
same project. It checks the returned graph digest before reusing data.

```python
import json
import subprocess

command = [
    "semaprax", "check", "examples/calculator-project/semaprax.toml",
    "--editor-project", "--session", "--json",
]
with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as editor:
    def request(message):
        editor.stdin.write(json.dumps(message).encode("utf-8") + b"\n")
        editor.stdin.flush()
        return json.loads(editor.stdout.readline())

    saved = request({"op": "base"})
    assert saved["status"] == "verified"
    print(saved["project_revision"], len(saved["sources"]))
    poll = request({"op": "base", "if_revision": saved["project_revision"]})
    assert poll["status"] == "unchanged"
    assert poll["graph_digest"] == saved["graph_digest"]
    print(poll["status"])
    editor.stdin.close()
    assert editor.wait() == 0
```

| Message | Result |
| --- | --- |
| `{"op":"base"}` | Full verified snapshot of the saved project. |
| `{"op":"base","if_revision":"sha256:…"}` | `unchanged` if the saved revision matches. Otherwise the full verified snapshot. |
| A complete project overlay object | A checked candidate or diagnostics for the submitted source set. |
| `{"op":"reopen"}` | Drop all held state, reacquire the original manifest path and return a full verified snapshot, even at the same revision. |

Use the complete digest, including all 64 lowercase hex digits. The editor
must match both revision and graph digest before using a retained result.
Clear stale navigation immediately on a refusal or compiler rejection.
A verified or rejected response can contain every source file. Treat it
as source code and avoid logging it.

## Check unsaved buffers

Use `semaprax.project-overlay.v1` in the standard session and
`semaprax.project-overlay.v2` with `--wide`. Each request carries the
saved `base_revision` and all currently unsaved authored modules. For
example, after the first `base` reply, send a complete object like the
one constructed here.

```python
path = "src/core.spx"
source = next(row["source"] for row in saved["sources"] if row["path"] == path)
candidate = {
    "schema": "semaprax.project-overlay.v1",
    "base_revision": saved["base_revision"],
    "overlays": [{"path": path, "source": source.replace("left + right", "left - right")}],
}
```

Omitting a module restores its saved bytes for that request. To check a
project with no unsaved buffers, request `base`. An overlay does not change
the saved project, advance a mutable edit revision or make any path in a
request into a file-system input. Send a [project overlay session](PROJECT-OVERLAY-V1.md)
delta to its own command when edits should accumulate across requests.

Wide mode also accepts a conditional overlay. Use the same candidate shape
with the v2 schema. Set `if_revision` to the previously verified candidate
revision. For example, send the following object with the candidate
and its last verified result in scope.

```python
conditional = {
    "op": "overlay",
    "request": {**candidate, "schema": "semaprax.project-overlay.v2"},
    "if_revision": previous["project_revision"],
}
```

The compiler rechecks the supplied candidate before selecting `unchanged`.
Validate that the editor's saved and unsaved byte inventories still match
the retained result before reusing its projection.

## Authentication and invalidation

The compiler holds the original project snapshot and caches serialized
verified and conditional disk replies. A hit still reauthenticates the
manifest, selected directory and file identities, contents, dependency
inputs and applicable host policy immediately before and after the
request. The editor does not need a file watcher for these checks.

The first changed overlay seeds a private [semantic cache](PROJECT-SEMANTIC-CACHE-V1.md)
from authenticated sources. The seed must reproduce every source record,
the project and workspace revisions and the semantic graph. Later overlays
can reuse matching compiler-created state. Each candidate is constructed
from the saved project plus that request's complete replacements.
Rejection preserves the previously verified cache. Failed authentication
discards the candidate, retained replies and cache before any stale result
can be sent.

Successful replies and compiler rejections use the same schema and bytes
as [one-shot editor snapshots](EDITOR-PROJECT-V1.md), including the final
LF. A session refusal is a separate object with exactly three fields.

```json
{"schema":"semaprax.editor-project-session.v1","status":"refused","reason":"authentication_failed"}
```

| Reason | Recovery |
| --- | --- |
| `authentication_failed` | Discard all retained project data. The manifest or a held input changed, was unavailable or failed project admission. Explicitly reopen after the disk state is ready. |
| `reopen_required` | The previous snapshot was invalidated. Only `{"op":"reopen"}` can reacquire it. |
| `stale_base` | Refresh the saved revision and reconstruct the complete overlay against the fresh sources. |
| `not_authored_source` | Select only exact manifest member paths. |
| `invalid_request` | Correct the JSON, fields, selectors or revision syntax. |
| `snapshot_unavailable` | The selected project or candidate cannot produce a complete snapshot within this mode's admission and output limits. |

An explicit reopen never accepts a path argument. It can recover from a
replaced manifest at the selected path. If reopening fails, subsequent
ordinary requests continue to receive `reopen_required`. Previously
returned data must remain invalidated even if old bytes reappear on disk.

## Limits and exit status

| Limit, including the final LF for each message | Standard | Wide |
| --- | ---: | ---: |
| Maximum messages | 64 | 64 |
| Single input or response | 1 MiB | 8 MiB |
| Cumulative requests | 8 MiB | 64 MiB |
| Cumulative responses | 16 MiB | 128 MiB |

A session requires at least one request. Reopening does not reset the
limits. End each message with LF alone. Literal CR, missing LF, budget
exhaustion and invalid transport input end the session with exit 2.
A malformed JSON object on an otherwise complete line receives an
`invalid_request` refusal while the project remains authenticated. A
refusal or rejected candidate makes exit 1 sticky at EOF even if later
requests succeed. Output failure or a failed final held-input check also
exits 1. Successful completion exits 0.

The [live process regressions](../tests/cli_check_routing_v1/editor_session.rs)
use the `editor_session` filter. They cover exact output agreement with
fresh invocations, changed and rejected buffers, repeated polls, same-size
source drift, missing and replaced manifests, explicit recovery, malformed
input and transport limits.
