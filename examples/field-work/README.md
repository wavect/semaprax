# Offline field work

Use the [generated capture screen](#record-and-sync-offline) for a worker
queue that reopens without a network. The earlier measurements below
use separate test drivers.

Six declared-input tests and a synthetic WebAssembly and server run passed
on macOS arm64 with Node 24.15.0 and optimized compiler digest `e0f1883049eb`.
The driver recorded 14 observations and synced eight entries over loopback
in 117 ms. The [browser regression](#run-the-browser-regression) passed
in headless Chromium 151.0.7922.34 on the same generated site and Wasm
package. The queue ran against the generated server and a separate
scripted receiver. There is no
installable mobile app, no device result and no field pilot.

The [keep-both conflict rule](#rules) passed the domain and synthetic workload
checks, including interrupted writes, stale decisions and a full queue. The
browser walkthrough also checks the conflict against a live loopback server.

A second run used development compiler `2a5b368b7df5` for the dashboard,
the updated server template and the same Wasm package. The driver recorded
14 observations and synced eight entries over loopback in 235 ms. The
comparison table, **Correct** action, stale comparison, role checks and
keyboard walkthrough passed in headless Chromium 151.0.7922.34.

With the [offline assignment snapshot](#offline-assignments), eight domain
tests passed and development compiler `eba04e67d805` built the Wasm package.
The Node driver reused the generated dashboard site and passed offline
capture, interrupted refresh, revocation and isolation checks on loopback.
The earlier sync stage recorded 14 observations and synced eight entries
in 166 ms. This run used synthetic device storage on macOS.

The [signed-in assignment scenario](#run-the-browser-regression) passed
in headless Chromium 151.0.7922.34 on macOS arm64 with Node 24.15.0.
Development compiler `298a5e3e3f99` generated both the Wasm module
(`a26bd2f10c16`) and dashboard server (`5773ed7af476`). These are
SHA-256 prefixes of the local test artifacts. The server denied the
deactivated account. The queued reading 82 survived and synced once
after reauthorization. All users and data were synthetic (#4163).

A worker records readings without a connection. A bounded outbox keeps
them on the device until the server confirms each one. A supervisor then
chooses between competing observations.

| Part | Source |
| --- | --- |
| Outbox, entry format, upgrade, sync decisions, assignment snapshot, team rules | [src/domain.spx](src/domain.spx) |
| Durable server, sign-in, permissions, dashboard, conflict review | [dashboard.spx](dashboard.spx) |
| Domain tests | [src/tests.spx](src/tests.spx) |
| Synthetic workload and test-only device scaffolding | [workload.mjs](workload.mjs), [test-device.mjs](test-device.mjs) |
| Offline assignment scenario and its test-only host | [assignment-workload.mjs](assignment-workload.mjs), [test-assignments.mjs](test-assignments.mjs) |
| Synthetic browser driver | [browser.mjs](browser.mjs), [assignment assertions](browser-assignments-test.mjs) |
| Browser snapshot transport and storage for the test | [bounded reads](browser-fetch.mjs), [local storage](browser-assignments.mjs) |

The Wasm package, its JavaScript bindings, the Swift and Kotlin bindings
and the dashboard site are generated. Keep them outside the checkout.
Node, the browser and the file system are platform services.

The synthetic workload and mobile binding recipe use `src/domain.spx`. The
webapp projection accepts one file, so `dashboard.spx` repeats the last five rules
of that module. The workload fails if those copies differ by a byte.
Its `offline_*` functions also adapt the domain queue and assignment rules
for the [offline projection](../../docs/WEBAPP-PROJECTION-V3.md#offline-queue).

## Run the regression

Run from the repository root with Node.js 22 or later. Set `SPX` to an
absolute path to the compiler.

```sh
# Set TMPDIR to private scratch on the external SSD first.
WORK="$(mktemp -d "${TMPDIR:?set TMPDIR}/field-work.XXXXXX")"
"$SPX" test examples/field-work
"$SPX" build examples/field-work/semaprax.toml --target web -o "$WORK/web"
"$SPX" webapp examples/field-work/dashboard.spx --title "Field work" -o "$WORK/site"
node examples/field-work/workload.mjs "$WORK/web" "$WORK/site"
```

The workload starts the generated server on loopback with two synthetic
teams. The device JavaScript is test scaffolding, not an installable client or
a second source of application authority. It covers

- airplane mode, a full queue and reopening the device record from disk
- a lost reply, an early entry, a duplicate and a reused sequence number
- a row corrected on the server before the device retries, with the choice
  to keep both made offline, signed out, interrupted, too early and twice
- two writers on one assignment and the supervisor's choice
- reads and writes from another team, a revoked account and a synthetic 401
  representing an expired session
- a replacement device, an interrupted upgrade and a damaged record
- a server restart
- [assignments fetched once](#offline-assignments), then reopened and used
  with the server stopped
- a reading refused because its assignment was deleted, then
  [moved back or reassigned](#recover-a-refused-reading), including an
  interrupted write, a restart, a hold and a late reply

`loopbackSyncMs` is the time for eight sequential entries on loopback. It
says nothing about a mobile network.

## Run the browser regression

This needs the two outputs built above and an installed Playwright package with
its Chromium. It downloads nothing and uses only loopback. Set `TMPDIR` to an
existing private scratch directory on the external SSD. Add the path of another
Chromium executable as a fourth argument if needed.

```sh
node examples/field-work/browser.mjs "$WORK/web" "$WORK/site" \
  /absolute/path/to/node_modules/playwright
```

Each person signs in to the generated dashboard in a separate browser context.
The script checks that

- two workers can submit competing observations but cannot decide them
- a supervisor sees the conflict, and a second acceptance is refused with a
  message until the first is rejected
- a second supervisor acting on an outdated page is told that the row changed
- a supervisor and a worker from another team can neither list nor open the rows

The driver loads the generated Wasm binding and uses `localStorage` on a
test page in the worker's signed-in session. The generated server commits
reading 80 before the driver drops the reply. A supervisor corrects the
row to 85. After reload, an offline attempt and a stale choice leave the
queue intact. Choosing to keep both moves 80 behind the pending 81.
The next successful sync leaves 85, 81 and 80 on the server. The dashboard
shows the corrected and original readings for review.

The [assignment scenario](browser-assignments-test.mjs) reopens the signed-in
worker's two team assignments and the outbox in local storage. With the
network disabled, it selects **Read meter** by title and records 82. A
different identity cannot reopen the record. An unknown assignment
cannot be captured. An interrupted write leaves the snapshot unchanged.
A supervisor deactivates the worker. HTTP 401 holds the snapshot across
reload, hiding titles and blocking capture while preserving the queued reading. After an authorized
refresh and a failed offline sync, reconnecting delivers sequence 3 once.
The three earlier readings remain unchanged.

This check runs with the generated Wasm domain and the loopback dashboard
server. Three same-origin reads use the signed-in session and its pin.
The browser host caps each response at 256 KiB and the snapshot at 64 KiB.
Only the interrupted storage write is simulated in this scenario. The
server ends the worker session. Reactivating the worker and signing in
again leave the hold in place until the next successful refresh.
Reloads happen online. Offline cold start remains untested.

A separate scripted receiver checks a full offline queue, partial sync,
reload and a damaged record. Both cases use synthetic data. Use freshly
generated WebAssembly output. The driver checks the dashboard source digest
and shared source rules but does not independently authenticate the Wasm
package against its source.

## Check the offline shell

The dashboard server can offer an [offline copy of its public application
files](../../docs/WEBAPP-PROJECTION-V3.md#keep-an-offline-copy-of-the-application-shell).
It opens the application page after a browser restart without a connection.
The public cache contains no assignments, readings or account.
The worker unlocks a separate private record to capture readings.

To try it, initialize the first account as described under
[Operate and recover](#operate-and-recover). Set `DATA` to that directory,
then start the site and open `http://127.0.0.1:8080/offline/`.

```sh
node "$WORK/site/server.mjs" --host 127.0.0.1 --port 8080 --data "$DATA" \
  --pin-assets --offline-shell
```

Choose **Save offline copy** and wait for **Offline copy ready**. Use
**Remove offline copy** on the same page to delete it from this browser.

The browser check needs two sites that differ in title, so that it can
replace one deployment with another. Set `WORK` as in
[Run the regression](#run-the-regression), on the external SSD. The
scratch directory must exist and be empty. It holds the temporary browser
profile. All four paths are absolute, in the order shown.

```sh
"$SPX" webapp examples/field-work/dashboard.spx --title 'Field work' -o "$WORK/shell-site"
"$SPX" webapp examples/field-work/dashboard.spx --title 'Field work next' -o "$WORK/shell-next"
mkdir -m 700 "$WORK/shell-scratch" "$WORK/shell-guards"
node examples/field-work/shell-guards.mjs "$WORK/shell-site" "$WORK/shell-guards"
node examples/field-work/offline-shell.mjs "$WORK/shell-site" \
  /absolute/path/to/node_modules/playwright "$WORK/shell-scratch" "$WORK/shell-next"
```

The [server check](shell-guards.mjs) passed on loopback. The
[browser check](offline-shell.mjs) passed in headless Chromium 151.0.7922.34.
It saved a copy while signed in, restarted the browser with the server
stopped and compared all five files against anonymous responses. It
also checked damaged bytes, online 404 and 503 responses, interrupted
installation and replacement, successful activation, offline removal and
a server without the option. A loopback proxy interrupted transfers
without changing the generated files.

The [device record check](device-records.mjs) uses the same restart to
open a separate [encrypted record](../../docs/WEBAPP-PROJECTION-V3.md#private-device-records).
The driver holds the test key outside the browser. The
[fault checks](device-record-faults.mjs) interrupt a replacement and
try damaged or swapped records. This exercises the generated host's
storage service independently of the capture screen.

## Record and sync offline

The [dashboard source](dashboard.spx) defines the worker's form, messages,
assignment checks, outbox transitions and reply decisions. Generate it
with the commands under [Check the offline shell](#check-the-offline-shell).
Use [direct HTTPS](../../docs/WEBAPP-PROJECTION-V3.md#direct-https)
outside loopback. Keep the same dedicated origin and browser profile.
The server must use `--pin-assets --offline-shell`. Enable
`--require-row-guards --require-create-ticket --require-session-pin`
as in the [client regression](offline-client.mjs).

1. Have a supervisor register a separate device for the worker and
   supply its number. On `/offline/`, sign in as that worker, choose
   **Save offline copy** and wait for **Offline copy ready**.
2. In **Offline readings**, enter the device number and choose **Prepare
   device**. Keep the recovery key in a trusted place outside the
   browser. Confirm with **I saved my key**. Preparing a device cannot
   replace an existing queue. To resume, enter the device number and
   unlock key and choose **Unlock queue**.
3. Choose **Refresh assignments** while online. Offline, select the
   assignment and condition, enter the reading and choose **Queue
   reading**. Check **Queued readings** before leaving. Use **Lock
   queue** before handing over the device. Restart at the saved
   `/offline/` address and unlock again, even without a connection.
4. Reconnect and sign in as the same worker. Unlock, refresh and choose
   **Sync readings**. An interrupted submission stays queued. Retry
   to check the stored reading before sending more. A lost session or
   denied device holds the assignments until an authorized refresh.
5. If another reading has the same device and entry number, compare
   **Local reading** and **Server reading**. **Keep both** checks the
   remote copy again and moves the local reading to the back under a
   new number. Sync again to submit it.

If a write is interrupted or a second tab saves first, unlock again
and check the list before reentering anything. Use a secure browser with
Web Locks, IndexedDB and Web Crypto enabled. Unlocking the encrypted
format 1 record upgrades it to format 2 with a revision number. If
that write fails, retry with the same key. The earlier document stays
available. Neither format accepts plaintext records from the test driver.

Keep the server backup,
device key and old deployment available during an upgrade. Test the new
deployment on the same origin with the same module, entity paths, queue
format and fields. Verify pending rows before retiring the previous
version. Sync before changing that schema. An incompatible record must
be recovered using its original application. Removing the public shell
does not remove the encrypted queue. Clearing site data destroys it.
[Private device records](../../docs/WEBAPP-PROJECTION-V3.md#private-device-records)
describes the limits of local protection.

Run these checks with the two generated sites above and a local
Playwright installation. The compiler checks use intentionally invalid
copies. The browser check uses a synthetic team and an isolated profile.

```sh
mkdir -m 700 "$WORK/queue-check" "$WORK/client-check"
node examples/field-work/queue-guards.mjs "$SPX" "$WORK/queue-check"
node examples/field-work/offline-client.mjs "$WORK/shell-site" \
  /absolute/path/to/node_modules/playwright "$WORK/client-check" "$WORK/shell-next"
```

## Review conflicting readings

A supervisor needs no row number or typed address.

1. Choose **Assignment**. **Review state** shows which assignments have a
   conflict. Choose **view** in that row.
2. Choose **View all Observation rows via assignment_id**. **Cards** links each
   competing reading by its value. **List** compares readings, conditions,
   decisions and who submitted them.
3. Open a reading, then choose **Accept** or **Reject**. To replace a pending
   value, enter the new one under **Reading** and choose **Correct**.

**History** on the same page shows a replacement as `reading: 80 → 85`. If
someone else changed the row first, the action is refused. **Compare changes**
then shows the values when opened and the latest ones.

The browser regression does steps 1 and 2 and the first decision with Tab,
Enter and Space only, and finds controls by role and accessible name. It also
corrects a reading from the keyboard. Workers in the team can compare readings
but get no actions on another worker's row. They can correct their own pending
reading, as they already could with **Edit**. The server refuses a correction
from a teammate with 403 and from another team with 404.

After a successful refresh, the generated page confirms the action and
observation number. Press Tab to continue to the row controls. Chromium
151.0.7922.34 passed the confirmation and focus checks for **Accept** and
**Correct**, the stale and failed cases, and navigation away while a
refresh was delayed. This run used the updated browser template in the
same generated site. No screen reader was exercised.

## Generate mobile bindings

[Generate and verify](mobile/prepare.sh) Swift and Kotlin methods for
the same [30 declarations](mobile/exports.txt). These include the nine
assignment snapshot rules, the outbox, the packed reading format, the
seal, the response rules and team checks. Use a fresh private directory
for `WORK` as shown above.

```sh
cargo build --offline --locked --example mobile-bindings
tool="${CARGO_TARGET_DIR:-target}/debug/examples/mobile-bindings"
bash examples/field-work/mobile/prepare.sh "$tool" "$WORK/mobile"
```

For the [local binding check](mobile/check.sh) use macOS with Xcode,
`JAVA_HOME` pointing to JDK 22 and `KOTLIN_LIB` pointing to an existing
directory of Kotlin 2.0.21 compiler, stdlib and dependency jars, such as
the `lib` directory of Gradle 8.14.3. The script runs the [Swift caller](mobile/main.swift)
and the [Kotlin caller](mobile/Caller.kt) with the generated native code.

```sh
bash examples/field-work/mobile/check.sh "$WORK/mobile" "$WORK/callers"
```

Both callers use synthetic worker 3, team 1, device 8 and assignment 7.
They reject another worker or device, a foreign row and a stale reply.
Publishing 33 assignments raises a checked contract failure in each
language. One reading of 82 survives a denied refresh and a hold.
A successful refresh restores capture. Acknowledgment clears the queue.

Both callers passed on macOS 26.5.1 arm64 with the macOS 26.5 SDK,
Apple Clang 21.0.0, Swift 6.3.3, Kotlin 2.0.21 and JDK 22.0.2.
The generator was linked directly against the local compiler library.
Two generations of the six-file output were byte-identical.
The SHA-256 prefixes were `23815023a9d3` for the domain source,
`139b84a85d80` for the C implementation, `e607493ea1e4` for the
Swift bindings and `58e6a182897d` for Kotlin (#4164).

These are host calls with in-memory values. They exercise neither
persistent device storage nor a mobile network or UI. See the [mobile
binding guide](../mobile-bindings/README.md) for platform packaging and
its separate simulator and emulator evidence.

## Rules

- **Queue.** At most eight entries wait. A ninth is refused and nothing is
  evicted. Only the oldest waiting entry can be acknowledged. Repeated and
  early acknowledgements change nothing.
- **Durability.** The host must replace the whole record atomically before
  it reports an entry as stored. The v3 checksum covers the format, state,
  slots, member, team, device and revision. It detects accidental damage.
- **Ownership and revision.** `fieldwork.outbox.admit` checks the record
  against the current identity. `fieldwork.outbox.advance` increments the
  revision once per commit. Revisions run from 1 to 2147483647 without wrapping.
- **Submission.** Only a 201 from the observation write acknowledges a
  submission. `fieldwork.sync.preflight` allows that write only after a
  200 from the CSRF request. An unexpected 201 stops before the write.
- **Replay.** The server keeps one row per device and sequence number.
  After a 400 from the write the device reads the row back.
  `fieldwork.sync.reconcile` requires a 200 response and a matching
  assignment, reading and condition to acknowledge the entry. A different
  row signals conflict. A missing row or an unexpected 201 leaves the
  reading queued for review, including during **Keep both**.
  The Web build keeps the lower-level `sync.lookup` comparison and
  `may_submit` internal. The mobile bindings still expose both. The Web
  build uses all 32 exports a package may have, so it reads entries through
  `fieldwork.entry.field` instead of three separate functions.
- **Keep both.** `fieldwork.outbox.requeue` moves the oldest entry to a new
  sequence number behind the others, even when the queue is full. It accepts
  a conflict on the oldest entry, or a [refused entry](#recover-a-refused-reading)
  with others waiting behind it. An outdated local choice changes nothing. The host reads the server row again first and stores the moved entry
  and the new state in one write. A subsequent server change can race that read.
  The server row is not changed. After the next sync the supervisor sees both.
  At the sequence limit the choice returns `exhausted` and retains the entry;
  register a new device rather than reusing a sequence.
- **Authorization.** The server checks the signed-in account on every
  request. Workers submit their own pending observations. Supervisors
  decide within their team. The check on the device is only a convenience.
- **Conflicts.** Both observations are kept. At most one per assignment can
  be accepted. Reject it before accepting another.
- **Clocks.** No rule reads a clock, so device clock skew cannot reorder or
  drop entries.

## Offline assignments

The device keeps a read-only copy of the assignments the signed-in worker may
read, with their titles. It is a separate record from the outbox, so a refresh
never rewrites unsent readings. The `fieldwork.snapshot.*` rules decide what is
stored and what can be captured. The host fetches, orders and stores rows.

- **Scope.** A refresh needs the same worker, team and registered device as the
  record. Another worker's session is refused. If the worker's team or device
  registration changed, the snapshot is held.
- **Bounds.** At most 32 assignments, each with a title of 1 to 120 UTF-8
  bytes. One row outside these bounds or from another team refuses the whole
  refresh. Nothing is truncated.
- **Replacement.** The host stores the complete new record in one write. A
  refused, failed or interrupted refresh leaves the previous one. A reply that
  arrives after a newer refresh starts is dropped within the same open client.
- **Revocation.** A 401 or 403 holds the snapshot. Titles are hidden and
  captures are refused, also after a restart, until a refresh succeeds. An
  expired session has the same effect. Unsent readings stay queued.
- **Capture.** Only an assignment in a current snapshot can be captured, and
  the outbox must identify the same worker, team and device.

The workload fetches from the generated server, stops it, reopens both records
and captures by title. It also supplies scripted replies to exercise late
delivery, invalid titles, a foreign team, the 32-row limit and a missing
device.

## Recover a refused reading

The server refuses a reading whose assignment was deleted. The domain rules
and the test driver give the worker two choices, so that it does not block the
readings behind it. The generated `/offline/` screen does not offer them yet.
The Node workload covers both choices. It has not been run since they were
added.

1. Sync. The result `review` leaves the queue unchanged.
2. To let the other readings through, call `outbox.defer(sequence, transport)`.
   The refused reading moves to the back under a new number. With nothing
   behind it the result is `only`.
3. To deliver it, have a supervisor create a replacement assignment and refresh
   the assignments. Then call
   `assignments.reassign(outbox, sequence, assignment, transport)` and sync. The
   reading and condition stay the same.

- **Evidence.** `fieldwork.sync.recover` allows either choice only after a 400
  from the submission and a 200 read that finds no row. A lost connection, a
  lost session or a 403 changes nothing. The refusal is not stored, so sync
  again after a restart.
- **Target.** A reading can move only to an assignment that could be captured
  now. This is checked again after the read, in case access was held meanwhile.
- **Numbers.** Reassigning keeps the entry number. If the first submission is
  stored late, the next sync reports a conflict instead of losing either one.
  Deferring uses a new number, so a late first submission can leave two rows
  for the supervisor to compare.
- **Storage.** Each choice is one atomic write in the existing format 3. An
  interrupted write keeps the earlier record. The earlier assignment number is
  not kept after a reassignment.

## Operate and recover

Follow [offline account setup](../../docs/WEBAPP-PROJECTION-V3.md#initialize-the-first-account-offline)
and [direct HTTPS](../../docs/WEBAPP-PROJECTION-V3.md#direct-https). Create
the first account with `admin` true and `team` 0. That account creates the
supervisors and workers. Supervisors create assignments and devices.

- **Lost device.** Set the worker's `active` to false, which ends their
  sessions. Set a new password before reactivating the account. Register a
  new device row for the replacement. Entries that never synced are lost
  with the device.
- **Refused test record.** Keep the file. The test scaffolding does not
  overwrite a record it cannot verify.
- **Device upgrade.** The test driver in `test-device.mjs` defines
  `openDevice(functions, storage, identity, legacyOwner = null)`. Pass
  `identity` as `{ device, member, team }` using positive BigInts.
  For v1 or v2, supply a separate `legacyOwner` of the same shape from a
  trusted operator record. Never infer ownership from the current session.
  Migration requires a match with both the current identity and the stored
  device. Missing or mismatched evidence leaves the original bytes intact.
  A pair of zero member and team IDs tells the domain that no trusted
  owner is available. If a write fails, reopen with the same evidence.
- **Server upgrade.** Back up, then use the
  [fresh-directory migration](../../docs/WEBAPP-PROJECTION-V3.md#migrate-to-a-fresh-directory).

## Limits

- The dashboard assigns work to a team, not a person. The offline snapshot
  holds every assignment the worker's team can read, including settled ones,
  without their review state.
- An offline device cannot learn about a revocation, deletion or renamed
  title. The snapshot has no age limit because no rule reads a clock. A reading
  for a deleted assignment is refused by the server and blocks the queue until
  it is [recovered](#recover-a-refused-reading).
- A team with more than 32 assignments, or one title over 120 bytes, cannot
  refresh. The workload caps server responses at 256 KiB and device records at
  64 KiB before decoding. Real hosts must provide their own bounds. The three
  reads behind a refresh are not one server transaction.
- If storing a hold is interrupted, a restart shows the earlier snapshot until
  the next contact. The generated client encrypts its record and removes
  the cached titles on a successful hold. The synthetic snapshot driver
  keeps the original unencrypted titles.
- The mobile bindings expose the snapshot decisions but not yet
  `fieldwork.sync.recover` or `fieldwork.entry.reassign`. Only the Node and
  Chromium tests exercise snapshot storage. There is no native capture screen.
- An observation carries a number and a condition, without text or photos.
- The generated browser client uses the server's origin. Its encrypted
  queue is independent of the legacy test records. It accepts no imports
  of untrusted test data. There is no packaged mobile application.
- An entry in conflict blocks the entries behind it until someone chooses to
  keep both. In the generated client, an entry refused for another reason, such
  as a deleted assignment, still blocks the queue. The test driver can
  [move or reassign it](#recover-a-refused-reading), but not discard it. Eight
  refused entries fill the queue until they are reassigned. An entry refused
  with 403 cannot be recovered this way.
- The synthetic driver uses Web Locks to compare the exact stored bytes
  with the bytes last read before replacing the outbox. A stale write fails.
  Reload before retrying. The lock covers queue mutations, including
  network waits during sync. An assignment refresh takes the same lock
  briefly to record its request ID and again to publish the reply. A newer
  request supersedes a delayed reply, even for two identical holds.
  A tab whose stored snapshot changed hides stale labels and refuses
  capture. Reload to read the replacement. Offline, the last admitted
  assignment remains usable until the browser learns of a hold. A device
  cannot detect remote revocation without contacting the server. Keep
  the Node file store to one writer.
- The synthetic test record is unencrypted and scripts can rewrite its checksum.
  Browser storage can be cleared and
  does not promise survival after power loss. The file store in the workload
  syncs the file but not its directory.
- Restoring an old device record can reuse sequence numbers. Keeping both moves
  one number at a time, so it may conflict again. Register a new device
  instead.
- A worker can edit or delete their own pending row, and a supervisor any
  team row. The server's history records each change.
- Missing and hidden reference targets receive the same response. A blocked
  deletion can still reveal that another row depends on the target, and
  sign-in email addresses are unique across teams.
- The web projection has no action that changes two rows. Replacing an accepted
  observation takes a reject and then an accept, and the assignment has no
  accepted observation in between.
- A view reads only the stored fields of its own row, so competing readings
  cannot appear side by side on the assignment page. The links listed there
  show row numbers, because an observation has no stored text to use as a label.
- Detail pages use stored field names and every table row link is called
  **view**. General navigation has no focus announcement.
- The assignment regression uses headless desktop Chromium. It does not cover
  Firefox, WebKit, mobile browsers, assistive technology, HTTPS or a browser
  restart. By default nothing caches the page, so it cannot be loaded while
  offline. The opt-in [offline shell](#check-the-offline-shell) saves only the
  public application files. The separate worker client regression exercises
  a cold restart and unlock in desktop Chromium.
- Battery, memory, mobile latency and physical Android and iOS hardware are
  unmeasured. The consented pilot in the issue remains open.
