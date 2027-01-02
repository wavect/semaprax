# Triage a screenshot and selected document pages

The checked [support program](request.spx) yields a prompt, two attachment
IDs, a one-based page range, an order and limits on attempts and cost.
A Rust host supplies the actual bytes and an explicit adapter capability.
The program receives a category, priority, attempt count and cost. It has
no operation to invoke a tool from the response.

See [the recording adapter and callers](../../tests/agent_runtime_v1/media.rs)
and [the SDK](../../src/provider_adapter_sdk/media.rs). To exercise this profile
with an in-memory adapter, run the focused integration tests.

```sh
cargo test --locked --offline -p semaprax --test agent_runtime_v1 media:: -- --test-threads=1
```

1. Construct a `Screenshot` from tightly packed RGB8 rows and a `Document`
   from separate UTF-8 byte slices. Supply both in `MediaGrant` with the
   permitted page interval and an explicit invocation capability. Neither
   source nor SDK opens a path, fetches a URL or decodes a container.
2. Agree on a `MediaOffer` and create a `MediaSession` with call and cost
   ceilings. Run the checked `support.triage` entry. The prompt precedes
   either the screenshot then pages (0), or pages then screenshot (1).
   The provider receives only the selected pages, in order.
3. Before each attempt the session checks the offer and reserves the full
   fixed charge plus the price per input byte. The adapter receives the
   agreed terms and must decline before processing if they no longer apply.
   Only a confirmed unprocessed request can retry. Unknown outcomes and
   cancellation retain the charge.
   A cooperative adapter must check cancellation while it works.
4. Only an accepted answer produces a `MediaRecording`. Replay checks the
   grant, original document, screenshot, prompt, selection, order, profile
   and limits again. It reports no new dispatch or cost. The source receives
   the original usage. A recording alone authorizes nothing.

The prompt limit is 1,024 bytes. RGB data is bounded to 1 MiB and the
document to 64 pages of at most 16 KiB each. Both modalities are mandatory.
A provider can lower these limits. Each request allows one to three attempts.
Evidence carries lengths, selection, order, commitments, cost and outcome.
Its document commitment covers the selected pages only. The private
recording also binds the original document. Someone allowed to replay
can learn that an unselected page changed from a replay mismatch even
when the public request evidence matches. Unsalted digests
can identify guessable content. Restrict access to evidence and recordings.

This profile uses the interpreter's resumable channel and an explicitly
supplied Rust adapter. It does not imply PDF or compressed image decoding,
a live provider, an authenticated transport or model accuracy.
