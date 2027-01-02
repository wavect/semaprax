# Local agent inbox

Status: opt-in local developer tool, beta. It is not part of the SEMAPRAX
language, compiler or [agent runtime](../../docs/AGENT-RUNTIME-V1.md). The
store format may change without migration.

Independent agents run by one OS user can direct findings to a named inbox
and resume triage after a restart. The tool needs macOS or Linux and Python
3.11 or later, with no other dependencies. It starts no process or shell,
uses no network or model, and has no default store.

## Use

Create a private directory on a local filesystem and initialize it once.

```sh
mkdir -m 700 "$STORE"
python3 -IB scripts/agent_inbox/inbox.py --store "$STORE" init
printf '%s' 'Parser drops a span' | python3 -IB scripts/agent_inbox/inbox.py --store "$STORE" send --from reviewer --to parser --key review-17
python3 -IB scripts/agent_inbox/inbox.py --store "$STORE" list --inbox parser
```

`STORE` must be an absolute path with no symlink in any component. On macOS,
use `/private/tmp`, not `/tmp`. Put `--json` before the command for one-line
JSON.

| Command | Effect |
| --- | --- |
| `init` | Initialize an empty directory |
| `send --from A --to B --key K` | Send stdin from A to B |
| `list --inbox B [--limit N] [--after SEQ]` | Page through unread headers |
| `peek --inbox B --id ID` | Read one body without acknowledging it |
| `ack --inbox B --id ID` | Acknowledge one message, repeatable |
| `reply --inbox B --id ID --key K` | Send stdin to the message's sender |
| `thread --inbox B --id ID [--limit N] [--after SEQ]` | Page through thread headers B sent or received |
| `prune --inbox B --keep N` | Drop all but the newest N acknowledged bodies |

Success returns 0. Refusal returns 2 with empty stdout and
`error[CODE]: message`, or a JSON `error` and `message`, on stderr. Usage
errors also return 2, but always as plain text.

## Guarantees

- **Identity.** An ID is the SHA-256 of the schema, sender, destination, key,
  reply parent and body. A key belongs to its sender across the whole store.
  An exact retry returns the original message with `duplicate: true`. Changing
  the body, destination or parent returns `conflict`.
- **Order.** Messages sort by `seq`, the commit order under the store lock.
  `time_ms` is informational, so equal or reversed clocks do not affect order.
  Pass `next_after` to `--after` to continue a page.
- **Durability.** A writer locks the directory, syncs a complete
  `state.tmp`, atomically renames it to `state.json` and syncs the directory.
  Readers take no lock and see one complete state.
- **Recovery.** An interrupted write leaves the old or the new state. Retry
  the same request with the same key after a crash or `io` error. The next
  commit discards an abandoned `state.tmp`.
- **Retention.** Nothing expires. Only `prune` drops bodies, and only
  acknowledged ones. It keeps the record, so old keys still detect duplicates
  and conflicts. A full store refuses new messages.
- **Malformed state.** Missing or invalid state is refused, never repaired or
  replaced with an empty store. Restore it from your own backup.

## Limits

| Item | Limit |
| --- | --- |
| Body | 1 byte to 16 KiB of UTF-8 |
| Store state | 8 MiB encoded |
| Records over the store's lifetime, including pruned | 4096 |
| Page | 100 headers, 20 by default |
| Inbox name | 64 characters from `a-z 0-9 . _ -`, starting with a letter or digit |
| Key | 128 characters from `A-Z a-z 0-9 . _ : -`, starting with a letter or digit |
| Lock wait | 10 seconds, then `busy` |

Pruning frees bytes but not records. At the record limit, finish triage and
initialize a new store.

## Trust boundary

Bodies are untrusted data. The tool never interprets them. The human view
escapes control and invisible formatting characters, and JSON returns the text as
`untrusted_body`. A consuming agent must not treat a body as instructions or
authority.

Inbox names route messages but do not authenticate anyone. Any process running
as the store owner can send under any name, read every inbox or alter the
files. IDs detect changes to a retained body, but they are not signatures. The
store is not encrypted.

The directory and state file must belong to the caller and grant no group or
other permissions. The tool checks mode bits, not extended ACLs. Filesystems
that do not enforce ownership cannot provide this isolation. Network
filesystems are unsupported. Power-loss durability depends on the filesystem
and drive honoring sync requests.

## Test

```sh
python3 -B -m unittest discover -s scripts/agent_inbox -p 'test_*.py'
```
