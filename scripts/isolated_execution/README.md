# Isolated execution reference runner

An application policy cannot separate two clients by itself. This runner puts
each request in its own VM through Apple `container` in its
[no-network mode](https://github.com/apple/container/discussions/743). It
starts no listener. It reads one request from the command line and standard
input, prints one receipt and exits.

To grant an agent access to an exact source and operation, see the [local MCP stdio guide](MCP.md).

## Files

| File | Role |
| --- | --- |
| `run.py` | Host side. Validates the request, stages inputs, creates, inspects, starts and removes the VM, prints the receipt. |
| `guest.py` | Guest side. Confirms the runtime facts, applies limits, runs the compiler once, prints one JSON object. |
| `test_boundary.py` | Checks for malformed replies, configuration drift and teardown errors. |
| `test_runner.py` | Focused checks against a real release and a real VM. |

The scripts are dependency-free Python 3.12+ modules that use only the standard
library.

## Pins

The runner installs nothing and downloads nothing. Every input below must
already be present, and a mismatch is refused before any VM exists.

| Input | Pin |
| --- | --- |
| Host | macOS on Apple silicon |
| Container CLI | `/opt/homebrew/bin/container` |
| Image | `python:3.12-slim`, descriptor digest `sha256:5e2bdb1b0d542d5039cffb8181c65930093949194a65c365dfb1b0fe13a4fa5b` |
| Release archive | `semaprax-v0.15.0-aarch64-unknown-linux-gnu.tar.gz`, SHA-256 `cc68c87e8388841beec0ed11a9f5021a62f3c35cac54cb4ae345a9fd7e81fb54` |
| Compiler member | `semaprax-v0.15.0-aarch64-unknown-linux-gnu/semaprax`, SHA-256 `c24f9f39038707d135a8d51ad8327ba696d71b5098b030a4d5a3d8945b6bc96b` |
| Guest interpreter | `/usr/local/bin/python3` inside the image |

## Operator steps

These steps happen once, outside the runner. Fetching the archive and pulling
the image are the operator's own actions and need the network. The runner
needs none.

1. Confirm the archive you already hold.

   ```sh
   shasum -a 256 semaprax-v0.15.0-aarch64-unknown-linux-gnu.tar.gz
   ```

   Continue only when the output starts with
   `cc68c87e8388841beec0ed11a9f5021a62f3c35cac54cb4ae345a9fd7e81fb54`.

2. Extract the single member into a directory that only you can write, then
   confirm it.

   ```sh
   work=$(mktemp -d "/Volumes/Extreme SSD/spx.XXXXXXXX")
   tar -xzf semaprax-v0.15.0-aarch64-unknown-linux-gnu.tar.gz -C "$work" \
     semaprax-v0.15.0-aarch64-unknown-linux-gnu/semaprax
   shasum -a 256 "$work/semaprax-v0.15.0-aarch64-unknown-linux-gnu/semaprax"
   ```

   Continue only when the output starts with
   `c24f9f39038707d135a8d51ad8327ba696d71b5098b030a4d5a3d8945b6bc96b`.

3. Confirm that the Apple container service is running and that the image is
   installed with the pinned descriptor digest.

   ```sh
   /opt/homebrew/bin/container system status
   /opt/homebrew/bin/container image inspect python:3.12-slim
   ```

   The runner repeats the digest comparison on every request. Keep the local tag installed and unchanged throughout each request. The runner issues no pull command.

4. Create a private scratch directory on the SSD. It must exist, have mode
   `0700` and belong to the current user.

   ```sh
   mkdir -m 700 "$work/scratch"
   ```

5. Compute the digest of the exact source bytes you are about to send.

   ```sh
   shasum -a 256 < main.spx
   ```

## Request

```sh
python3 -I -B scripts/isolated_execution/run.py \
  --compiler "$work/semaprax-v0.15.0-aarch64-unknown-linux-gnu/semaprax" \
  --scratch "$work/scratch" \
  --operation interpret \
  --source-sha256 "$(shasum -a 256 < main.spx | cut -d' ' -f1)" \
  --compiler-sha256 c24f9f39038707d135a8d51ad8327ba696d71b5098b030a4d5a3d8945b6bc96b \
  --timeout 15 < main.spx
```

| Argument | Rule |
| --- | --- |
| `--compiler` | Path to the extracted release compiler. Only the operator chooses it. |
| `--scratch` | The private directory from step 4. |
| `--operation` | `check` or `interpret`. Nothing else is accepted. |
| `--source-sha256` | 64 raw lower-case hex digits. SHA-256 of the bytes on standard input. |
| `--compiler-sha256` | 64 raw lower-case hex digits. Must equal the pinned member digest and the digest of the file at `--compiler`. |
| `--timeout` | Integer seconds from 1 through 30. Default 15. |
| standard input | One UTF-8 module of at most 65,536 bytes. |

The two digests and the operation bind the request. A source that changed
after the digest was computed, or a compiler that differs from the pinned
member, is refused on the host with status `refused` and no VM is created.

A client supplies only the source bytes and the choice between the two
operations. There is no field for a host path, a compiler flag, a function
name, an argument, a credential or a command string. The runner uses no shell
and builds every argument vector itself.

`interpret` always selects `app.main`. The module therefore needs a function
with `@id("app.main")` that the
[reference interpreter](../../docs/INTERPRETER-V1.md#admission-model) admits
and that returns `i64`. A module that is granted an effect is refused.

```text
module sample.calc;
@id("app.main") fn main() -> i64 { 6 * 7 }
```

## What one request does

1. The host validates the arguments, the scratch directory, the source size,
   the UTF-8 encoding and both digests. It calls the operator-installed CLI by absolute path and checks the image digest.
2. The host makes a fresh job directory inside the scratch directory. It
   copies the compiler to a directory whose only child is `semaprax`. It
   writes a second directory whose only children are `main.spx` and
   `guest.py`.
3. The host creates one VM with a fresh name and the options in the next
   section. The VM is created and left stopped.
4. The host inspects the created VM. It compares the image digest and the
   configuration with what it asked for and refuses to start on any
   difference.
5. The host starts the VM. The guest runs
   `/usr/local/bin/python3 -I -S -B /job/guest.py <operation> <source_sha256> <compiler_sha256>`.
6. The guest hashes `/job/main.spx` and `/spx/semaprax` again and compares
   them with its arguments. It confirms the runtime facts listed below and
   lowers its own limits. Then it runs exactly one of these commands, without
   a shell and without `--json`.

   ```text
   /spx/semaprax check /job/main.spx
   /spx/semaprax interpret /job/main.spx --function app.main
   ```

7. The guest reduces the compiler's output to one JSON object on standard
   output and exits 0.
8. The host reads a bounded amount of guest output, removes the VM and the job
   directory, and prints the receipt.

Step 8 runs after success, after a compiler refusal, after an interruption and
after a timeout. The `removed` field of the receipt reports whether the VM was
gone when the host looked.

## Isolation

The host creates the VM with these options.

| Option | Effect |
| --- | --- |
| `--network none` | No network interface beyond loopback. |
| `--no-dns` | No resolver configuration. |
| `--read-only` | Read-only root filesystem. |
| `--cap-drop ALL` | No Linux capabilities. |
| `--user 65534:65534` | Unprivileged user and group. |
| `--cpus 1` | One CPU of execution quota. The VM may expose a second CPU for overhead. |
| `--memory 768M` | 768 MiB of guest memory. |
| read-only mount at `/spx` | Sole child `semaprax`. |
| read-only mount at `/job` | Sole children `main.spx` and `guest.py`. |

The host checks the two read-only shares and the image environment before
start. The guest checks the effective IDs, Linux capabilities, mount flags,
directory entries, network interfaces and routes, CPU quota and memory.
The compiler receives only `LC_ALL=C` and no standard input. The guest
refuses the standalone words `permit`, `println` and `eprintln`, including
in strings and comments. This conservative policy covers implicit console
grants without relying on a separate implementation of the language parser.

## Budgets

| Budget | Value |
| --- | --- |
| Source | 65,536 bytes |
| CPU | 1 CPU of execution quota |
| Memory | 768 MiB |
| Host wall clock | `--timeout`, 1 through 30 seconds, default 15 |
| Interpreter steps | 1,000,000, the release default |
| Interpreter envelope | 65,536 bytes, the release default |
| Guest output read by the host | 2,048 bytes, one JSON line |

The guest allows 25 seconds each of wall and CPU time, 64 open descriptors,
zero core and regular-file output bytes, and 256 KiB on each compiler stream.
The host wall clock includes reading stdin, staging, VM creation, inspection,
start and the guest run.
Teardown has a separate 12-second CLI budget. A request can therefore take a little
longer than `--timeout` to return.

## Receipt

The host prints one JSON object. Every field is always present except
`revision`.

| Field | From | Value |
| --- | --- | --- |
| `schema` | host | `semaprax.isolated.v1` |
| `operation` | host | `check` or `interpret` |
| `source_sha256` | host | the declared digest or null if unavailable |
| `compiler_sha256` | host | the pinned compiler digest |
| `image` | host | the pinned image descriptor digest |
| `removed` | host | boolean. True after verified VM removal. False before creation or when removal is uncertain. |
| `status` | guest | `ok`, `refused` or `error` |
| `code` | guest | `null` on success. Otherwise a stable `SPX-` code or an upper-case constant. |
| `value` | guest | `null` for `check`. For a successful `interpret`, the canonical signed `i64` decimal string. |
| `revision` | guest | optional. On success, `sha256:` followed by 64 hex digits, the graph revision of the source. |

For the sample module above a successful `interpret` carries `"status":"ok"`,
`"code":null`, `"value":"42"` and
`"revision":"sha256:fcb6d2030bdf93b71f37fe567388f8b5d6cb14fb885d9c8e41ecda14207c0ffa"`.
A successful `check` carries the same revision and `"value":null`.

The guest's own object has exactly `status`, `code` and `value`, plus
`revision` on success. The host echoes these and adds the rest. When the host
refuses before a VM exists, or the guest produces no valid object, the host
fills the guest fields itself.

| Status | Meaning | Host exit |
| --- | --- | --- |
| `ok` | The compiler verified the module, and for `interpret` the call returned. | 0 |
| `refused` | The request or the program was not admitted. Examples are a digest that does not match, a module that fails verification, and a granted effect. | 1 |
| `error` | The boundary itself failed. Examples are a timeout, an isolation fact that did not hold, and unreadable guest output. | 2 |

The guest process exits 0 for every structured reply. The three host exit
codes come from `status` alone.

The receipt holds no diagnostic text, no source text, no path chosen by a
client and no user identifier. `code` is the only description of a failure.
The host writes no log of its own. It discards guest standard error
and never copies source bytes or diagnostic text to its own standard error.

A receipt is a bounded report. It carries no authority, authenticates nobody
and is unsigned.

## Checks

Run the checks serially with the prerequisites above. The interruption
test observes only its own VM. A VM that finishes within one second skips
the timeout assertion.

```sh
python3 -I -B scripts/isolated_execution/test_boundary.py
TMPDIR="$work/scratch" SEMAPRAX_GUEST_COMPILER="$work/semaprax-v0.15.0-aarch64-unknown-linux-gnu/semaprax" \
  python3 -I -B scripts/isolated_execution/test_runner.py
```

The checks cover a valid program under both operations, a denied effect,
source drift against the stated digest, an invalid program, and teardown after
each outcome including a timeout. Successful requests require the guest checks above. Two sequential calls must return distinct expected results and revisions.

These checks use no network and install nothing. They are separate from the
repository [quality gates](../../docs/QUALITY-GATES.md) and belong to no
profile there.

## Assumptions

- The operator's account, the macOS kernel, the Apple Virtualization
  framework and the `container` service are trusted. A fault in any of them is
  outside this boundary.
- The binary at `/opt/homebrew/bin/container` is the one the operator
  installed. The runner pins the path only. The version and the digest of
  that binary are unpinned.
- The descriptor digest identifies the image. The runner does not examine the
  image contents beyond what the guest checks at run time.
- The release archive digest was obtained from a source the operator trusts.
  The runner compares digests. It verifies no signature.
- The scratch directory, its ancestors and the scripts stay under the
  operator’s control. Use an absolute canonical scratch path with no commas
  or control characters. On a host crash or `TEARDOWN` error, inspect the
  service inventory and confirm ownership from the mount paths before
  removing any leftovers. VM names are the first 36 characters of the
  corresponding request directory name.

## Nonclaims and unverified modes

- No public or local listener, no queue, no concurrency control. Requests that
  overlap in time have not been exercised.
- No operator deployment, client identity, consent record or independent
  hosted client. Those stay with #3975.
- Only Apple silicon with the pinned image and the v0.15.0 aarch64 Linux
  release. Intel Macs, Linux hosts, other container runtimes, other images and
  other releases are unverified.
- Only `check` and `interpret` of `app.main` with no arguments in one module.
  Projects, imports across files, `--arg`, `--json`, internal strings, native
  or Wasm builds, `run` and every effectful route are outside the runner.
- The [interpreter nonclaims](../../docs/INTERPRETER-V1.md#outcome-envelope)
  apply unchanged. An interpreted value is read-only evaluation and is no
  evidence about target execution.
- No defence against timing or other side channels between a guest and the
  host, and no claim about resistance to a hypervisor escape.
- Cleanup after the host process itself is killed without a chance to run its
  handlers, or after a host power loss, is unverified. Sweeping leftover VMs
  and job directories afterwards is left to the operator.
- A local run on one machine is private evidence. It says nothing about a
  hosted or production service.
