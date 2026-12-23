# Compare lint findings across source revisions

Run `lint_delta.py` with absolute `--compiler`, `--before`, `--after` and
`--scratch` paths. The selected compiler checks private snapshots of both
standalone modules. The caller must trust the compiler and keep its executable
and the inputs stable throughout the invocation. No program executes.

Findings are counted by persistent function identity, rule and subject. Their
byte spans remain available for review. Occurrences with the same identity are
paired in source order. Removing a function is reported separately from fixing
its findings. Nonpersistent identities, skipped analysis, new findings and
removed functions prevent strict success. A changed subject is reported as a
removal and an addition. A moved occurrence can be paired with another identical
occurrence, so the count is evidence of inventory changes, not edit provenance.

`--strict` exits 1 if the comparison cannot pass. Refusals exit 2 without a
report. `--brief` includes the digest of the complete report, and in `accepted`
the number of outputs accepted with `@audit` before and after. `--verify` takes
an absolute path to the exact full receipt and regenerates it from the supplied
inputs before comparing its bytes. The receipt grants no authority and does not
select the compiler or sources.

`--strict` passes when a change adds an output together with its
[`@audit` acceptance](../../docs/LINT-V1.md#accept-an-intended-output). Add
`--no-new-accepted` for reviews in which an author must not accept its own
findings: it exits 1 if the later source accepts any output that the earlier one
did not. The rows are in `accepted_added`, and `--brief` gives their number. An
acceptance is the same only if its function, the text of its call, its flow and
its reason are the same, so a changed call or environment text that newly reaches
an accepted call counts as new. The two options are independent.

```sh
python3 -I -B scripts/verification_audit/lint_delta.py \
  --compiler "$SPX" --before "$BEFORE" --after "$AFTER" --scratch "$SCRATCH" \
  --strict --no-new-accepted --brief
```

Each input is limited to 1 MiB. The full combined report and the receipt for
replay are each limited to 4 MiB. Save the full stdout without `--brief` to
supply it later with `--verify`. Preserve the final newline. Comparisons
include an inventory from each [checked review](../../docs/LINT-V1.md#checked-review).
The policy concerns lint findings. Ordinary compiler warning counts remain
visible separately. For instance, changing one unused parameter to a different
unused parameter changes its subject and fails strict review at equal counts.
A nonzero policy result still supplies evidence. An invalid source, malformed
receipt or changed tool fails before any comparison is published.
