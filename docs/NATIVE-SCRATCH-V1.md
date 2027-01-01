# Native compiler scratch v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

Audience: compiler contributors, CLI maintainers, and security reviewers.

## Scope

Native compilation writes C for Clang; the legacy single-source `run` command
also needs a temporary executable. Neither may adopt, truncate, or delete an
existing temporary file just because its name contains this process's ID.

This correction changes temporary filesystem handling, not language semantics,
emitted C, command grammar, compiler flags, requested build-output behavior,
Project/npm/Rust package publication, or any descriptor/carrier schema. The
private shared implementation is `src/native_scratch.rs`, compiled separately
into the compiler and shared CLI driver without a new public API or dependency.

## Exclusive creation and ownership observations

One invocation resolves and retains an existing absolute temporary parent.
It creates a new direct child directory exclusively, with mode `0700` on Unix.
A bounded sequence of candidate names may encounter collisions; every occupied
candidate remains untouched. Names are allocation hints, not proof of ownership,
unpredictable secrets, or permission to remove another invocation's files.

Each scratch directory has one expected ordinary leaf. The compiler source is
written create-new and its identity is retained from that actual open file.
Executable scratch starts empty: a retained output handle must not obstruct
the linker on Windows. Only successful compilation permits adoption of the
expected plain executable, after checking the complete directory inventory.
The private executable basename includes the platform's executable suffix.

Checks reject a changed parent or directory identity, symlink/reparse leaves,
multiply linked files, unexpected inventory, and a file that no longer matches
its retained identity.
Retained handles overlap identity observations. These checks operate within a
trusted, quiescent temporary namespace; pathname observations are not atomic
protection against concurrent same-principal substitution. Windows identity
comparisons retain the existing `same-file` backend's filesystem limitations.
This is not a new protected Windows DACL or arbitrary-filesystem guarantee.

## Ordering, failure, and cleanup

The source-run route completes ordinary checking and C emission before allocating
executable scratch. A source or emission diagnostic therefore cannot delete an
old executable pathname or create a new executable directory.

Compilation and execution preserve their existing primary errors. Scratch
creation, writing, or sealing failures use the existing `SPX-I101` I/O category;
compiler start failure remains `SPX-B101`, compiler failure remains `SPX-B102`,
and child exit status handling is unchanged.

There is no deleting destructor. Failed compilation, failed child start/wait,
and non-successful child exit retain scratch for inspection. A successful direct
child exit permits an explicit cleanup attempt under the trusted-tool contract;
it is not proof that all descendants are quiescent.

Before deleting anything, cleanup validates the complete fixed inventory and
retained identities. It removes only the expected file, then the empty directory,
without recursive deletion. The file handle is released before the empty-directory
step so a Windows delete-pending file does not keep the directory occupied.
Any failed check or removal stops cleanup; an unexpected sidecar is never added
to the deletion inventory. Cleanup remains best effort after successful work
and does not replace the primary result. Residue is possible even on success.

The helper neither authenticates arbitrary native code nor restricts its process,
environment, filesystem, or network authority. Clang and the executed program
retain the ordinary native path's existing host authority. The separate held-tool
SDK builder and doctor lifecycle contracts are unchanged. No sandbox, secure
erasure, crash recovery, checked handle-close settlement, or hostile descendant
isolation is claimed.

## Supervised ownership and cancellation

