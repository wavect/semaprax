# Project Manifest v19: Filesystem I/O v3

Status: **implemented with local conformance.** Project v19 admits the private
`filesystem-io.v3` profile with checked atomic writes and directory listings.

Audience: compiler, project-tooling, and standard-library contributors.

Project v19 selects the private `filesystem-io.v3` profile. Its checked atomic
write reports whether publication succeeded, failed before commit, or has an
uncertain outcome. Project v18 and filesystem I/O v2 authority and wire
contracts remain unchanged. See
[Host Operation Outcome v1](HOST-OPERATION-OUTCOME-V1.md) for operation and
provider semantics.

## Manifest

The standard-library package selects v19 through this canonical table manifest:

```toml
schema = "semaprax.manifest.v1"

[package]
name = "std-fs"
version = "0.1.0"
profile = "filesystem-io.v3"

[modules]
entry = "std.fs.examples"
sources = ["src/examples.spx", "src/fs.spx", "src/tests.spx"]
tests = ["std.fs.tests"]

[exports]
web = []

[command]
function = "std.fs.examples.roundtrip"

[capabilities]
required = ["fs.read", "fs.write"]

[dependencies]
std.io = "^0.1.0"
std.path.value = "^0.1.0"
```

The profile requires a private `fn() -> bool` command, explicit filesystem
capabilities, and no public Web exports. `filesystem-io.v3` is additive: the
legacy `filesystem-io.v2` profile and its `file_write_atomic` behavior remain
unchanged. The v3 project schema is Project v19 and its semantic graph
projection is V46.

## Checked operation boundary

`file_write_atomic_checked` is admitted under `FilesystemV3` and returns a
checked publication value. Native callbacks and status are separate outputs;
invalid or unwritten outcome values fail with status `5`, while valid `0`, `1`,
and `2` values are returned. The standard-library
`std.fs.write_atomic_checked` wrapper maps those values to the fieldless
`WriteOutcome` variants.

Wasm appends the import
`env.spx_filesystem_write_atomic_checked_v3` with seven `i32` parameters, an
`i32` status result, and an out `u64` value. The v3 status export is
`__spx_filesystem_status_v3`; the v2 status export remains unchanged.

