# Workboard

[workboard.spx](workboard.spx) defines a task tracker with member sign-in,
two coordinated workflows and typed task cards. The same source generates
the browser UI and local server.

## Create a standalone Workboard

With SEMAPRAX installed, choose a directory that does not exist yet.
Use `--new` on its own with the destination path.

```sh
semaprax webapp --new my-workboard
cd my-workboard
```

Open `README.md` there for private first-account setup and restart
instructions. The project includes an editable copy of `workboard.spx`
and a runnable eight-file `site/` for Node.js 22 or later. Its `.gitignore`
excludes `/site/`, `/data/` and `/backups/`. Creation starts no server
and generates no credentials. Regenerate after edits with
`semaprax webapp workboard.spx -o site`.

## Run the repository example

For deployment, [initialize the first account offline](../../docs/WEBAPP-PROJECTION-V3.md#initialize-the-first-account-offline)
and start the server over HTTPS. For a local walkthrough from the
repository root with SEMAPRAX and Node.js 22 or later, run

```sh
WORKBOARD="$(mktemp -d)"
semaprax webapp examples/webapp/workboard.spx -o "$WORKBOARD/app"
node "$WORKBOARD/app/server.mjs" --host 127.0.0.1 --port 0 --data "$WORKBOARD/data" --setup
```

Open the printed numeric URL exactly as shown. Keep the
[loopback setup port](../../docs/WEBAPP-PROJECTION-V3.md#loopback-setup)
private. Anyone who can reach it has full access until the first password
is saved. Under **Member**, create an active member with an email and a
password of at least eight UTF-8 bytes. Leave **viewer** off for this first
member, then sign in.

Choose **+ New Task**. Enter a **Task title**, then change **Story points**
from 3 to 8. The draft card highlights as you type. Choose **Create**.
On either workflow board, edit **Delivery stage** and **Review status** to
`Done` together. The highlighted card changes from **Ready** to **Complete**.

[Typed webapp views v1](../../docs/WEBAPP-VIEWS-V1.md) explains the view
fields, failure behavior, local-only access model and how to restart with
the same data.

To try concurrent edits, open the same task in two tabs and choose **Edit**
in both. Save a new estimate in one tab. Change the title in the other and
choose **Save**. The second tab keeps your draft and asks you to reload.
Copy your changes before reloading, review the new estimate, then reapply
the title. A delete from a stale detail page also leaves the newer task
intact. The [row precondition](../../docs/WEBAPP-PROJECTION-V1.md) covers
stored fields. Named actions below operate on the latest row.

To add a chosen amount, open an unfinished task. Enter `2` in **Amount**
and choose **Add points**. The browser sends just the amount. The server
adds it to the current estimate and checks the result before saving.
An empty, negative, zero or overflowing amount disables submission.
See [typed action arguments](../../docs/WEBAPP-VIEWS-V1.md#accept-a-typed-argument).

For a one-click update, open an unfinished task and choose **Add point**
or **Complete**. These buttons come from `task_action_add_point` and
`task_action_complete` in the same source. The browser sends the operation
name and the server computes the new row. Both operations require an open
task. Completing it changes both workflow fields together.

For the visibility example, start with an open eight-point task. Choose the dashboard to see **Open tasks**. The `task_summary` function
counts and totals readable tasks. Add a task worth nine points. Create a
second active member with **viewer** on and sign in as that member. Only
the eight-point task is visible and counted. This role cannot edit rows.

## Back up and restore Workboard

From another shell with the same `WORKBOARD` path, save a snapshot while
the server runs. Choose a fresh destination each time.

```sh
node "$WORKBOARD/app/server.mjs" --data "$WORKBOARD/data" --backup-to "$WORKBOARD/backup"
```

Keep the copy private. It includes member details, password hashes and
audit history. Store the 64 digits after `sha256=` separately in a trusted
record. To rehearse recovery, substitute that value for `HEX` and run the
second command only if the restore succeeded.

```sh
node "$WORKBOARD/app/server.mjs" --restore-from "$WORKBOARD/backup" --expect-sha256 HEX --data "$WORKBOARD/restored" &&
  node "$WORKBOARD/app/server.mjs" --data "$WORKBOARD/restored" --port 0
```

Sign in again on the new loopback port and check the tasks and members.
Follow the [restore precautions](../../docs/WEBAPP-PROJECTION-V3.md#back-up-and-restore)
before serving over HTTPS.

## Use the same Workboard from Rust

```sh
semaprax webapp examples/webapp/workboard.spx --api --json
semaprax webapp examples/webapp/workboard.spx --rust-client
```

The first command lists the HTTP contract. Save the second command's
successful output as `src/web.rs` in a Rust application to build typed
requests such as `web::task::get(1)?`. The [Rust example](../../docs/WEBAPP-CLIENT-V1.md#use-the-rust-module)
creates a task and adds points. The caller supplies the HTTP transport and
session. The [loopback test](../../platform-tests/webapp-browser-v1/README.md#rust-client)
demonstrates both an authorized edit and a viewer refusal.

Append `--entity task` to either command for a [task-only client](../../docs/WEBAPP-CLIENT-V1.md#select-entities).
The task's workflow and actions remain available. The member module is
omitted and the server still checks the caller's session.

For an incremental read of open tasks, request
`GET /api/task/page?limit=25&filter.stage=Open` with the signed-in session.
The [typed Rust example](../../docs/WEBAPP-CLIENT-V1.md#read-a-page-from-rust)
uses `task::page` and passes the returned cursor to the next request.

## Repairs

[repairs.spx](repairs.spx) defines a repair queue with a computed hours
column, technician links and a one-way transition from Open to Ready.
Run this example from the repository root with Node.js 22 or later.
It has no sign-in. Keep it on loopback and use disposable data.

```sh
REPAIRS="$(mktemp -d)"
semaprax webapp examples/webapp/repairs.spx -o "$REPAIRS/app"
node "$REPAIRS/app/server.mjs" --host 127.0.0.1 --port 0 --data "$REPAIRS/data"
```

Open the printed URL. Create a **Customer** and a **Technician**, then
create a **Repair** using both. Set `estimated` to 8, `spent` to 3 and
`notes` to `rear axle`. Choose **Back to list** and switch from **Cards**
to **List**. The [table](../../docs/WEBAPP-VIEWS-V1.md#choose-table-columns)
shows 5 under **Hours left**. Select that heading to sort. Search for
`axle` to find the repair even though the table omits the notes.

## Tickets

[tickets.spx](tickets.spx) is a local example of
[form controls and accessible field help](../../docs/WEBAPP-VIEWS-V1.md#choose-controls-and-field-help).
Generate it with `semaprax webapp examples/webapp/tickets.spx -o ./tickets`.
It has no account model. Use Workboard for the authenticated example.

## Documents

[documents.spx](documents.spx) stores one PNG scan of at most 64 KiB per row.
A checked rule reads the file signature, and the computed `width` reads the
image header. Uploads stay off without `--allow-uploads`.

```sh
DOCUMENTS="$(mktemp -d)"
semaprax webapp examples/webapp/documents.spx -o "$DOCUMENTS/app"
node "$DOCUMENTS/app/server.mjs" --setup --allow-uploads --port 0 --data "$DOCUMENTS/data"
```

Create an active admin member with a password and sign in. Then create a
Document for that member. [Webapp uploads](../../docs/WEBAPP-UPLOADS-V1.md)
lists the limits.
