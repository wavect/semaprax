# Review a coordinated local rename

Status: Experimental command reference.

Audience: developers and agents reviewing standalone source.

An underscore-prefixed local can signal that its value is intentionally unused.
A direct read may mean that the name should change. Use a checked rename plan to
review a possible change to one local and its reads.

```sh
semaprax check example.spx --lint --rename-plan --json
# Set SOURCE to the source field of the ready plan.
semaprax check example.spx --lint --rename-preview "$SOURCE"
```

The plan reads a bounded source snapshot and requires the ordinary parser and
HIR checks to succeed. Its `semaprax.lint-rename.v1` result identifies the
source digest, checked revision, status and byte-range edits. A ready plan
includes a candidate digest and revision. The source digest includes comments,
line endings and every other input byte. Keep the original file unchanged while
reviewing the proposal.

The current route considers a single immutable underscore-prefixed local with
resolved direct reads. It uses binding identities to connect a declaration to
its reads. Ambiguous names, collisions, unaccounted occurrences and multiple
candidates require manual review. Comments or string contents that contain the
name can prevent a proposal. A manual result contains no edits.

Each edit removes the leading underscore at an original UTF-8 byte range. The
compiler builds the candidate in memory, parses and checks it again, and checks
that unrelated compiler diagnostics and lint findings remain present at their
shifted ranges. The preview repeats this analysis with the supplied source
digest, rechecks the input bytes and writes the candidate to stdout. It accepts
no caller-provided edits. A stale digest refuses without publishing a candidate.
Neither operation writes the source file. Review the candidate before applying it.

The plan is limited to 64 findings, 64 edits and a source file of at most 1 MiB. Invalid
source, unsupported combinations, unsafe changes and exhausted limits do not
produce a ready plan. A ready result is a checked proposal and does not prove
that the chosen name is appropriate for the surrounding program.