Status: implemented on Unix for `run --policy --native --deadline-ms`. Its
regressions have not yet run on a hosted gate, so the hosted evidence above does
not cover this section. Windows has no ledger: its supervisor removes only an
empty private root and retains everything else
([Windows rules](HOSTED-COMMAND-BUDGETS-V1.md#windows-job-containment)).

A cancelled worker cannot clean up after itself. The supervisor therefore
creates a private root with one ledger file and retains both identities. It gives
the worker a random 256-bit key for that run. The first ledger row holds the
supervisor's process ID. `native_scratch.rs` appends a row when it creates a
directory, when it finishes writing a source file and when it seals an
executable. A file row holds the device, inode, length and SHA-256 digest. Each
row carries an HMAC-SHA256 tag over all earlier rows and itself. The ledger holds
at most 8 rows after the first and 4096 bytes, and a recorded file may be at most
32 MiB. Failure to record never changes the worker's result.

A process records only if the key authenticates the ledger and the first row
names its own parent. An ordinary invocation therefore ignores a key that is set
in the shell or inherited from a worker, and leaves any ledger in TMPDIR alone.

The supervisor reclaims recorded scratch only after it cancels the worker, reaps
it, sees both pipes closed and finds no remaining process-group member. It
accepts the whole ledger or none of it, then repeats the identity, link-count,
inventory and digest checks for each directory. One refused directory does not
prevent removal of another. The root and its ledger are removed last, and only if
nothing else remains.

Shutdown and cleanup share one 250 ms allowance. Cleanup compares a file's
identity and length before it reads any content, and checks the allowance before
each 16 KiB read, each artifact and each removal. When the allowance runs out, it
deletes nothing more. A single blocked filesystem call can still exceed it. The
worker computes its own digests inside the command deadline, where the group kill
can stop them.

These cases are retained and reported without a path:

- anything not yet verified and removed when the allowance ends, including a
  large executable on a slow disk, and any file over 32 MiB
- an executable that the compiler had started but the worker had not sealed
- temporary files that the compiler itself places in TMPDIR
- a changed file or directory, or a directory with an extra file
- scratch created just before the worker could record it
- every artifact when the ledger is altered or a group member remains, which
  includes an unreaped zombie in a container without an init process

A worker that finishes by itself, including after a failed compilation, keeps
the ordinary rules above. Its failed scratch is still retained for inspection.

The trust boundary is the process group. The compiler, the program and all their
descendants are trusted to stay in the worker's group. An absent group shows only
that no member remains. A descendant that starts its own session or group is not
detected, stopped or contained, and it could still write to scratch during
cleanup. Do not use this route to confine untrusted tools.

The key separates invocations and keeps the compiler and program from adding
rows. It is no protection against a process of the same user that reads the
worker's environment or races the final pathname checks. There is no recovery
if the supervisor itself is killed.

## Required evidence

The private helper regressions must cover occupied file/directory candidates,
symlink and dangling-link candidates, exact successful cleanup, invalid leaf
names, changed file/directory/parent identity, extra inventory, and retained
unsealed or dropped scratch. Platform-specific cases require their actual hosts;
zero selected tests on another host are not evidence.

CLI regressions check that invalid source and rejected native emission leave
the former predictable executable sentinel's identity and bytes untouched.
Checking/emission before allocation is explicit implementation ordering, not
a filesystem-allocation trace measured by those CLI regressions. Private compiler
boundary tests inspect actual scratch paths, source bytes, and command arguments
with injected process results. They must preserve primary failures, retain
uncertain/partial output, and permit cleanup only through the success path;
injected success is not evidence of binary creation or real Clang execution.
Existing native output, command-mode, exit-status, generated-byte and release
smoke gates remain required.

Focused commands, reproducible release regression selectors:

```sh
cargo test --locked -p semaprax --lib codegen::native_emit::native_scratch
cargo test --locked -p semaprax --lib codegen::native_emit::scratch_tests
cargo test --locked -p semaprax --bin semaprax native_scratch
cargo test --locked -p semaprax-toolchain --bin semaprax-full native_scratch
```

The supervised ownership rules have unit regressions under `native_scratch` and
CLI regressions in the `useful_data` harness:

```sh
cargo test --locked -p semaprax --bin semaprax native_scratch::ownership
cargo test --locked -p semaprax --test useful_data command_policy_scratch
```

Apart from supervised ownership, these implemented regression tests have hosted-green v0.4.0 evidence. Formatting and adversarial static review
do not prove host execution, release readiness, or completion-matrix promotion.
