# Reference a local full receipt

For `edit_packet.py preview`, pass `--verify FILE --expect-full DIGEST`.
Set `DIGEST` to the exact `sha256:…` string in the earlier compact reply's
`full` field. The caller must explicitly supply the matching full file on
the verifier host. Keep it when first producing the full report. A compact
reply alone cannot serve as that file.

The verifier checks the digest before compilation, regenerates the full
report and compares every byte, then rechecks the supplied inputs. It does
no receipt discovery. Any mismatch refuses without output. Use `--packed`
for the [packed representation](PREVIEW.md#pack-a-compact-reply-for-an-agent)
or `--compact` for named fields. The byte limit applies to the selected reply.
