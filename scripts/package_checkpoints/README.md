# Package checkpoints for parallel editing

Status: opt-in local developer tool, beta. Formats may change without
migration. It is not a registry, and it changes no compiler behavior.

A consumer can stay on one checked provider while another agent edits that
provider in the same checkout. The tool stores the provider and its dependency
closure, then pins the consumer to those bytes through the existing
[`[dependency-sources]`](../../docs/PROJECT-DEPENDENCIES-V1.md) table.

It needs macOS or Linux, Python 3.11 or later, and Git 2.26 or later for the
Git commands. Every compiler command takes an explicit absolute `--compiler`.

## Set up

Commit `semaprax.packages.json` at the worktree root. A provider lists all four
fields. A consumer project lists only `path`. The deepest registered path owns
a file, so nested packages are separate.

```json
{
  "schema": "semaprax.package-workspace.v1",
  "packages": {
    "acme.math": {
      "path": "packages/math",
      "source": "math.spx",
      "version": "1.0.0",
      "dependencies": {"acme.base": "^1.0.0"}
    },
    "acme.base": {
      "path": "packages/math/base",
      "source": "base.spx",
      "version": "1.0.0",
      "dependencies": {}
    },
    "consumer": {"path": "apps/consumer"}
  }
}
```

Create a private store outside the worktree. Use an absolute, symlink-free path on the project volume.

```sh
mkdir -m 700 "$STORE"
checkpoints() {
  python3 -IB scripts/package_checkpoints/checkpoints.py --store "$STORE" "$@"
}
checkpoints init --workspace "$PWD"
```

## Publish and pin

Claim a package first. Commands print JSON. Pass the returned `claim` and
`checkpoint` values to later commands.

```sh
checkpoints claim --package acme.base --agent base-editor
checkpoints claim --package acme.math --agent math-editor
checkpoints claim --package consumer --agent app-editor
checkpoints publish --package acme.base --claim "$BASE_CLAIM" --compiler "$SPX"
checkpoints publish --package acme.math --claim "$MATH_CLAIM" --compiler "$SPX" --dependency "$BASE_ID"
checkpoints pin --project consumer --claim "$APP_CLAIM" --compiler "$SPX" --checkpoint "$MATH_ID"
checkpoints check --project consumer --compiler "$SPX"
checkpoints run --project consumer --compiler "$SPX"
```

`publish` reads one live source: the package being published. Each declared
dependency must be given as a checkpoint ID. The compiler checks the source,
then an isolated project resolves and links the complete closure for both
targets. Only then does the checkpoint appear in the store.

Before pinning, the consumer's manifest must list each pinned package in
`[dependencies]` and the whole closure in `[dependency-sources]`. `pin` and
`refresh` write those files and `semaprax.checkpoints.json`. They never edit the
manifest.

`check` and `run` authenticate the store, pin and vendored files. They then
copy the consumer's sources and the stored packages to a temporary project.
Ordinary `semaprax check` and `run` also read the vendored packages, but do not
compare them with the pin. `status` compares live provider bytes with the
checkpoint for information only.

## Refresh

```sh
checkpoints refresh --project consumer --compiler "$SPX" --checkpoint "$NEW_ID"
checkpoints refresh --project consumer --compiler "$SPX" --checkpoint "$NEW_ID" --apply "$PLAN" --claim "$APP_CLAIM"
```

The first command writes nothing to the project. Name every checkpoint the
consumer should have, including unchanged ones. The report has one row for each
package in either closure:

