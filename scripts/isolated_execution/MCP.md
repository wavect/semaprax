# Local MCP stdio server for isolated execution

`mcp.py` lets a local agent check or interpret one operator-approved module through the [isolated runner](README.md) over [MCP stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports). The agent receives no working directory, home, network or host path. Every execution gets its own VM. Completed calls return the runner’s receipt. The server opens no listener and is separate from any hosted service.

| File | Role |
| --- | --- |
| `mcp.py` | Stdio transport, worker child process and runner integration. |
| `grants.py` | Policy validation, durable spend and the single execution slot. |
| `quarantine.py` | Marker that blocks new work until teardown is confirmed, and the operator's recovery command. |
| `test_grants.py`, `test_quarantine.py`, `test_mcp.py` | Focused checks for admission, for unconfirmed teardown and for the protocol. |

## Trust

The operator owns the state directory, the policy, the pinned compiler and the launcher. A call is admitted only when the launcher's credential and the client's arguments match one grant that names a principal, an exact source SHA-256, the pinned compiler SHA-256, one operation, an expiry and a finite number of uses. Never let an untrusted client start its own server or choose `--state`, because whoever launches the server picks the policy.

## Provisioning

Finish steps 1 through 4 of the [runner guide](README.md#operator-steps) first, so that `$work` is a private directory on the external SSD holding the pinned compiler. The script below creates `$work/state` and `$work/launch` with mode `0700`, then writes `grants.json` and the raw credential with mode `0600`. It prints nothing, so the credential never reaches the console or the shell history.

```sh
python3 -I -B - "$work" alice main.spx <<'PY'
import hashlib, json, os, secrets, sys, time
work, principal, source = sys.argv[1:]
token = secrets.token_hex(32)
digest = lambda data: hashlib.sha256(data).hexdigest()
with open(source, "rb") as handle:
    source_sha256 = digest(handle.read())
grants = [
    {
        "id": secrets.token_hex(16),
        "principal": principal,
        "token_sha256": digest(token.encode("ascii")),
        "source_sha256": source_sha256,
        "compiler_sha256": "c24f9f39038707d135a8d51ad8327ba696d71b5098b030a4d5a3d8945b6bc96b",
        "operation": operation,
        "expires": int(time.time()) + 3600,
        "uses": 4,
    }
    for operation in ("check", "interpret")
]
def private(path, text):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "w") as handle:
        handle.write(text)
os.mkdir(work + "/state", 0o700)
os.mkdir(work + "/launch", 0o700)
private(work + "/state/grants.json", json.dumps({"grants": grants}))
private(work + "/launch/token", token)
PY
```

| Field | Rule |
| --- | --- |
| `id` | 32 lower-case hex digits, unique in the file. Spend is recorded against it. |
| `principal` | Matches `[a-z][a-z0-9_-]{0,31}`. One token belongs to exactly one principal. |
| `token_sha256` | Raw 64 lower-case hex SHA-256 of the ASCII token. |
| `source_sha256` | Raw 64 lower-case hex SHA-256 of the approved source bytes. |
| `compiler_sha256` | The pinned compiler member digest from the runner guide. |
| `operation` | `check` or `interpret`. |
| `expires` | Integer Unix seconds. |
| `uses` | Integer from 1 through 32. |

The file holds one object with the single key `grants` and 1 through 64 records. Extra fields, a duplicate of token, operation and source, a symlink or a wrong mode make the whole policy invalid, and every call is then denied. The server reads the policy again on each admission, so edits need no restart. Remove a record to revoke it. Once a grant has been used, changing its record under the same `id` returns `DENIED`. Restoring the original record preserves its spend. Use a fresh `id` for fresh approval. Keep `spent-*`, `slot.lock` and `active.lock` intact. Removing these files can reset quotas, let two sessions run at once or admit a client beside an earlier client's leftovers.

## Launch

Use a trusted launcher in a controlled environment. Substitute the absolute paths for this installation, including the path to Python 3.12 or later. Give the client only the stdio pipes and keep `$work/launch` private.

```sh
#!/bin/sh
work="/Volumes/Extreme SSD/spx.XXXXXXXX"
SEMAPRAX_MCP_TOKEN=$(/bin/cat "$work/launch/token") exec /absolute/path/to/python3 -I -B \
  /absolute/checkout/scripts/isolated_execution/mcp.py \
  --compiler "$work/semaprax-v0.15.0-aarch64-unknown-linux-gnu/semaprax" \
  --state "$work/state" --timeout 15
```

`--state` is also the runner's scratch directory, so it must be absolute, canonical, owned by the operator and mode `0700`. `--timeout` is the runner's wall clock in seconds and defaults to 15. `SEMAPRAX_MCP_TOKEN` is 64 lower-case hex digits. The server removes it from its environment at startup, never logs it and never passes it to the worker or the VM. A server with a missing or wrong credential still starts and still answers `initialize`, `ping` and `tools/list`. Only the two tools are gated.

## Session

Each message is one line of UTF-8 JSON-RPC on standard input or output. A line may hold at most 512 KiB and a session accepts at most 128 messages including notifications. Use distinct integer IDs within the JSON safe integer range or 1–64 ASCII letters, digits, periods, underscores, colons or hyphens. Keep credentials and user content out of the IDs.

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"example","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
```

`tools/list` names `semaprax_check` and `semaprax_run`. The second interprets `app.main` with no arguments under the [runner's rules](README.md#request).

## Check and run

`params` holds exactly `name` and `arguments`, and `arguments` holds exactly the three fields below. The source is at most 65,536 bytes of UTF-8. There is no field for a path, a flag, a function name or a credential.

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"semaprax_run","arguments":{"source":"module sample.calc;\n@id(\"app.main\") fn main() -> i64 { 6 * 7 }\n","source_sha256":"<64 hex of the source bytes>","compiler_sha256":"c24f9f39038707d135a8d51ad8327ba696d71b5098b030a4d5a3d8945b6bc96b"}}}
```

An admitted call returns the [runner receipt](README.md#receipt) plus `principal` as `structuredContent`. The single text block carries the same object encoded as JSON.

```json
{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"{...}"}],"structuredContent":{"schema":"semaprax.isolated.v1","operation":"interpret","status":"ok","code":null,"value":"42","removed":true,"principal":"alice","...":"..."},"isError":false}}
```

When the guest refuses an admitted program, the receipt is still included and `isError` is true. That call has already spent one use. A call that is not admitted creates no VM and returns `isError` true with a `structuredContent` of only `status` and `code`.

```json
{"status":"refused","code":"DENIED"}
```

| Code | Cause |
| --- | --- |
| `DENIED` | Wrong or missing credential, no matching grant, expired grant, source or compiler digest drift, or invalid state. |
| `EXHAUSTED` | The matching grant has no uses left. |
| `BUSY` | Another invocation holds the slot, in this session or in any other session sharing the state directory. |
| `QUARANTINED` | An earlier invocation was never confirmed as reclaimed. No use is spent. The operator must [recover](#quarantine-and-recovery) the state directory. |

A failed runner or unconfirmed removal yields `EXECUTION_FAILED` without a successful receipt. Malformed requests receive a JSON-RPC error. No credential, raw error, path or source text appears in a reply. A use is charged at admission, before the VM exists, and stays charged whatever happens next. A replayed call therefore spends the grant until `EXHAUSTED`, and a new session or a restarted server sees the same remaining count.

## Cancellation and shutdown

```json
{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3,"reason":"no longer needed"}}
```

The server stops the worker, waits for the runner to remove the VM and sends no result for the cancelled request, following the [MCP cancellation guidance](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/cancellation). The use stays spent. The slot is released only after the child has drained, so a call sent immediately afterwards may return `BUSY` and can be retried. Closing standard input or sending `SIGTERM` drains the child, reclaims its VM and exits.

## Quarantine and recovery

The server creates an empty `active.lock` before it starts a runner. It removes the file only when the runner has exited with a complete receipt that does not report `TEARDOWN`, and no `spx-*` directory remains in the state directory. A runner cancelled before it began also counts as reclaimed. In every other case, including a killed runner, a killed server and a power loss, the file stays. Approved calls in every session then return `QUARANTINED`, across restarts.

The runner inherits a lock on the file, so the recovery command can tell when a runner has outlived its server. Recovery is an operator action:

```sh
python3 -I -B scripts/isolated_execution/quarantine.py --state "$work/state"
```

It prints one JSON object with a single `code` and no path or VM name. It exits 0 for `CLEAN` and `RECOVERED`, and 1 otherwise. It never removes a VM or a directory.

| Code | Meaning |
| --- | --- |
| `CLEAN` | There was no marker. |
| `RECOVERED` | No live runner, scratch directory or runner VM was found, and the marker was removed. |
| `BUSY` | A session holds the slot. |
| `RUNNER_ACTIVE` | The earlier runner is still alive. Let it finish its own teardown, then retry. |
| `SCRATCH_PRESENT` | An `spx-*` directory remains. It can hold client source. |
| `VM_PRESENT` | The container service lists a VM with a runner name. It may belong to another state directory. |
| `INSPECTION_FAILED` | The container service could not be listed. |
| `INVALID_STATE`, `ARGUMENTS` | The state directory or the command line was not acceptable. |

For `SCRATCH_PRESENT` and `VM_PRESENT`, confirm ownership as the [runner guide](README.md#assumptions) describes, remove the leftovers and run the command again. Before recovering from a killed runner, also confirm that no `container create` process it started is still running, because that process does not hold the lock and could create a VM after the check.

## Checks

Run these serially. They open no listener and use no network. The first two need only Python 3.12 or later. `test_quarantine.py` uses stand-in runners and a fake container listing, so it is no evidence about real VM removal. `test_mcp.py` needs the runner prerequisites.

```sh
TMPDIR="$work/scratch" python3 -I -B scripts/isolated_execution/test_grants.py
TMPDIR="$work/scratch" python3 -I -B scripts/isolated_execution/test_quarantine.py
TMPDIR="$work/scratch" SEMAPRAX_GUEST_COMPILER="$work/semaprax-v0.15.0-aarch64-unknown-linux-gnu/semaprax" \
  python3 -I -B scripts/isolated_execution/test_mcp.py
```

`$work/scratch` is a separate private `0700` directory on the SSD, as in the runner guide. The checks are meant to cover separate client sessions, admitted and denied calls, replay against a finite grant, isolation between clients, cancellation and quota after a restart against the pinned release.

## Deployment limits

- Every [runner assumption and nonclaim](README.md#assumptions) applies unchanged, including the Apple silicon host, the pinned image and the v0.15.0 release.
- The credential is a bearer secret. Anyone who can read the token file, the launcher's environment or the operator's account can use the grant. On a single-user machine, an agent with general file or process access to that account is outside this boundary.
- `principal` is a label the operator assigned to a token. It proves possession of the token and nothing more. Receipts are unsigned and carry no authority.
- Expiry uses the host clock. A grant limits the number of calls and nothing else about their rate.
- One invocation runs at a time per state directory. Two state directories are two independent policies with independent spend.
- A forced server kill can release the slot before a surviving child exits, but the [quarantine](#quarantine-and-recovery) then refuses new work. One failed teardown therefore stops every client of that state directory until the operator recovers it. Behaviour after a real `SIGKILL` with a live VM, or after a power loss, is unverified. Spent uses stay spent.
- Confirmation relies on the runner's own receipt and on the container service's listing. Neither is independent evidence that a VM was destroyed.
- This is a local, operator-controlled transport and any run of it is private evidence. A hosted service and independent remote operator evidence remain in #3975.
