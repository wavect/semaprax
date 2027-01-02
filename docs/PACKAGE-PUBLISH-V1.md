# Publish a source package locally

Audience: package authors and operators of a private package store.

Status: local host script with a focused fixture. No public registry is
deployed, and nothing here is signed. Hosted operation remains open in
[#3825](https://github.com/wavect/semaprax/issues/3825).

[`scripts/package-publish.py`](../scripts/package-publish.py) adds the author
side of the [source catalog](PACKAGE-SOURCE-CATALOG-V1.md). It authorizes a
namespace, runs the package's checks, records an immutable version and emits
a catalog that `semaprax package install` accepts. It needs Python 3.10 or
later on Linux or macOS and an explicit compiler path.

## Create a store

The operator grants each namespace to the SHA-256 digest of a credential
file. The author keeps the file, with mode 0600. Create both in a directory
that only you can write.

```sh
(umask 077; head -c 32 /dev/urandom > acme.token)
TOKEN=$(shasum -a 256 acme.token | cut -d ' ' -f 1)
python3 -IB scripts/package-publish.py init --store store --grant "acme=sha256:$TOKEN"
```

A grant for `acme` covers `acme` and every name below `acme.`. It does not
cover `acmetools`. Grants cannot overlap, and `std` is reserved.

### Add a namespace or replace a credential

The operator can add a namespace to an existing store. `TOKEN` holds the
digest of the new author's credential file, computed as above.

```sh
python3 -IB scripts/package-publish.py grant --store store \
  --namespace beta --digest "sha256:$TOKEN"
```

If a credential is lost or exposed, replace it. Name the digest the namespace
holds now, which `authority.json` in the store lists.

```sh
python3 -IB scripts/package-publish.py grant --store store \
  --namespace acme --digest "sha256:$NEW" --replaces "sha256:$OLD"
```

| Request | Result |
| --- | --- |
| New namespace | `granted`. Refused if it overlaps another grant. |
| Granted namespace with its current digest | `already-granted`. Safe to retry after a lost reply. |
| Granted namespace without `--replaces` | Refused |
| `--replaces` differs from the current digest | Refused, so a delayed request cannot undo a later replacement |

The old credential stops working once the command succeeds. Publication and
revocation check the credential again under the store lock before they write
a record, so a publication whose checks are still running is refused too.

Existing releases keep their records and bytes, and the new credential can
retry or revoke them. **Replacement does not withdraw anything published with
the exposed credential.** Review the namespace's releases and
[revoke](#revoke) any you do not recognize. The store keeps no history of
grants and does not record which credential published a release. Grants
cannot be removed. To stop publication in a namespace, replace its digest
with one for a credential that only the operator holds.

## Inspect a package before publication

For one self-contained source package, run either command from the repository
root. The first prints a review for people. The second emits JSON for tools.
Neither needs a credential, store or working C toolchain.

```sh
python3 -IB scripts/package-publish.py quality --compiler "$SPX" --source math.spx --target native
"$SPX" package quality math.spx --target wasm --json
```

The Python command also accepts `--json`. A successful inspection returns
exit code zero even when it finds a blocker. Read `decision` in
`semaprax.package-quality.v1`. A source or inspection error exits nonzero
without a usable decision. The report binds the exact input SHA-256, canonical
revision, package name and requested target. Byte ranges are zero-based and
end-exclusive in the supplied source. The logical filename is `package.spx`.

| Decision | Meaning |
| --- | --- |
| `refuse` | The selected build emitter rejected the program. |
| `unavailable` | Evidence is incomplete. Examples include an unproven projection, omitted sites, no admitted export, or an emitter that accepted only a subset while other declarations were refused. |
| `warn` | The compiler found a possible growing copy with otherwise available evidence. |
| `pass` | Both target checks admitted the program, the export inventory is proven and no checked prepend site was found. |

The [package projection](PACKAGE-REPORT-V2.md) and
[emitter explanation](BACKEND-BLOCKERS-V1.md) are separate observations.
`native` requests C11 and `wasm` requests Core Wasm. Neither inspects the final
consumer's Web export restrictions, host imports, linker or deployment.
For example, a scalar Web consumer can call a helper that
[builds text locally](WASM-SCALAR-EXPORTS-V1.md#local-text-builders) and returns
its length. A helper taking or returning text still fails with `SPX-W115`.
Check the linked project to see which signatures its consumer can use.
The report grants no capabilities and runs no package test or entry point.

`groups` counts reported refusals by diagnostic code. `blockers` preserves
the emitter's locations and entry paths. `first_blockers` lists one shortest
path from each affected admitted export to a reported declaration refusal,
following direct calls in checked bodies and contracts. A module-level
refusal has no invented declaration path. Dynamic calls and closure bodies
can hide paths. The report budgets 256 KiB of path IDs, 1 MiB for the
emitter explanation, 64 warning sites and 2 MiB for the whole JSON object.
Check the three `omitted_*` counts.

The [prepend check](LINT-V1.md#repeated-text-prepends) tracks resolved bindings
through loops and direct recursion. It cannot infer trip counts. A bounded
prepend can be intentional and a quiet report does not establish linear
cost. See [the paired measurements](../benchmarks/cross-language-v1/ailang/prepends/README.md#package-quality-check).

To require a pass, append `--quality-target native` or
`--quality-target wasm` to the publish command below. After authorization,
the publisher checks a private copy of the exact source bytes held for tests
and publication. A non-pass or inspection error stops before tests or store
changes, even on a retry. The ordinary publication tests still run for a new
release after a pass. Existing releases and receipts are unchanged.


## Publish

The package name is the source file's module name. The file needs at least one
[`test_` case](PROJECT-TEST-CASES-V1.md) or law.

```sh
python3 -IB scripts/package-publish.py publish --store store \
  --compiler /absolute/path/to/semaprax --token-file acme.token \
  --package acme.math --version 1.0.0 --source math.spx
```

The script copies the source to private scratch and runs `semaprax test`,
`package subject` and a one-entry `package catalog` on that copy. A compile
error, a failed test, a contract violated during a test or a missing test
stops publication. So does a module name that differs from `--package`. The
store is unchanged after any of these.

| Repeated request | Result |
| --- | --- |
| Same version and source | `already-published` with the original record. Safe to retry after a lost reply. |
| Same version, other source | Refused. Use a new version. |
| Revoked version | Refused, even with the original source. |

Publishing the release record without replacement is the commit. An attempt
that stops earlier can leave an unused object, which a retry reuses. Publication
requires hard links within the store filesystem.

### Require generated property checks

A named test covers the inputs its author chose. Add `--require-properties`
to also [sample every postcondition](PROPERTY-TESTS-V1.md) before publication.
The option applies to `publish` with one source file and no dependencies.
Save this module as `math.spx`.

```semaprax
module acme.math;

@id("acme.math.magnitude")
fn magnitude(x: i64) -> i64
    requires -1000 <= x && x <= 1000
    ensures result >= 0
{
    if x < 0 { 0 - x } else { x }
}

@id("acme.math.test_magnitude")
fn test_magnitude() -> i64
{
    if magnitude(3) == 3 { 0 } else { 1 }
}

@id("acme.math.main")
fn main() -> i64
{
    0
}
```

```sh
python3 -IB scripts/package-publish.py publish --store store \
  --compiler "$SPX" --token-file acme.token \
  --package acme.math --version 1.0.0 --source math.spx \
  --require-properties
```

If the body of `magnitude` were just `x`, the named test would still pass.
Any negative sample would violate `result >= 0`, so the publisher would
refuse the release.

The publisher runs these two commands on its private copy of the source.
The seed and case limit are fixed and cannot be changed from the command line.

```sh
semaprax test package.spx --json
semaprax properties package.spx --strict --brief --seed 7 --max-cases 64
```

All of the following must hold.

- At least one named `test_` case ran and every reported test passed. A law
  alone does not meet this requirement.
- At least one function or law has an `ensures` clause. Each one that does
  has at least one sample that met `requires` and satisfied its postconditions.
- The property report has no counterexample, deferred function, runtime
  failure or truncation.
- The source copy and the compiler are unchanged after the checks.

The policy is stricter than `--strict` about runtime failures. An integer
overflow in any sample refuses the release. Give integer parameters literal
bounds at both ends, as above, to keep [the sample domain](PROPERTY-TESTS-V1.md#sample-domain)
inside the range the function supports. Choose bounds that describe the real
contract. Narrowing them just to pass hides the failing inputs.
A [deferred function](PROPERTY-TESTS-V1.md#admission-and-evaluation-model),
such as a generic one or one with effects, also refuses the whole package.

| Example | Result with `--require-properties` |
| --- | --- |
| The named test passes and a generated input violates `ensures` | Refused |
| No function or law has an `ensures` clause | Refused, because no property was checked |
| `requires` filters out every sample of a function with `ensures` | Refused |
| The source copy or compiler changes during the checks | Refused |

A refusal exits 1, prints no receipt and creates no release record.

#### Read the evidence

The release record and the receipt gain a `checks` member. The values below
are illustrative.

```json
{
  "schema": "semaprax.publish-checks.v1",
  "tests": 1,
  "properties": 64,
  "test_report": "sha256:…",
  "property_report": "sha256:…",
  "seed": 7,
  "max_cases": 64
}
```

`tests` counts distinct passing named test IDs. `properties` counts samples that satisfied
all postconditions, summed over the functions and laws that have any. It is
not a number of distinct properties. Functions without `ensures` add nothing.

The same record holds the SHA-256 digests of the source, subject and compiler.
Together with the two report digests, they tie the evidence to one release.
The store keeps only the digests. To inspect a report, save
the released source as `package.spx` and repeat the commands in its directory
with the recorded compiler.

#### Retry or upgrade a release

| Existing release with the same source | Request | Result |
| --- | --- | --- |
| Has `checks` | With `--require-properties` | The same compiler returns `already-published` with the original record. A different compiler is refused. |
| Has no `checks` | With `--require-properties` | Refused. Publish a new version with the option. |
| Has `checks` | Without the option | `already-published` with the original record, including `checks`. |
| Has no `checks` | Without the option | `already-published`, as before. |

A release is immutable, so evidence cannot be added to it later. Changed
source and revoked versions are refused with or without the option.

#### What the evidence does not show

- Sampling is not proof. An input outside the samples can still violate a
  postcondition, and a weak postcondition can pass while the code is wrong.
- The checks run in the compiler's reference evaluation. They do not test
  native or Wasm output.
- `checks` is an unsigned statement in the local store. Anyone who can write
  the store can forge it. The catalog does not carry it, so a consumer who
  installs from a catalog does not see which policy was used.
- The option does not accept locked multi-package inputs. Hosted signing
  remains open in [#3825](https://github.com/wavect/semaprax/issues/3825).

### Require contract proofs

Sampling can miss the one input that breaks a postcondition. Add
`--require-proof` with the absolute path of a trusted Python that has
`z3-solver==5.5.0.0` to also require a
[whole-module proof](../scripts/graph_review/VERIFY-CONTRACTS.md#use-the-compiler-command).
The option applies to `publish` only and implies `--require-properties`.
[Set up the solver](SOLVER-SETUP.md) first, then save this module as
`packed.spx`.

```semaprax
module acme.packed;

@id("acme.packed.pack")
fn pack(high: i64, low: i64) -> i64
    requires 0 <= high && high <= 255
    requires 0 <= low && low <= 255
    ensures result == high * 256 + low
{
    i64_bit_or(i64_shl(high, 8), low)
}

@id("acme.packed.test_pack")
fn test_pack() -> i64
    ensures result == 0
{
    if pack(18, 52) == 4660 { 0 } else { 1 }
}

@id("acme.packed.main")
fn main() -> i64
    ensures result == 0
{
    0
}
```

```sh
"$SPX" fmt packed.spx
python3 -IB scripts/package-publish.py publish --store store \
  --compiler "$SPX" --token-file acme.token \
  --package acme.packed --version 1.0.0 --source packed.spx \
  --require-proof /absolute/path/to/python
```

Suppose the body returned a wrong value only for `pack(173, 94)`. The named
test would pass and 64 samples could miss that pair. The proof considers all
65,536 admitted pairs, so it cannot succeed for that body.

After the property checks, the publisher runs this command on the same
private copy, with its own private directory as `WORK`.

```sh
semaprax verify --contracts package.spx --solver /absolute/path/to/python --scratch WORK --full
```

#### What the proof admits

The held file must match the canonical text shipped in the package byte for byte.
The verifier and subject must also agree on the graph revision.

Every function must have an explicit `@id` and at least one `ensures` clause,
including `main` and each named test. The report must use the `calls` engine,
mark every function `proved` and list exactly the stable IDs in the property
report. That engine handles pure scalar functions whose calls form no cycle.
Its [size and solver limits](../scripts/graph_review/CALL_PROOF.md#limits)
also apply.

| Input or result | Outcome |
| --- | --- |
| A function has no `ensures` clause or no explicit `@id` | Refused |
| A postcondition is false for an admitted input | Refused |
| The solver times out or cannot decide | Refused |
| The module has a generic template, a variant, recursion or a countdown proved by the loop engine | Refused |
| The source, compiler or solver changes during the run | Refused |

There is no partial scope and no option that accepts a saved report. A
refusal creates no release record and prints no receipt.

#### Read the proof record

The release record and the receipt gain a `proof` member beside `checks`. A
release never has `proof` without `checks`. The digests below are elided.

```json
{
  "schema": "semaprax.publish-proof.v1",
  "functions": 3,
  "report": "sha256:…",
  "graph": "sha256:…",
  "python": "sha256:…",
  "solver": "sha256:…"
}
```

| Field | Value |
| --- | --- |
| `functions` | Number of proved functions, including `main` and tests |
| `report` | Digest of the full report bytes, including the final newline |
| `graph` | Digest of the semantic graph that was checked |
| `python` | Digest of the Python executable |
| `solver` | Digest of the report's `tools.solver` object as compact JSON with sorted keys and a final newline |

The source and compiler digests are in the same release record. To reproduce
the evidence, save the released source as `package.spx`. Use the recorded
compiler with the same Python and solver files, then compare these digests
with `report` and `solver`.

```sh
"$SPX" verify --contracts package.spx --solver "$PYTHON" --scratch "$TMPDIR" --full > report.json
shasum -a 256 report.json
jq -cS .tools.solver report.json | shasum -a 256
```

#### Retry a proved release

These rows cover an existing release with the same source.

| Existing release | Request | Result |
| --- | --- | --- |
| Has `proof` | With `--require-proof` | The tests, samples and proof run again. The original record returns only if the compiler, `checks` and `proof` are all identical. |
| Has only `checks`, or neither | With `--require-proof` | Refused with an error containing `without required proof`. Publish a new version. |
| Has `proof` | With `--require-properties` only | The same compiler returns the original record, including `proof`. A different compiler is refused. |
| Has `proof` | With neither option | The original record returns, including `proof`, whichever compiler is used. |

Keep the compiler, Python and solver installation for as long as you may need
a proof retry. Replacing any of them changes a recorded digest, so the retry
is refused. A slower or busier machine can also exhaust a solver time limit.
A refused retry leaves the existing release unchanged.

#### What the proof relies on

- The selected Python and its native solver library run with your operating
  system privileges. They can read the credential file and write the store.
  Choose them as carefully as the compiler. Recorded digests identify these
  files but do not make them safe.
- The result trusts the compiler's graph, the checker's translation to solver
  terms and Z3. It does not cover native or Wasm output, or limits on time,
  stack and memory.
- A proof covers the clauses as written. A weak postcondition can be proved
  while the code is wrong, and a narrow `requires` leaves other inputs
  unchecked.
- `proof` is unsigned and absent from the catalog, like `checks`. For a library
  with locked providers, use a [linked entry proof](#require-a-linked-entry-proof).
  Hosted signing is separate work.

## Publish a locked library

Use `publish-project` for a pure scalar library that imports functions from
packages already released in the same store. The full dependency tree may
contain up to three distinct packages besides the library you publish.
The package name must equal the entry module. Supply a package version, a
canonical entry source and one canonical test module with a named test.
List the same function IDs in the entry's `export v1` block and the manifest's
`[exports]` web list. Import and use each direct dependency in the entry.
Keep credentials, unrelated files and scratch outside the project.

Install the dependencies into the producer and verify its lock. With the
example grant above, review an existing library named `acme.stats` as follows.

```sh
"$SPX" lock stats --verify
"$SPX" package subject --project stats > stats.subject.json
python3 -IB scripts/package-publish.py publish-project --store store \
  --compiler "$SPX" --token-file acme.token --package acme.stats \
  --version 1.0.0 --project stats
```

The subject command only inspects locked inputs. The publisher also runs the
author tests and replays a catalog with the exact dependency objects. Review
the reported ranges, selected objects, minimum compiler, targets and empty
capabilities. Repeat the last command with `--approve sha256:…` using the
returned `review` value. For a new release this repeats the checks and binds
the decision to the project tree, compiler digest, namespace, coordinate and
release contents. An identical published tree returns its stored receipt.
Publish a new library version to change a tested dependency.

**Both source modules, including tests, and all input subjects are distributed.**
Test dependencies, dependency policy, Rust bindings, effects and host
authority are outside this workflow.

### Require a linked entry proof

Passing author tests do not show that the library and the pinned provider
bodies meet their contracts together. Add `--require-entry-proof` with the
absolute path of a trusted Python that has `z3-solver==5.5.0.0` to
[verify the linked entry](../scripts/graph_review/VERIFY-CONTRACTS.md#verify-a-locked-dependency)
as well. [Set up the solver](SOLVER-SETUP.md) first. The option applies only
to `publish-project`.

The library must import its providers directly and produce a
[v5 subject](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v5-locked-producers).
A library over other locked libraries is refused under this option, and so is
a generic function in the linked entry. The report must use the `calls`
engine, which handles pure scalar functions whose calls form no cycle. Its
[size and solver limits](../scripts/graph_review/CALL_PROOF.md#limits) apply.

Suppose `acme.base` exports this function.

```semaprax
@id("acme.base.value")
fn value(x: i64) -> i64
    requires 0 <= x && x <= 1000
    ensures result == x * 2
{
    x * 2
}
```

The entry of `acme.stats` can use the same local name with its own stable ID.

```semaprax
module acme.stats;
use function @id("acme.base.value") from acme.base as base_value;

export v1 {
    function "acme.stats.value";
    effects {}
}

@id("acme.stats.value")
fn value(x: i64) -> i64
    requires 0 <= x && x <= 1000
    ensures result == x * 2 + 1
{
    base_value(x) + 1
}

@id("acme.stats.main")
fn main() -> i64
    ensures result == 1
{
    value(0)
}
```

Review the library, then approve it with the same option and Python.

```sh
set -- --store store --compiler "$SPX" --token-file acme.token \
  --package acme.stats --version 1.0.0 --project stats \
  --require-entry-proof /absolute/path/to/python
python3 -IB scripts/package-publish.py publish-project "$@" > review.json
python3 -IB scripts/package-publish.py publish-project "$@" \
  --approve "$(jq -r .review review.json)"
```

Read `entry_proof.functions` in the review before approving. Each step runs
the named tests and then this command on a private copy of the project,
with a private directory as `WORK`.

```sh
semaprax verify --contracts project/semaprax.toml --solver /absolute/path/to/python \
  --scratch WORK --exercise --strict-coverage --full
```

The verifier proves the contracts of the linked functions, including the
provider bodies they call. It then runs selected inputs through the
interpreter and compares each result with the predicted value. Every linked
function needs an explicit `@id`, an `ensures` clause and at least one
completed case. The default budget of 32 cases also limits the entry to 32
functions.

| Condition | Result |
| --- | --- |
| A contract is refuted or cannot be decided | Refused |
| A linked function has no `ensures` clause or no completed case | Refused |
| The lock is stale or a pinned dependency's bytes changed | Refused |
| The project, compiler, solver or evidence differs from the approved review | Refused. Review again. |

#### Read the covered scope

The release record and the receipt gain an `entry_proof` member. It never
appears beside `checks` or `proof`, which describe single-file releases.
The values below are illustrative.

```json
{
  "schema": "semaprax.publish-entry-proof.v1",
  "functions": ["acme.base.value", "acme.stats.main", "acme.stats.value"],
  "cases": 12,
  "tests": 1,
  "report": "sha256:…",
  "test_report": "sha256:…",
  "python": "sha256:…",
  "solver": "sha256:…"
}
```

| Field | Value |
| --- | --- |
| `functions` | Sorted stable IDs of the covered functions. This is the exact scope of the proof. |
| `cases` | Number of interpreter cases run |
| `tests` | Number of named tests that passed |
| `report` | Digest of the full verification report |
| `test_report` | Digest of the named test report |
| `python`, `solver` | Digests identifying the selected Python executable and its solver files |

Both functions above are spelled `value`. The IDs show that each was checked.
An ID missing from `functions` has no proof in this release. That applies to
exports outside the linked entry, test modules and a provider's own `main`.
The linker can retain a function that `main` never calls. Check the listed IDs
for the exact scope of the proof.

The `review` digest covers this record together with the project tree,
compiler, pinned inputs and release contents. An approval from a review
without the option cannot be used with it.

#### Retry an entry-proved release

These rows cover an existing release with the same project tree.

| Existing release | Request | Result |
| --- | --- | --- |
| Has `entry_proof` | With `--require-entry-proof` | The tests, proof and exercises run again. The original receipt returns only if the new record is identical. |
| Has no `entry_proof` | With `--require-entry-proof` | Refused with an error containing `without required entry proof`. Publish a new version. |
| Has `entry_proof` | Without the option | The original receipt returns, including `entry_proof`. |

The second row also applies when another publisher commits the weaker release
while the checks are running. Keep the compiler, Python and solver
installation for later proof retries. Replacing one changes the evidence and
the retry is refused. The existing release stays unchanged.

#### What the entry proof does not show

- The proof covers the contracts as written. A weak `ensures` can hold for
  wrong code, and a narrow `requires` leaves other inputs unchecked.
- The exercises sample inputs in the interpreter. They do not test native or
  Wasm output and add nothing to the proof.
- The result trusts the compiler's graph and linker, the translation to solver
  terms and Z3. It sets no bound on time, stack or memory.
- The selected Python and solver run with your operating system privileges.
  Recorded digests identify them but do not make them safe.
- `entry_proof` is an unsigned statement in the local store. Anyone who can
  write the store can forge it, and the catalog does not carry it. It covers
  this library with its pinned inputs, not a consumer's use of it.

### Publish a library over other libraries

Suppose `framework` imports `left` and `right`, and both libraries use
`base`. Publish `base` first, then each library against the same tested
release. Install the two libraries in the framework project. Keep only
`left` and `right` in its direct dependencies. The installer records
all three inputs in the lock. Follow the same review and approval steps
above. The [v6 subject](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v6-nested-producers)
stores the shared package once. Review each input's exact digest and
its direct dependency names in `requires`.

The publisher checks all selected releases against its live store again
before publication and snapshot export. A revoked shared input blocks
both by default. An operator can
[export the unaffected releases](#export-around-blocked-releases) without
waiting for the dependents. To change the shared release, review and republish every dependent
library with the same new selection before publishing the next framework.
Two incompatible selections cannot be combined, even when both versions
fit an authored range. Consumers install just the framework and receive
its tested dependencies through the ordinary catalog workflow.

## Publish a data package

Use a data package for a small table, template or locale file that must
travel with the application. After [creating the store](#create-a-store),
declare the whole inventory in `tables/assets.json`. This example contains
the three UTF-8 bytes of `abc`.

```sh
mkdir -p tables/assets
printf abc > tables/assets/alphabet.bin
cat > tables/assets.json <<'JSON'
{
  "schema": "semaprax.package-assets.v1",
  "assets": [{
    "name": "letters",
    "file": "alphabet.bin",
    "bytes": 3,
    "sha256": "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
  }]
}
JSON
python3 -IB scripts/package-publish.py publish-assets --store store \
  --compiler "$SPX" --token-file acme.token --package acme.tables \
  --version 1.0.0 --project tables
```

[Install](#release-a-catalog-and-install) `acme.tables@1.0.0` using the
catalog pin. Import just the accessors the consumer needs.

```semaprax
module app;
use function @id("acme.tables.asset_letters_len") from acme.tables as count;
use function @id("acme.tables.asset_letters_byte") from acme.tables as at;
@id("app.main")
fn main() -> i64 { if count() == 3 { at(1) } else { -1 } }
```

The program returns 98. Indexing starts at zero and returns an i64 in
0–255, or -1 outside the file. The compiler embeds the data as signed
little-endian words in pure source. The length function binds the byte count
to a local named with the SHA-256 digest. These facts survive canonical
formatting and are covered by the subject and the consumer's package lock.
A missing or changed vendored subject stops execution even when another
version is installed. No file, network, process or home access occurs at
lookup. **All declared bytes are public to package recipients**, including
unimported assets. Use separate packages for separate audiences.

The author selects a trusted project location. The reader opens the project
directory, `assets.json`, `assets/` and its immediate files without following
links. It rejects hard-linked files, unexpected directory entries and changes
observed during the read. The publisher checks the logical inventory again
after compiler verification. Use an author-controlled directory throughout.
Local filenames are absent from the subject.

- Use the exact JSON keys above, once each, in a UTF-8 manifest of at most
  32 KiB. List 1–16 logical names in strict ascending order. Names match
  `[a-z][a-z0-9_]{0,31}`. Package segments match `[a-z][a-z0-9_]*` and
  generated stable IDs must fit 128 bytes.
- Each filename is a single NFC component of at most 128 UTF-8 bytes. Omit
  control characters, slashes, backslashes, colons, leading dots and trailing
  dots or spaces. Names must remain distinct after Unicode case folding.
- The input limits are 4,096 bytes per entry and 8,192 in total. The
  ordinary compiler budgets also apply. Publication requires available
  native64 and wasm32 projections. After the [native projection
  fix](PACKAGE-REPORT-V2.md#native-projection-cost), a 4,096-byte table
  passed both subject projections locally. The end-to-end consumer test
  below covers 265 bytes. Check the intended consumer on each target.

### Local asset measurements

In [the locked consumer test](../scripts/test-package-publish.py), the same
application reads every byte, multiplies it by its one-based position and
sums the products. Both versions ran after deleting the producer and catalog.

| Input bytes | Subject bytes | Web app.wasm bytes | Sum on interpreter, native and Chromium |
| ---: | ---: | ---: | ---: |
| 0 | 3,674 | 769 | 0 |
| 265 | 4,795 | 2,075 | 5,922,039 |

In local headless Chromium 151.0.7922.34 the median warm instantiation
time rounded to 0.1 ms in both cases. The [browser probe](../scripts/test-package-assets.cjs)
times nine instantiations with resident bytes after one warm-up, excluding
module loading and the first call. Timer resolution limits this comparison.
Set `SEMAPRAX_PLAYWRIGHT` to an installed Playwright module with Chromium
available to include the browser check. With the compiler and scratch
directory configured as below, run these checks individually.

```sh
python3 -IB scripts/test-package-asset-inputs.py
python3 -IB scripts/test-package-publish.py PackagePublish.test_locked_assets
```

## Select extensions from a locked Project

Use [package-extensions.py](../scripts/package-extensions.py) when several
independently published libraries implement the same application hook.
This first contract accepts two i64 values and returns one i64. Each call
passes the application value and the chosen configuration. The application
can query a slot before invoking it. Unregistered slots return the input
unchanged.

### Set up once

Copy [the empty registry](../scripts/package_proposals/extensions.spx) to
`src/extensions.spx` and include it in the manifest's sorted source list.
Leave that file to the generator. Import the registry in your application.

```semaprax
module consumer.app;
use function @id("app.extensions.dispatch") from app.extensions as dispatch;
use function @id("app.extensions.registered") from app.extensions as registered;
@id("consumer.main")
fn main() -> i64 { if registered(1) { dispatch(1, 10) } else { 10 } }
```

[Install the providers](PACKAGE-SOURCE-CATALOG-V1.md) as direct dependencies
and verify the lock. A pure library can expose, for example,
`@id("vendor.left.apply") fn apply(value: i64, config: i64) -> i64 { value + config }`.
Use a versioned package with a declared test. No package becomes an active
extension just because it is installed.

### Review a selection

Keep the selection and output outside the input directory. Start with a
private staged copy of a consumer named `ready`. Every file in it will be
copied, including unrelated assets. Exclude credentials and Git metadata.
Use absolute paths to a trusted compiler and private scratch directory.

```sh
cat > selection.json <<'JSON'
{
  "schema": "semaprax.extensions.v1",
  "hooks": [
    {"slot": 1, "package": "vendor.left", "version": "1.0.0",
     "id": "vendor.left.apply", "config": 2}
  ]
}
JSON
tool=scripts/package-extensions.py
python3 -IB "$tool" --compiler "$SPX" --project ready \
  --selection selection.json > review.json
```

Review `previous` and `hooks`. The latter lists the selected IDs, versions,
subject digests, signatures, slots, configuration, effects and capabilities.
The receipt also binds the compiler, original and candidate trees, selection
bytes, generated module and locks. To adopt that exact review, supply its
`review` digest. The destination must be absent.

```sh
python3 -IB "$tool" --compiler "$SPX" --project ready \
  --selection selection.json --approve "$(jq -r .review review.json)" --out next
"$SPX" run next
"$SPX" package inspect next --json
"$SPX" graph --joined next
```

Here the result is 12. To replace a provider, choose another installed
version and ID, then review again using `next` as input and a fresh output.
For removal, delete the slot from the list. An empty list restores the
placeholder. The checked source uses ordinary imports and scalar dispatch.
No plugin loader, shell, publisher or network service runs during dispatch.

### Bounds and trust

- The selection is unique-key UTF-8 JSON up to 32 KiB. Supply exactly the
  fields shown. Use up to 16 strictly increasing positive i64 slots and
  signed i64 configuration values. Package names and IDs use dot-separated
  lowercase segments matching `[a-z][a-z0-9_]*` and fit 128 bytes each.
  Each package and function pair can appear once.
- Pick exact `X.Y.Z` versions and exported two-argument i64 functions.
  The tool refuses providers with capabilities, effects, preconditions
  or a different signature. The compiler checks the generated calls and
  the tool compares the linked imports to the reviewed selection.
  A pure function may still fault or fail to terminate. The tool does
  not execute application code during review.
- Use Python 3.11 or later on a Unix host with a private output parent
  and no concurrent writers. The input snapshot admits up to 256 entries,
  17 MiB per file and 72 MiB total. It refuses links and special files.
  The tool reconstructs the previous generated module and refuses manual
  edits. A digest identifies a review. The operator controls who may
  approve and use that output. Review package updates separately.
- The [input checks](../scripts/test-extension-inputs.py) exercise the
  schema and permission refusals. The [install test](../scripts/test-package-publish.py)
  adds, replaces and removes slots, changes locked inputs and attempts stale
  approvals. Run `PackagePublish.test_locked_extension_registry` with
  the browser setup described in the data package section.


On macOS arm64 with the v0.16.0 development compiler, the generated and
handwritten versions both returned 3,036 on the interpreter, native code
and offline Chromium. Both native binaries occupied 33,432 bytes. The
generated module used 658 source bytes including its selection record and
799 Wasm bytes, compared with 421 and 782 for the handwritten version.
Both warmed browser instantiation medians rounded to 0.1 ms. These are local
results for two slots. When formatting a generated module outside its
Project, use `fmt --explicit` to retain the Project spelling (#4122).

## Release a catalog and install

```sh
now=$(date +%s)
python3 -IB scripts/package-publish.py snapshot --store store \
  --compiler /absolute/path/to/semaprax --out catalog \
  --issued "$now" --expires "$((now + 86400))"
```

Give consumers the `catalog` directory and, through a separate trusted
channel, the printed `pin`. They follow
[find and install](PACKAGE-SOURCE-CATALOG-V1.md#find-and-install) and need
neither the store nor a credential.

## Revoke

```sh
python3 -IB scripts/package-publish.py revoke --store store \
  --token-file acme.token --package acme.math --version 1.0.0 \
  --reason "wrong rounding"
```

Revocation is permanent. Later snapshots omit the version. Run `snapshot`
with a new output directory and distribute the new pin. An older pin still
installs the version until that catalog expires, so choose a short window.
Existing installations keep working and receive no notice.

### Export around blocked releases

A live release that pins a revoked input is **blocked**. By default one
blocked release refuses the whole snapshot. To distribute a revocation before
the authors of its dependents have acted, export the remaining releases.

```sh
now=$(date +%s)
python3 -IB scripts/package-publish.py snapshot --store store \
  --compiler /absolute/path/to/semaprax --out catalog-after-revocation \
  --issued "$now" --expires "$((now + 86400))" --exclude-blocked
```

The catalog omits every revoked release and every release that pins one,
directly or through another library. Each release it holds has all its pinned
inputs there too. The receipt keeps the two cases apart. `revoked` and
`blocked` are counts, and `excluded` lists each omitted release in file name
order.

| `status` | Meaning | Further fields |
|---|---|---|
| `revoked` | The namespace holder withdrew this version. This is permanent. | `reason` from the revocation record |
| `blocked` | The release is live but was built with a revoked input. | `revoked_inputs`, each with a `coordinate` and a `dependency` of `direct` or `transitive` |

Read the receipt before you distribute the pin. Consumers cannot install or
update to an omitted version from the new catalog, and the catalog itself does
not say what was left out.

**Exclusion is a property of one export.** It writes nothing to the store, needs
no credential and revokes nothing. Each snapshot works it out again. Because
revocation is permanent and a release keeps its exact inputs, a blocked version
stays blocked. Its author restores the package by publishing a new version
built with a live input. That version then enters later snapshots, and the
blocked one still needs `--exclude-blocked` or its own revocation. Authors
should revoke a version only if they want to withdraw it themselves.

The option does not skip damaged packages. It checks the record, object and
pins of every release, including revoked and blocked ones, and that each
revocation has its release. Any missing, changed or inconsistent entry refuses
the export and creates no catalog. So does a store with no release left to
export.

## Limits

- The credential check guards against mistakes between cooperating authors.
  Anyone who can write the store directory can bypass it. A hosted service
  would have to enforce it at its own boundary. The store, its ancestors and
  scratch must be trusted against concurrent modification for the entire
  operation; link and ownership checks do not isolate a same-user writer.
  The store and its three subdirectories must be owned and not group- or
  world-writable. `grant` and `init` need that write access and no credential.
- Records are unsigned. The pin authenticates a catalog's bytes. It does not
  prove who published them. [Registry v3](PACKAGE-REGISTRY-HOST-V2.md) is a
  separate signed route that this script does not use.
- Tests show only the cases they run. Publication does not measure coverage.
  [Required property checks](#require-generated-property-checks) add a fixed
  set of samples. Contracts are proved only with
  [`--require-proof`](#require-contract-proofs) for one file or
  [`--require-entry-proof`](#require-a-linked-entry-proof) for the functions
  listed in a locked library's record.
- Single-file `publish` includes the source tests and has no dependencies.
  For `publish-project`, the combined sources and input objects and the final
  encoded subject must each fit 4 MiB. Replay limits may reduce this further.
- Source is limited to 4 MiB and a subject to 16 MiB. A snapshot holds 1 to 64
  unrevoked releases. With `--exclude-blocked`, blocked releases do not count.
- The compiler you select is trusted. Its digest is recorded as information.

## Focused check

The grant and blocked-selection checks need neither a compiler nor the
variables below. They use a stub compiler, so they cover store rules and not
package validity.

```sh
python3 -IB scripts/test-package-authority.py -v
```

To check only the [export around blocked releases](#export-around-blocked-releases),
run its stub test and its compiler-backed test. The second publishes a
three-level chain and an unaffected library, revokes the shared release with
another credential, damages the store in turn and installs the unaffected
library from the copied catalog.

```sh
python3 -IB scripts/test-package-authority.py -v PackageAuthority.test_blocked_selection_is_closed_and_checked
SPX=/absolute/path/to/semaprax TMPDIR=/absolute/scratch python3 -IB scripts/test-package-project.py -v \
  PackageProject.test_blocked_releases_can_be_left_out_of_a_closed_catalog
```

The remaining checks run the real compiler.

```sh
SPX=/absolute/path/to/semaprax TMPDIR=/absolute/scratch python3 -IB scripts/test-package-publish.py -v
SPX=/absolute/path/to/semaprax TMPDIR=/absolute/scratch python3 -IB scripts/test-package-project.py -v
```

The nested framework test publishes two versions of a framework, each
over a pair of libraries sharing a leaf. It checks compatible updates,
conflicting selections, revocation and operation after both producer and
catalog deletion. The replay test checks altered objects and pins, a
cycle, an incompatible target, a future compiler and the byte limit.

The original project fixture publishes two libraries over the same package, verifies
the consumer after deleting the catalog and checks refusals and stale reviews.
The single-file fixture creates random credentials in scratch. It covers refused
publications, retry, a changed version, a simulated stop before the commit
and revocation. The consumer then installs from copied catalogs after all
producer state is deleted, and runs with the catalogs deleted too. This is
local evidence. The separate [loopback TLS test](PACKAGE-SOURCE-CATALOG-V1.md#focused-check)
covers HTTPS transport. Neither is evidence of a hosted service.
