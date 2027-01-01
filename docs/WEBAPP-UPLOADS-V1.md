# Webapp uploads v1

Audience: web application authors and operators.

A generated web application can accept files through a declared `Bytes`
field. The field is off until the operator starts the server with
`--allow-uploads`. Applications without a `Bytes` field have no upload routes
and keep their JSON request handling.

Status: implemented for the generated Node.js server, browser UI and Rust
client. The focused gate covers the projection, multipart parser and HTTP
server. It does not drive a browser or compile the generated Rust client.

## Declare a field

```text
record Document {
    title: string,
    scan: Bytes,
}

record DocumentUploads {
    scan: i64,
}

fn document_uploads() -> DocumentUploads
{
    DocumentUploads { scan: 65536 }
}

fn document_valid(title: string, scan: borrow Slice<u8>) -> bool
    requires byte_len(scan) > 0usize
{
    true
}
```

`<entity>_uploads` gives each `Bytes` field a literal bound from 1 to
1048576 bytes. A missing, extra or out-of-range bound is `SPX-WA102`. An
entity can have four upload fields. The account entity can have none.

Rules in `<entity>_valid` and computed fields borrow the contents as
`<field>: borrow Slice<u8>`. They can use `byte_len`, `byte_get`,
`i64_from_usize` and `i64_from_u8`. Record invariants, keys, policies,
workflow steps, constraints, views, migrations and action inputs cannot use
an upload. An action returning `<Entity>Changes` keeps the stored file.

[documents.spx](../examples/webapp/documents.spx) is a complete example with
accounts. Its rule checks a PNG signature, and its computed `width` reads the
image header.

## Send a file

Send `multipart/form-data` with one `~row` part holding the JSON row without
its upload fields, and one file part named after each upload field.

| Request | Also required |
|---|---|
| `POST /api/<entity>/once` | `X-Semaprax-Create-Ticket` |
| `PUT /api/<entity>/<id>` | `X-Semaprax-If-Row` |

Authentication, CSRF, session pins and write policies apply as for a JSON
write. The server checks them before reading the body and again before
saving. A refused upload does not spend its ticket, so the same draft can be
corrected and sent again. A saved upload does, so a replay is 409.

An update can omit a file part to keep the stored file. A JSON `PUT` can do
the same, and can repeat the stored descriptor. JSON can never supply
contents.

Responses, CSV and history contain the name, size and SHA-256 digest, never
the contents. `GET /api/<entity>/<id>/uploads/<field>` returns the bytes to
anyone who can read the row, always as an `application/octet-stream`
attachment. The client's claimed media type is ignored and not stored.

The browser form shows a file control and reports the same bounds. In the
Rust client, `ticket.create(&fields, &files)` and
`snapshot.replace(&fields, &files)` build the body. Send the `content_type()`
value with it.

## Limits

| Limit | Value | Status |
|---|---|---|
| One file | declared bound, at most 1 MiB | 413 |
| `~row` part | 1 MiB | 413 |
| Headers of one part | 4096 bytes | 413 |
| File name | 1 to 255 UTF-8 bytes, no quotes or control characters | 400 |
| Parts | `~row` and one per field. Duplicate or unknown parts fail | 400 |
| Uploads being received | 4 per process | 503 |
| Stored uploads | 16 MiB per application | 507 |

Limits apply while the body streams. Parsing is strict: no preamble, trailing
data, or part headers other than `Content-Disposition` and `Content-Type`.

## Storage and authority

`--allow-uploads` is the storage authority. Declaring the field grants
nothing. Without the flag an upload is 403, while stored files stay readable
and other edits still work.

A file name is data. The server never uses it as a path. An upload is held in
bounded memory and saved with its row in the one atomic state snapshot, or in
the shared SQLite transaction. There are no temporary upload files. A
malformed, oversized, denied or disconnected request therefore leaves nothing
to clean up, including after a restart. Startup rejects contents that do not
match their digest. Backups include the files.

Each write rewrites the whole snapshot, with files as base64. This suits small
documents, not a media library. There are no resumable transfers, external
object stores, malware scans or content sniffing.

Uploads have no migrations. Adding an upload field to an entity with rows, or
changing its bound, needs an empty table. `--self-test` and
`--self-test-offline` refuse applications with uploads because they cannot
invent valid contents.

## Hosts

The host requirements are those of the generated server: Node.js 22 or later,
and a POSIX host for [shared SQLite](WEBAPP-PROJECTION-V3.md#share-a-local-sqlite-database).
The browser needs `crypto.subtle`, so open the app on localhost or HTTPS. A
reverse proxy must allow the declared body size.

## Verification

```sh
cargo test --locked -p semaprax --lib webapp::tests::uploads
```
