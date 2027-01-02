# Package commands v1

Status: implemented for self-contained source packages on 64-bit Linux and
Apple hosts. The [focused check](#focused-check) is its executable gate.

Audience: authors and operators of developer tools distributed as packages.

A source package can offer a command. Nobody gets it by depending on the
package: `package install`, `package update` and every Project command ignore
the declaration. An operator installs one named command from one exact
package version into a private directory, and names its entry, target and
capabilities. The compiler builds it from the verified source.

## Declare a command

Write one JSON file per command and add it to the
[source catalog](PACKAGE-SOURCE-CATALOG-V1.md).

```json
{
  "command": "hello",
  "package": "vendor.hello",
  "version": "1.0.0",
  "entry": "vendor.hello.main",
  "targets": ["native64"],
  "capabilities": ["process.stdout.write"],
  "revoked": false
}
```

```sh
semaprax package catalog --out registry --issued "$now" --expires "$((now + 86400))" \
  hello.json --command hello.command.json
```

The catalog pin covers the declaration. Both cataloging and installation
compare it with the verified source:

- `entry` is the explicit `@id` of the package's `main`.
- `capabilities` are exactly the module's permits, in byte order. They must
  fit the native [command-line profile](TEXT-TOOLKIT-V1.md).
- `targets` is exactly `["native64"]`.
- The package has no package dependencies.
- `command` has at most 64 lowercase letters, digits and hyphens, starts with
  a letter and does not end with a hyphen.

An unknown field, such as an install hook, is refused. A catalog holds at most
64 commands.

## Install, inspect, upgrade and remove

The destination must exist, belong to you and have no group or world write
access. Its path must not contain symbolic links.

```sh
mkdir -m 700 tools
semaprax package command install tools vendor.hello@1.0.0 hello \
  --entry vendor.hello.main --target native64 \
  --allow-capability process.stdout.write \
  --directory registry --pin "$PIN" --at "$now"
tools/hello/hello
semaprax package command inspect tools hello
semaprax package command upgrade tools vendor.hello@1.1.0 hello \
  --entry vendor.hello.main --target native64 \
  --allow-capability process.stdout.write \
  --directory registry --pin "$PIN" --at "$now"
semaprax package command remove tools hello
```

Give `--allow-capability` once for each declared capability. A missing one and
a surplus one are both refused. The remote form of the catalog options is that
of `package install`, with its trailing `--allow-network`.

Each operation prints one JSON line. `tools/hello/` holds the executable and
`receipt.json`, schema `semaprax.package-command.v1`. The receipt records the
package, subject digest, entry, target, host, capabilities, compiler, catalog
pin and time, and the size and digest of the executable. `receipt` in the
output is the digest of that file. Keep it elsewhere and pass
`--receipt sha256:HEX` to `inspect`, `upgrade` or `remove` to detect a changed
receipt as well.

| Case | Result |
| --- | --- |
| Something already has the command's name | Install is refused and the existing entry is kept. |
| The upgrade fails or its process stops before the final rename | The old command stays complete. A stopped process can leave a `.semaprax-stage-*` directory. |
| The process stops after the final rename | The new command is complete. The old one can remain in a `.semaprax-stage-*` directory. |
| The executable differs from its receipt | `inspect`, `upgrade` and `remove` are refused. Nothing is deleted. |
| The catalog revokes the command | `install`, `upgrade` to it and `inspect` with that catalog are refused. `remove` and an upgrade to a newer version work. |
| The command directory holds other files | `upgrade` is refused. `remove` deletes its own two files, keeps the rest and reports `unrelated_files_kept`. |

`upgrade` accepts only a newer version of the same package. Refusals use
`SPX-J126`, exit with status 1 and print nothing on stdout.

## Revoke a command

Publish a new catalog with `"revoked": true` in the declaration and distribute
its pin. `inspect` with catalog options reports `listed` or `unlisted`, or
fails for a revoked command. Without them it works offline and reports
`unchecked`.

## Limits

- No operation edits PATH, runs a hook, runs the command or writes to the home
  directory. The build uses the system temporary directory and the `clang` on
  the operator's PATH, as `semaprax build` does.
- `--allow-capability` approves an installation. It is not a sandbox around the
  installed process. The command-line profile still applies when it runs: a
  program that writes files or reads the environment needs its own
  `--allow-write` and `--allow-env`, and `fs.read` covers the directory it is
  run from.
- An installed command keeps running after its revocation. There is no
  background check, and a catalog is at most seven days old by its own window.
- The pin identifies catalog bytes. It is no publisher signature.
- A receipt beside the executable detects a changed executable. A process of
  the same user can change both, which only `--receipt` detects.
- Operations assume no concurrent changes to the destination. File contents
  are flushed before the rename. Survival of power loss is not claimed.
- The upgrade needs a filesystem that can exchange two directories. Without
  one it is refused and the old command stays.
- Rebuilding need not give identical executable bytes on another host.
- `wasm32` commands, packages with dependencies, HTTPS commands and Windows
  hosts are refused.

## Focused check

```sh
cargo test --locked -p semaprax --test offline_package package_command
cargo test --locked -p semaprax --bin semaprax package_command_upgrade
```

The first runs the command line with `clang`. It covers a clean install,
collisions, each grant refusal, a stopped upgrade, a changed executable,
revocation, removal beside unrelated files, mismatched declarations and a
library install. The second stops an upgrade between staging and the rename.