| Field | Meaning |
| --- | --- |
| `status`, `before`, `after` | Package identity, version, digest and dependency ranges |
| `direct` | Whether a checkpoint was pinned for this package |
| `source_changed` | Whether the checked source changed, even with the same interface |
| `interface` | The complete [`doc --diff`](../../docs/DOC-PROJECTION-V1.md#compare-two-standalone-interfaces) report, including `unchanged` and `unavailable` |
| `contract_changes` | Stable IDs with changed preconditions, postconditions or invariants |
| `transitive_changed` | Changed packages below this one |

A direct package with an unchanged signature still has a row, so its
`transitive_changed` list shows a change below it. `candidate` is `checked`,
`rejected` or `manifest-update-required`. Only a checked candidate can be
applied. `--apply` needs the exact `plan` value and refuses if the project,
compiler, pin or closure changed since review. No refresh reads live provider
files. Regenerate and verify `semaprax.lock` after applying if the project has
one.

## Claims

Claims are advisory. They coordinate agents that use this tool and do not lock
files or authenticate agents. Each claim covers one registered package, not
the packages nested inside it. `publish`, `pin`, `refresh --apply`, `git-stage`
and `git-commit` require a live claim.

- A claim lasts 1800 seconds by default. `--ttl` accepts 60 to 86400.
- `renew --claim ID` sets a new expiry from now. Renew before long work.
- A live claim conflicts with every other claim on that package, even from the
  same agent. `release --claim ID` ends it early.
- An expired claim cannot be renewed. Anyone can claim the package again.
- `claims` omits IDs. If you lose yours, wait for it to expire.

Expiry uses the system clock. Moving the clock changes when claims expire. The store
lock covers staging and commit. The commit rechecks the claim immediately
before it updates the named branch.

## Git

Publishing and refreshing never run Git. Git commands never publish a
checkpoint or a [managed workspace](../../docs/SEMANTIC-WORKSPACE-V1.md)
`ACTIVE` generation. Each Git effect needs its own flag.

```sh
checkpoints git-stage --package acme.math --claim "$MATH_CLAIM" --allow-git-index
checkpoints git-plan --package acme.math
checkpoints git-commit --package acme.math --claim "$MATH_CLAIM" --expect "$GIT_PLAN" --message "Update math" --allow-git-commit
```

`git-stage` adds all changed, unignored files of one package, including
deletions. It stages exact files and never expands a directory. The plan binds
`HEAD`, the branch and each staged blob. Files staged for other packages appear
in `excluded_staged`. They stay staged and out of the commit.

A commit uses a temporary index and the reviewed blob IDs. It checks the
candidate tree and parent before updating the named local branch only if
its old commit still matches. It never writes the shared index or pushes.
Newer edits stay in the working tree or index. A refused operation may leave
unreferenced Git objects. This route uses `git commit-tree` and refuses
executable commit hooks, detached HEAD and in-progress merges or rebases.
Use ordinary Git in an isolated checkout for those workflows. Do not change
branches or repository configuration concurrently.

Git commands refuse unmerged paths, nested repositories and changed files below
an unregistered directory containing `semaprax.toml`. A nested provider without
that file must be registered to be excluded. Files staged by another agent
inside your package are in your plan, so review every row.

## Recovery

Refusals return 2 and print `error[CODE]` on stderr. A failed `check` or `run`
returns 1 with its diagnostics.

| Situation | Action |
| --- | --- |
| Interrupted refresh | Checks refuse until you repeat the same `--apply` command |
| Changed vendored file | Save it if needed, delete it, then review and apply a refresh |
| Changed checkpoint | Remove that checkpoint directory and publish the original source, dependencies and version again with the same compiler, or restore a backup |
| Missing store | Ordinary compiler commands still work. Restore the store, or publish again, remove `semaprax.checkpoints.json` and the vendored files, then pin |
| Abandoned `work-*` in the store | Delete it when no tool process is running |
| Abandoned `.checkpoint-*` in a project | Delete it before staging |
| Git `index.lock` | Follow Git's own recovery instructions |

## Limits

- Providers are single-source and import-free, as `package subject` requires.
  They cannot declare capabilities. A dependency edge is therefore declared
  resolution metadata and is not evidence of a source call.
- A consumer closure has at most four packages. Consumers use the
  `semaprax.manifest.v1` table layout without `[dependency-policy]` or
  `[test-dependency-sources]`.
- Providers must resolve for both `native64` and `wasm32`.
- Publication checks source and package closure. It does not run provider tests
  or prove contracts. An unchanged interface does not prove equal behavior.
- IDs detect changed bytes. They are not signatures and do not identify a
  publisher. Someone who can rewrite both the store and pin can replace both.
- Checkpoint files are read-only, but their owner can change permissions.
  Nothing is pruned automatically. Old checkpoints remain until you delete them.
- A multi-file refresh is not atomic for other readers. The pin moves last, so
  an incomplete refresh fails the tool's checks.
- Network filesystems and hostile processes running as the same user are
  outside the trust boundary.

## Test

```sh
SPX=/absolute/path/to/semaprax python3 -B -m unittest discover -s scripts/package_checkpoints -p 'test_*.py'
```

Without `SPX`, only the claim and Git cases run. All writes and Git operations
use temporary directories.
