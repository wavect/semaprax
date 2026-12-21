# Check rapid standalone edits

Choose `--resident-lint` to receive [checked lint](LINT_REVIEW.md) with
the ordinary compiler verdict over one private stdio session. Use the
[standalone setup](README.md) with a trusted compiler supporting
[`lintReview`](../../docs/DIAGNOSTIC-WRITER-V1.md#standalone-editor-requests).
Supply absolute paths and an existing private scratch directory.

```sh
python3 -I -S -B "$REPO/scripts/editor_lsp/server.py" \
  --compiler "$SPX" --scratch "$SSD_TMP" --resident-lint \
  --debounce-ms 25 --prewarm
```

Omit `--debounce-ms` to check every accepted version. Omit `--prewarm`
to launch the compiler on demand. A delay requires resident lint and a
decimal integer from 1 through 1000 without leading zeros. Select only one
lint switch. Neither supports project or module group mode.

## Which version is checked?

Opening a buffer triggers an immediate check. With a delay, the adapter
applies every change in order, including negotiated UTF-8, UTF-16 or UTF-32
ranges relative to edits still awaiting analysis. Each of up to 16 open
documents has at most one candidate. A new edit resets its deadline up
to four intervals after the first queued change. The single reader wakes
even during a partial frame. It checks due documents in deadline order,
breaking ties by URI. A busy compiler or blocked output can still postpone
a reply.

- A request drains pending changes before serving a read or action.
  A lint-only client can send `semaprax/lintLines` immediately after a
  burst to get [short locations](LINT_PAGES.md) for the final version.
- A save flushes its document. Inconsistent save text or malformed
  changes invalidate synchronization and cancel queued work for that buffer.
  In push mode the warning is followed by one unversioned diagnostic clear
  for the affected URI. Send a newer full replacement before using ranges
  again.
- Close discards pending changes and clears diagnostics. Shutdown drops
  queued work. No callback can publish after close.
- Compare adjacent **checked** revisions. Intermediate versions can have
  errors that were never checked. Choose immediate mode if they matter.

## What stays in the process?

For changed bytes the compiler checks the source once and supplies both
diagnostics and advisory evidence. The adapter verifies the request,
source and review before publishing. Identical synchronized replacements
still get an ordinary check and can reuse the previous successful review.
Compiler errors suppress advisory findings. A missing review on a successful
verdict yields `SPX-LINT-UNAVAILABLE`. Malformed receipts and transport
failures terminate the worker. They never trigger a weaker retry.

The session rotates at the existing frame, source and byte limits.
Checking uses the unsaved bytes on stdin. The adapter still needs scratch
space for operations such as independent quick-fix previews. A client
decides whether to apply a checked versioned edit.