The physical provider reports `1` for pre-commit failure, `2` only for rename
`EIO` where publication is uncertain, and `0` for known rename success,
including cleanup failure after that success. These outcomes make no
filesystem durability claim. The authoritative rename contract is the
[POSIX `rename()` specification](https://pubs.opengroup.org/onlinepubs/9799919799/functions/rename.html).

## Checked directory listing

Use `std.fs.list-checked` to skip an ordinary unavailable directory and
continue with another path. The function takes an owned `Path` and a byte
limit, uses `fs.read` and returns `Option<Bytes>`. Import the type
`std.path.value.path` directly. Use `match own` to consume the result. The [discovery example](../tests/project/standard_library/filesystem_v3_sources/list.spx)
visits three directories in order.

| Result | Meaning |
| --- | --- |
| `None` | The provider positively classified an unavailable entry within its scope. |
| `Some` with zero bytes | The directory exists and is empty. |
| `Some` with nonempty data | Immediate names in unsigned byte order, each terminated by NUL. |
| Filesystem failure | The command stops. No later directory is visited. |

The primitive `file_list_checked(path, length, max)` returns owned bytes.
Its stable ID is `core.host.file-list-checked`. The arguments, root path,
listing validation, bounds and limits follow [v2](FILESYSTEM-IO-V2.md).
One call reserves one operation and the greater of one byte and `max`
before validation or provider dispatch. The provider receives the original
limit, including zero. The one-byte result `[0]` encodes absence. An ordinary
listing cannot encode a nameless entry, so a provider returning those bytes
as a successful listing fails validation. The library consumes the marker
before returning `None`. The graph records this distinction
in `filesystem.checked_list`. The existing `file_list` still stops on errors.

### Providers and policy

Rust providers implement `FileProvider::list_checked` and return
`Ok(None)` for absence. The default denies access. The native callback
`list_checked` follows `settle` in the v3 table when needed. The equivalent
Core Wasm import `env.spx_filesystem_list_checked_v3` follows the checked
write import and has the five `i32` arguments of the v2 listing. Both use
private return code 8 with an untouched output for absence. A contradictory
output or unknown code fails with I/O status 5. Status zero supplies a
canonical listing, subject to the usual ownership and capacity checks.
All seven ordinary filesystem status codes remain failures, even code 2
from a provider unable to classify the missing entry.

The Core Wasm command reserves six pages for input, output and staging.
When the linked code needs the UTF-8 literal pool, the module reserves a
seventh page at byte offset 393216, even if the pool is empty. Resetting
either output stream leaves the pool intact.

On Unix, the scoped provider opens directories relative to held descriptors
with link following disabled. A missing component can yield absence. After
a refused open, a no-follow metadata lookup may identify a regular file
or a directory with no read bits after `EACCES`. This observation never
authorizes a second open. It observes the entry at classification time.
Links, special files, ambiguous permission errors, unlinked roots and
errors during enumeration fail closed. Checked listing compares the granted
root name with the held descriptor before dispatch and again before publishing
a listing or absence. An unlinked directory on macOS can still have a positive
link count. A missing or replaced name therefore fails even when that count
looks valid. No absolute host path is returned.

A host must enforce its own directory grants before classifying absence.
The read-only command allowlist still refuses listing. A list grant has
independent scope, call and returned-byte limits. No provider gains access
from a Wasm import or a manifest alone. The local process provider cannot
classify an external sandbox's hidden policy decisions. Hosted operators
must supply a provider that distinguishes denials, or leave this operation
disabled.

## Native executable

`semaprax build --target native` builds the command as an executable on Unix.
The executable takes exactly one argument: the directory it may use.

```sh
semaprax build --manifest-path std/fs/semaprax.toml --target native -o roundtrip
mkdir scratch
./roundtrip scratch
```

It opens that directory once and resolves every path below it, without
following symbolic links. A plain argument that is a symbolic link is refused.
The caller's argument is otherwise an ordinary path: links in its earlier
components, or before a trailing `/`, are followed. The operations and their status codes are those of the Unix
`ScopedFileProvider`, and an effect the manifest does not declare has no
operation behind it. Without the argument the executable does nothing: it has
no default directory.

| Exit status | Meaning |
| --- | --- |
| 0 | the command returned `true` |
| 1 | the command returned `false` |
| 2 | wrong arguments, a directory that cannot be opened, or a failed command; stderr says which |

### What the directory confines

Observed on macOS with the provider linked to generated C and another process
changing the directory at the named moment:

| Case | Result |
| --- | --- |
| the directory is renamed after it was opened, and a link or a new directory takes its name | operations stay in the opened directory; once that is removed, status 2 |
| a path with `..`, `.`, an empty component, a leading or trailing `/`, `\` or `:` | status 1, no file is touched |
| a component, or the file to read, is swapped for a link before it is opened | status 7 |
| the file to remove or replace is swapped for a link after it was checked | the link itself is removed or replaced; its target is unchanged |
| the temporary file of a replacement is swapped for a link before the rename | success is reported, and the name is now that link; its target is unchanged |
| **a subdirectory is moved out of the directory after the walk opened it** | **that one operation still applies to the moved directory** |
| **a hard link to a file outside** | **reading returns its bytes**; replacing or removing the name leaves the outside file unchanged |
| a component of 256 bytes or more; a path of more than 4,096 bytes | status 5; status 1 |
| more than 1,024 names in a listing | status 4 |
| a write fails (`ENOSPC`) | status 5; create-new leaves a partial file, a replacement leaves the old one |
| the rename reports `EIO` | status 5, or `Uncertain` from the checked form |

So the executable is not a sandbox against another process that can already
write in the directory. A replaced file gets mode 0600, whatever mode it had.
Not tested: Linux, mount points and network file systems below the directory,
device files, a listing while names change, access-control lists, a file size
limit (`SIGXFSZ`), and loss of power.

Earlier filesystem profiles, and v3 on Windows, still refuse with `SPX-I308`.
`semaprax run` has no directory to give, so it does not run the command.

## Non-claims and acceptance

This document does not claim hosted-green or public filesystem-provider support.
The local `project` harness `filesystem_v3` gate executes the interpreter,
native, and Wasm routes, the three valid outcomes, invalid and unwritten
callback values, and nested path refusal. Provider and legacy filesystem
regressions retain their separate owning gates. Network operations, durable
job composition, and public Web exports remain outside this profile.
