# Prepare downstream package reviews offline

Run [workflow.py](workflow.py) with Python 3.11 or newer on a Unix host.
It prepares a local review directory for each consenting consumer whose
verified dependency graph reaches the released package. Reviewers get the
candidate Project and a JSON record of both lock and manifest digests, every
dependency path, selected versions, capability changes and interpreter test
IDs. There is no remote delivery adapter, merge, package publication, signing,
billing or network access. A local draft grant cannot authorize those actions.

## Stage the inputs

Use a private working directory and a separate private outbox. Both must be
absolute canonical directories owned by the operator with mode 0700. Use a
trusted compiler. Keep these directories and their parents under operator
control. Avoid concurrent writers. The outbox lock coordinates cooperating
invocations. The final recheck and rename cannot exclude an uncooperative
writer across directory trees.

1. Copy the approved [source catalog](../../docs/PACKAGE-SOURCE-CATALOG-V1.md)
   to `$ROOT/catalog`. Obtain the catalog pin from a trusted release channel.
   For a transitive release include at least one unchanged direct root and
   the required intermediate subjects. Offer only the intended versions.
2. Stage each approved locked Project at `$ROOT/consumers/NAME`. Use a
   bounded export without Git metadata or secrets. The full tree is copied
   privately, including unrelated files. Only declared Project inputs enter
   the candidate. The originals are never passed to the compiler.
3. Compute each revision over the sorted relative names, directory markers
   and file digests. Have the consumer approve that revision for the release.
   An operator who maintains the consent list must authenticate the approvals
   independently and remove or disable withdrawn entries.

```sh
tool=scripts/package_proposals/workflow.py
python3 -IB "$tool" revision "$ROOT/consumers/shop"
```

Write `$ROOT/consent.json` in the following shape. Replace the illustrative
pins and Unix times. Use compact JSON with recursively sorted keys and one
final LF. Use a unique sorted list of one to eight consumers. Names start
with a lowercase ASCII letter, then up to 47 lowercase letters, digits,
underscores or hyphens. A false `local_draft` skips the tree entirely.

```json
{"consumers":[{"local_draft":true,"name":"shop","revision":"sha256:REVISION"}],"expires":2000,"issued":1000,"release":{"package":"vendor.base","pin":"sha256:CATALOG","version":"1.1.0"},"schema":"semaprax.consumer-consent.v1"}
```

## Prepare local drafts

Supply the trusted SHA-256 pin of that exact consent file independently.
The release argument must agree with the pinned selection. Never trust a
pin supplied by a release notification. The operator supplies a trusted
time within the consent and catalog windows. Both windows are at most
seven days. A pin authenticates bytes relative to the operator's choice.
It does not prove a publisher's identity or detect offline replay of a
withdrawn index if the operator keeps supplying its old pin and time.

```sh
python3 -IB "$tool" prepare --compiler "$SPX" --root "$ROOT" --outbox "$OUTBOX" \
  --pin "$CONSENT_PIN" --release vendor.base@1.1.0 --at "$AT" --allow-local-drafts
```

The compiler verifies the copied lock before discovery. Direct releases use
an exact package selection. For a transitive release the workflow reselects
an existing direct root at its locked version. The released package must
remain transitive and resolve to the requested digest. No downgrade,
same-version replacement or change to another direct package is accepted.
Other transitive dependencies may change within their requirements and
appear in the review. The workflow applies the compiler review digest only
inside disposable storage, verifies the candidate lock and runs Project
interpreter tests without host grants. It rechecks consent, the catalog pin,
the released object and the original revision immediately before delivery.

Read `$OUTBOX/DRAFT/proposal.json` beside `project/`. Each directory is
renamed into place separately. The key binds the consumer name, its input
revision and the exact released package, version and subject. Repeating the
request rechecks the inputs and prior candidate tree. It skips tests for
an existing draft. A prior receipt never grants approval. Removing a draft
also removes its local deduplication record. Keep the outbox private.

The `semaprax.package-proposals.v1` report lists each consumer in order.
Exit 0 covers prepared, already prepared, declined and unrelated rows.
Exit 1 indicates at least one refusal with its stage. Earlier successes
remain available. Exit 2 covers usage, authority and common input errors.
No report can grant a downstream repository write.

## Limits and checks

Each staged tree allows 256 entries, 12 directory levels, 17 MiB per file
and 72 MiB total. Links and special files are refused. Discovery allows 64
packages, eight packages per path and 64 paths per consumer. Compiler limits
may be lower. Each consumer gets at most 12 serial compiler invocations of
30 seconds each. There are zero paid calls. Test dependency tables, Rust
inputs, law inputs and updates requiring a separate cooldown index are
outside this workflow.

```sh
python3 -IB scripts/package_proposals/test_population.py
SPX="$SPX" TMPDIR="$TMPDIR" python3 -IB scripts/package_proposals/test_workflow.py
```

The live test uses two local consumers of a versioned leaf. The diamond's
two roots declare the shared dependency in compiler-replayed Subject-v3
metadata created by [the fixture](fixtures.py). The consumer calls the leaf.
The roots do not import it in their own bodies. The separate [author test](../test-package-project.py)
uses genuine imports through [locked library publication](../../docs/PACKAGE-PUBLISH-V1.md#publish-a-locked-library).
Those releases pin the tested leaf, so they cannot model a range-only update.
These fixtures provide no independent adoption or hosted delivery evidence.
