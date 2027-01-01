# Find a source package and build offline

Status: Source package guide for pinned catalogs and offline builds.
Audience: Package publishers and Project consumers.

The `package catalog`, `package search` and `package install` commands
connect a finite set of compiler-checked source packages to a fresh Project.
The consumer selects an immutable catalog, a trusted time and one exact
package version. A successful install produces a new project with a
`semaprax.lock` and vendored source subjects. No tool is installed on PATH.

## Prepare a catalog

In a user-owned directory with no group or world write access, prepare
`identity.spx` from the [generic example](PROJECT-DEPENDENCIES-V1.md#import-a-generic-function).
The example below uses the Unix time from the operator's clock.

```sh
semaprax package subject identity.spx --version 1.0.0 > identity.json
now=$(date +%s)
semaprax package catalog --out registry --issued "$now" --expires "$((now + 86400))" identity.json
```

Record the returned `pin` and distribute it independently to approved
consumers. A catalog operator can serve the directory as static files at the
root of one HTTPS origin. A new catalog requires a new pin.

To require namespace authorization and passing tests before a version enters
a catalog, use the [local publishing workflow](PACKAGE-PUBLISH-V1.md).

## Find and install

Use the `semaprax.toml` and consumer sources from the same example, in
a directory called `consumer`. Omit the `[dependency-sources]` table.
The root dependency range is optional. When present it must admit the
requested version. Without a declaration the installer adds an exact range.

```sh
PIN='sha256:REPLACE_WITH_APPROVED_DIGEST'
now=$(date +%s)
semaprax package search acme --directory registry --pin "$PIN" --at "$now"
semaprax package install consumer acme.generic@1.0.0 --out ready \
  --directory registry --pin "$PIN" --at "$now"
semaprax lock ready --verify
semaprax run ready
semaprax build ready --target web -o ready-web
```

For a remote operator, replace `--directory registry` with
`--registry https://packages.example.org` and append `--allow-network`
to each search or install invocation. Select the origin and pin yourself.
Never obtain the trusted pin or time from the response being verified.
For a private HTTPS operator, insert `--ca-der /absolute/path/to/ca.der`
immediately before `--allow-network`. Obtain this file independently.
It must contain one DER trust anchor of at most 64 KiB. This invocation
uses only that root and still verifies the server name and catalog pin.
Omit the option for the built-in public roots. Neither choice changes
machine trust. The local directory route refuses both options. Ordinary Project commands
have no catalog access and work after the operator goes offline.

An install copies the manifest and declared sources into a fresh private
sibling of the output, adds the selected source closure under `vendor/`,
checks the resulting Project and writes and verifies its ordinary lock.
Only then does a no-replace directory rename expose the result. The original
tree stays untouched. Keep the installation receipt with the independently
trusted pin for provenance. Its `lock` is the raw SHA-256 of `semaprax.lock`.
To adopt the result in an existing checkout, review the manifest, vendor
files and lock together. Unrelated assets and settings stay in the original.

## Inspect installed packages offline

Run these commands from the parent of the installed project.

```sh
semaprax package inspect ready
semaprax package inspect ready --provider acme.generic --json --max-bytes 8192
```

The first command lists external packages, direct and transitive, with
versions, required targets, declared capabilities and local import aliases.
Follow each `requires` edge to the named row. Two roots can refer to the
same dependency. The report lists that package once and preserves both
edges. Compiler-bundled modules do not appear in this external inventory.

Use the package name for `--provider`, even when the consumer calls a
function by an alias. The selected provider adds original stable IDs,
source signatures, effects and contracts, including generic declarations.
These are the authored declarations with explicit identities that the
linker indexes. A specific import can have additional type requirements.
The report makes no claim that a contract was proved or that a generic
function has an executable instance. Use [package instances](PROJECT-DEPENDENCIES-V1.md#import-a-generic-function)
for concrete uses.

Both formats verify the current Project or joined program lock against
the held inputs. A missing provider, changed subject or stale lock fails
before any report is printed. The command never contacts a registry or
searches a cache. It leaves the project unchanged. The output budget
includes the final newline and defaults to 65,536 bytes. Choose a limit
from 1 through 1,048,576 bytes. An oversized report fails with `SPX-J126`
and empty stdout.

### JSON fields

`semaprax.package-inspect.v1` contains `project`, `lock_digest`, `packages`,
`provider` and `exports`. The digest comes from the semantic lock envelope.
Each package row gives its name, exact version, subject digest, direct
status, direct range or null, required package names and their ranges,
required targets, reported target availability, capabilities and imports
as module, ID and alias. Rows are in package order. With no selection,
`provider` is null and `exports` is empty. Selected exports are ordered by
stable ID. Each gives the ID, kind, name, signature and arrays for
`effects`, `requires` and `ensures`.

## Check consumers before publishing

Use local Subject-v3 or v4 files for the exact installed release and the
proposed replacement. Pass the directories of up to eight already locked
projects. Create an empty, user-owned scratch directory first.

```sh
mkdir -m 700 impact-scratch
semaprax package impact old.json proposed.json --scratch impact-scratch storefront checkout
```

The command prints one `semaprax.package-impact.v1` JSON report. Both
subjects must authenticate the same package name. The interface section
compares persistent IDs. It separates a rename from removal and reports
added effects and changes to ordered requirements and guarantees. A new
condition can be redundant. A changed condition can be equivalent. The
report leaves logical implication unknown.

The consumer rows are in argument order. The lock digest is the SHA-256
of the exact lock file. The report lists each consumer's imports, aliases,
source locations and retained generic instances from the original build.
For example, an application that imports a transitive package's function
under another name can still compile after a provider rename if the ID
and module stay stable. An import of a removed ID fails the candidate
check. Use `sites` to locate the references and `diagnostics` for the
actual compiler refusal. An installed dependency's embedded source uses
its subject file path and canonical source coordinates.

| Consumer status | Meaning |
| --- | --- |
| `accepted` | Replacing the single subject allowed the ordinary lock command to resolve and check the copied project. The proposed lock digest identifies that result. |
| `refused` | The candidate failed the ordinary project check. Read the diagnostic code and location. A version conflict can prevent checking the application source. |
| `unaffected` | The verified dependency closure does not contain that package. |

A successful report can include refusals. A stale input, wrong base
subject or exceeded bound fails the command without a report. A successful
check says nothing about runtime behavior or whether callers meet changed
contracts. It grants no publication authority. No network access, package
installation, test execution or consumer edits are involved.

The comparison keeps all other subjects, version ranges, targets and
permissions fixed. Each affected project is checked inside its own private
scratch copy on Linux or Apple hosts. Use a quiescent scratch directory
without an entry named `impact-unpublished`. Projects that need Rust
dependencies, law inputs or publication cooldown pins are outside the
candidate profile. Import sites describe authored syntax. A possibly
shadowed alias or indirect reference is marked `unknown`. An
`import_only` entry means no direct call was identified. Instance lists
are specific to a template and do not assign an inferred instance to
an ambiguous expression.

The output limit is 1 MiB. Per affected consumer the inventory accepts
up to 128 source units totaling 16 MiB, 4,096 sites, eight imported generic
templates with at most 128 instances each, and 128 refusal diagnostics.
Existing subject, source, resolver and lock limits still apply.

## Review a package update

Use `package update` to add a root or change one version in a locked
project. Choose a fresh destination outside the project. Set `PIN` to
the trusted digest of the new catalog and `AT` to the review time in Unix
seconds. For example, to add a provider to `ready`, issue the following
command with a catalog containing the selected version.

```sh
semaprax package update ready acme.math@1.1.0 --out candidate \
  --directory math-catalog --pin "$PIN" --at "$AT"
```

Read the returned `before` and `after` rows, especially changes in
requirements, capabilities and targets. This first invocation prepares a
private candidate, verifies its lock and discards it. It leaves no
`candidate` directory. After review, set `REVIEW` to the returned
`review` digest. Repeat the same selection, destination, catalog and time.

```sh
semaprax package update ready acme.math@1.1.0 --out candidate \
  --directory math-catalog --pin "$PIN" --at "$AT" --approve "$REVIEW"
semaprax lock candidate --verify
semaprax package inspect candidate --provider acme.math
```

Each invocation selects one exact root. Repeat from the approved candidate
with a different catalog pin to add another independently sourced package.
Keep each receipt. The other direct roots stay at their locked versions.
The selected root keeps an existing non-exact range, which must admit the
requested version. An explicit selection replaces an exact pin. New roots
get exact pins. The resolver can change shared transitive versions only
when every requirement agrees. Different bytes for the same coordinate
are refused. Unchanged packages retain their paths and bytes.

A project with a [publication cooldown](DEPENDENCY-COOLDOWN-V1.md) also
requires `--index FILE` after the catalog arguments and before any
`--approve`. Supply a trusted publication index covering all selected
external packages. The UTC date of `--at` cannot precede an existing
decision. The compiler checks the policy for each target, including
exceptions, and writes new resolution pins only in the candidate.

The `semaprax.source-update.v1` review digest covers the compact JSON
plan before `review` and `published` are added. It binds the old input
digests including the current semantic lock, both paths, the catalog pin,
time, requested coordinate, both inventories and the proposed manifest,
policy pin and lock digests. Run approval only with a digest you reviewed.
Each invocation independently verifies the current tree and candidate.
A missing or stale lock, an incompatible target, a different review or
an existing destination prevents publication. A successful approval
returns `published: true`. The output is a fresh source project with the
declared application files, canonical manifest, selected package files,
policy pins when applicable and new lock. Extra assets, settings and the
original lock remain in the original directory.

## Prepare reviews for multiple consumers

The [offline proposal workflow](../scripts/package_proposals/README.md)
uses a pinned release and a separate, time-limited consent index. It finds
direct and transitive consumers, prepares a fresh locked Project and runs
its interpreter tests before placing each successful draft in a private
outbox. A refusal in one consumer leaves the others available for review.
This workflow has no outbound delivery or merge command.

## Bounds and trust

- The catalog is compact UTF-8 JSON with ordered fields `schema`, `issued`,
  `expires`, `packages` and, when nonempty, [`commands`](PACKAGE-COMMANDS-V1.md).
  Its schema is `semaprax.source-catalog.v1`. Library installs ignore commands.
  The pin is `sha256:` plus the lowercase digest of the exact
  `index.json` bytes. Times are caller-supplied Unix seconds with
  `issued <= at < expires` and a maximum seven-day window.
- At most 64 entries appear in byte order by package and version string.
  Each entry contains `package`, `version`, `digest`, `bytes`, `requires`
  and `minimum_compiler`. An object name is its raw digest without the
  prefix plus `.json`. A package's internal subject digest uses a separate
  domain. In a consumer, the first 16 hex digits form a directory
  under `vendor/` and the remaining 48 form the filename stem. This keeps
  every path segment within the portable limit. Search uses a case-sensitive substring and only inspects the index.
- Installation verifies exact bytes, [Subject v3, v4, v5 or v6](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md)
  and its embedded report before following any dependency. Only the exact
  root and versions of reachable dependencies are read. The [resolver](OFFLINE-PACKAGE-RESOLVER-V2.md)
  checks requirements and capability policy for each declared target.
  Without a target table it checks native64 and wasm32. The selected
  coordinates must agree. Each object is bounded at 16 MiB, the index at
  1 MiB and the subjects together at 64 MiB.
- The [mirror transport](PACKAGE-REGISTRY-MIRROR-TRANSPORT-V1.md)
  restricts network requests to the explicit origin. This route imports
  source only. The operator pin carries no publisher proof, rolling
  checkpoint, revocation feed or [Registry v3 artifact authority](PACKAGE-REGISTRY-MIRROR-FLOW-V1.md).
  Offline lock verification says nothing about subsequent revocation. Use
  [package advisories](PACKAGE-ADVISORIES-V1.md) to audit a lock or to gate
  `install` and `update`.
- Staging requires Linux or an Apple host. Use ordinary directories without
  symlinks or parent traversal, a fresh destination outside the consumer
  and a user-owned destination parent without group or world write access.
  Exclude concurrent modification. The final rename provides one visibility
  boundary. A crash can leave a private stage, and stdout failure can occur
  after publication. Inspect the destination before retrying.
- `install` starts with one external root in a clean table project.
  `update` uses an existing locked table project and supports multiple
  roots within the four-package resolver limit. Both routes exclude Rust
  dependencies and law inputs. Each catalog can be a local directory or
  an explicitly authorized HTTPS origin. Apply the same trust and staging
  requirements to each update.

## Focused check

Run `SPX=/absolute/path/to/semaprax TMPDIR=/absolute/scratch python3 -IB scripts/test-source-registry.py -v`.
The fixture uses a real source provider and an independent consumer.
Also set `OPENSSL` to an absolute OpenSSL executable to run
[the loopback TLS test](../scripts/source_registry_tls.py) with disposable
certificates. It checks request paths, local and HTTPS lock equality, a
missing grant, wrong and default roots, a redirect, a changed subject
and expiry. Public service operation remains [#3825](https://github.com/wavect/semaprax/issues/3825).
