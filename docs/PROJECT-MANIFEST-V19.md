# Project Manifest v19: Filesystem I/O v3

Status: **implemented with local conformance.** Project v19 admits the private
`filesystem-io.v3` profile and its checked atomic-write route.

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
