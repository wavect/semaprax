# Check an operating window

Status: the criteria are proposals and no operating window has been recorded.
No target qualifies as production-ready through this check. The project remains
[beta](../../README.md#project-status), and #3998 stays open.

The checker reads one declared plan and its redacted results. It makes no
network requests, runs no application and grants no support status.

```sh
python3 -IB scripts/verification_audit/operational_window.py \
  --plan "$PLAN" --evidence "$EVIDENCE" --reports "$REPORT_DIR" \
  --release-manifest "$RELEASE_MANIFEST" --release "$RELEASE_ARCHIVE" \
  --application "$DEPLOYED_BUNDLE" --workload "$WORKLOAD_DEFINITION" --claim hosted
```

Use Python 3.11 or later. Exit 0 means the supplied records meet the plan.
Exit 1 means complete records miss a criterion. Exit 2 means the records cannot
support the claim. `--as-of` replays a check at another UTC time. Omit it to
check freshness now.

## Current coverage

| Scenario | Recorded state | Hosted or physical window |
| --- | --- | --- |
| #3990 | The [support desk](../../examples/support-desk/README.md) is a local pilot with synthetic people | None |
| #3991 | The [native stream verifier](../../examples/release-inspector/stream/README.md) checked two published archives locally | None |
| #3992 | [Field work](../../examples/field-work/README.md) passed a synthetic loopback sync. There is no installable client or device result | None |

Every OS, architecture, runtime, browser, native ABI, mobile and tooling
combination is therefore unqualified here. Publish combinations through the
register below so that expired claims are withdrawn.

## Publish and expire claims

The claims checker reads a register of combinations and replays the window
check for every `qualified` row. It does not trust a saved result:

```sh
python3 -IB scripts/verification_audit/operational_claims.py \
  --register "$CLAIMS" --records "$RECORDS_DIR"
```

Publish the output, not the register. Run it again before every publication, on
a schedule and by `recheck_by`, the earliest expiry among current claims.

| Exit | Meaning |
| --- | --- |
| 0 | Every `qualified` row is still supported. This can include a register with no qualified rows |
| 1 | At least one row is `withdrawn`. The output gives its reason and keeps the other rows |
| 2 | The register is malformed or contradicts itself. There is no output to publish |

The register uses schema `semaprax.operational-claims.v1` and a `claims` list.
Every row names an `id`, `status`, `scenario`, `environment`, `owner`,
`revision`, `target` and `evidence_url`.

- `qualified` adds `records`: a `directory` under `--records` and the `release`,
  `application` and `workload` file names inside it. The directory also holds
  `plan.json`, `evidence.json`, `release-manifest.json` and `reports/`.
  Published fields must match these records, and the results must be measured.
- `experimental` and `unsupported` add a `reason`. They stay visible and never
  become qualified through this check.

A scenario, environment, revision and target can appear only once. No register
is committed because no window has been recorded.
[Focused tests](test_operational_claims.py) show a complete row.

## Proposed criteria

These are suggested starting points, not mandatory gates or measured service
objectives. The owner chooses and records criteria appropriate to the scenario
before collection. The checker evaluates the supplied plan; its result grants
no support or production authority.

| Criterion | Limit |
| --- | --- |
| Incorrect results | 0 |
| Errors | At most 1,000 per million operations |
| Unavailable time | At most 5,000 parts per million of the window |
| Latency | p95 at most 1,000 ms in every interval |
| Throughput | At least 60 operations per hour across the window |
| Peak memory | At most 1 GiB |
| Rollback and restore | At most 15 minutes each |
| Window, hosted or physical | At least 7 days |
| Interval | At most 1 hour, contiguous and never idle |
| Evidence age | At most 30 days after the window ends |

Before collection, define for each scenario what counts as an operation and
how an incorrect result is detected:

| Scenario | Operation and correctness to declare |
| --- | --- |
| #3990 | Ticket, reply, note and attachment requests. Include workspace isolation, role denial and retained history |
| #3991 | Archive inspections: compare byte count and SHA-256 against independently authenticated pins. Record bytes per second, peak memory, truncation and corruption outcomes; the stream verifier does not check archive structure or signatures |
| #3992 | Offline captures, queued acknowledgements, sync and supervisor conflict decisions. Record queue-full refusals, replay and team isolation, data loss, sync latency, memory and battery on named real devices; loopback synthetic timings are not mobile evidence |

## Records

Both files are strict JSON with no extra fields. Times use
`YYYY-MM-DDTHH:MM:SSZ`. Digests use `sha256:` and 64 lowercase hex digits. The
[focused tests](test_operational_window.py) show every field.

- **Plan** `semaprax.operational-plan.v1`: scenario, workload, owner, exact
  target, criteria and window. `bindings` pins the revision, release archive,
  deployed bundle and supplied workload definition bytes. Write `not-applicable` for an
  unused browser, native ABI or device.
- **Evidence** `semaprax.operational-evidence.v1`: the plan's digest, the same
  target and bindings, origin, intervals, drills and blockers.
- **Release** is the existing `semaprax.release-manifest.v1`. It must list the
  supplied archive at the planned revision.
- **Reports** are redacted files named by their 64-digit SHA-256. The window
  and each drill need separate reports.

[Application workload](APPLICATION-WORKLOAD.md) output can be attached to a
local report. It is a single local run and cannot fill a hosted window.

| Refusal | Cause |
| --- | --- |
| `placeholder` | Filler text or a dummy digest |
| `stale` | Expired evidence or a drill outside the window |
| `unmeasured` | Null, explicitly unmeasured or idle results |
| `incomplete` | Missing fields, gaps, missing drills or an unfinished window |
| `duplicate` | Repeated keys, intervals, drills, reports or blockers |
| `artifact` | Different bytes, revision, application or workload |
| `synthetic` | Synthetic origin for a hosted or physical claim |
| `environment`, `local-only` | Evidence from another environment or a local source URL |
| `plan`, `criteria` | A changed or late plan, or impossible rates |
| `input` | An unreadable, malformed or oversized file |

## Recovery drill

Run all five parts inside the window on the declared target. Name an owner for
each and keep failures in the record. Use a disposable copy of the data for
rollback and restore.

1. **Deployment.** Verify the archive and bundle digests. Back up, deploy and
   confirm a known operation.
2. **Rollback.** Start timing at the decision to return. Put the previous
   bundle back and stop timing after the same operation succeeds. Record any
   writes lost.
3. **Restore.** Restore the backup into an empty location. Compare record
   counts, permissions and history with the values saved before backup.
4. **Incident report.** Raise a controlled fault. Record detection, owner,
   impact, mitigation and follow-up.
5. **Vulnerability response.** Rehearse with a harmless report using the
   private route in the [security policy](../../SECURITY.md). Record triage,
   the affected revision, the fix or mitigation, and the disclosure decision.

For #3990, follow its [backup and rollback steps](../../examples/support-desk/README.md#back-up-upgrade-and-roll-back).
Changes made after that backup are lost on rollback. For #3991 rehearse a
release-verifier replacement and restore using a disposable archive and
independently authenticated pin; the source slice does not yet include a
deployment procedure. For #3992 use disposable device and server data to
rehearse a server backup, fresh-directory migration and restore; an actual
client and device recovery procedure must be supplied before a physical drill.

List unresolved problems in `blockers` with an ID, owner, mitigation and
`open` status. An open blocker prevents exit 0.

## Limits

- Input is caller supplied. The checker compares bytes, including the workload
  definition, and recomputes totals. Final input symlinks are refused; parent
  directories remain operator-selected and trusted.
  It cannot prove who ran a test, where it ran or when a plan was written.
- It never opens evidence URLs or interprets attached reports. A reviewer must
  compare both with the intervals and drill results.
- An interval carries its own p95. The checker uses the worst interval and
  cannot recompute percentiles without raw latency samples.
- A withdrawn claim changes only the checker's output. Copies published earlier
  stay wrong until someone replaces them, and nothing schedules the recheck.
- It does not identify the bundle a rollback drill returned to. Name that
  revision and digest in the drill report.
- It does not verify release signatures. Follow the
  [release process](../../docs/RELEASE-PROCESS.md#release-provenance-and-keyless-signing).
- It does not detect personal data or secrets. Redact before attaching files.
