# Support desk

A bounded support desk for several workspaces. A requester submits a ticket,
staff assign it, both sides discuss it, and an agent resolves it. Each ticket
keeps its change history.

On macOS arm64 with Node 24.15.0 and optimized compiler `e0f1883049eb`,
374 HTTP requests passed in 8.608 seconds. The separate frontend and backend
roots passed the loopback proxy checks and a walkthrough in two headless
Chromium processes. This was an opt-in local run
with synthetic people. It has had no external deployment and no operator has
used it. The adoption issue stays open for the items under [Not covered](#not-covered).

A separate run against the same generated schemas with the updated server
template passed 388 requests in 4.351 seconds. It compared missing and hidden
references and checked deletion errors for both visible and hidden rows.

Deletion attempts against a requester and their contact returned HTTP 409
during assignment, after release and after resolution (#4010). The requester
could read the released ticket after reactivation.

## What is written and what is generated

| Part | Files |
| --- | --- |
| Application logic, authorization, UI definitions, migration | [support-desk.spx](support-desk.spx) |
| Smaller earlier schema, the starting point of the upgrade drill | [support-desk-v1.spx](support-desk-v1.spx) |
| Recovery release for a rollback that keeps later work | [support-desk-rollback.spx](support-desk-rollback.spx) |
| Generated | The `site/` directories: schema, browser application and server |
| Test drivers, no desk rules | [check.mjs](check.mjs), [rollback-check.mjs](rollback-check.mjs), [history-policy.mjs](history-policy.mjs), [history-sequence.mjs](history-sequence.mjs), [browser.mjs](browser.mjs), [client.mjs](client.mjs), [split-check.mjs](split-check.mjs) |
| Test infrastructure, no desk rules | [split.mjs](split.mjs), a loopback static host and reverse proxy |
| Platform | Node.js 22 or later, a browser, a local filesystem |

## Run the check

From the repository root. It uses loopback only and removes its data.

```sh
# Set TMPDIR to private scratch on the external SSD first.
DESK="$(mktemp -d "${TMPDIR:?set TMPDIR}/support-desk.XXXXXX")"
cargo run --locked -p semaprax -- webapp examples/support-desk/support-desk.spx -o "$DESK/site" --title "Support desk" &&
cargo run --locked -p semaprax -- webapp examples/support-desk/support-desk-v1.spx -o "$DESK/site-v1" --title "Support desk" &&
node examples/support-desk/check.mjs "$DESK/site" "$DESK/site-v1"
```

Success ends with `support-desk-ok`, the request count and the elapsed time.
That time belongs to this small sequential scenario. It is not a load test.

For the compiler and server permission regressions, use the same private
scratch directory and set `SPX` to the absolute path of the compiler.

```sh
mkdir "$DESK/policy" "$DESK/actors" "$DESK/history" "$DESK/sequence"
node examples/support-desk/delete-policy.mjs "$SPX" "$DESK/policy"
node examples/support-desk/actor-inputs.mjs "$SPX" "$DESK/actors"
node examples/support-desk/history-policy.mjs "$SPX" "$DESK/history"
node examples/support-desk/history-sequence.mjs "$DESK/history/site" "$DESK/sequence"
```

The [browser walkthrough](BROWSER-WALK.md) checks five pages of tickets,
role-specific search results, a connection outage and a lost submission
reply. It also expects Edit without Delete for the agent on a ticket and a
reply, and both controls for the Lead on a contact. Use an installed Playwright package to run it in Chromium.

```sh
node examples/support-desk/browser.mjs "$DESK/site" /absolute/path/to/node_modules/playwright
```

To serve the UI separately from the backend, check the boundary and then
repeat the same browser walk through it:

```sh
node examples/support-desk/split-check.mjs "$DESK/site"
node examples/support-desk/browser.mjs "$DESK/site" /absolute/path/to/node_modules/playwright --split
```

Both copy the site into two roots and remove the UI files from the backend's.
The proxy owns the browser origin, serves five static files and forwards only
the listed API routes. It refuses any other Host or Origin. Cookies stay on
one origin, so the backend needs no CORS. The proxy is a test driver for
loopback, not a production gateway.

## Run the desk

```sh
umask 077
node "$DESK/site/server.mjs" --init-account --data "$DESK/data" < first-account.json
node "$DESK/site/server.mjs" --data "$DESK/data" --port 8080 --live-updates --allow-uploads \
  --require-row-guards --require-create-ticket --require-session-pin --self-service-password
```

`first-account.json` holds `email`, `"tenant": 0`, `"role": "Operator"`,
`"active": true` and `password`. Delete it afterwards.

1. The operator creates a Lead for each workspace, numbered from 1.
2. Each Lead creates the Agents and Requesters of that workspace, then one
   **Contact** for each person who will request help. People can also create
   their own contact.
3. A requester opens **Ticket**, then **+ New Ticket**, and chooses their
   contact and themselves as the current holder.
4. Staff open the ticket and use **Assign** with a member number, then
   **Resolve**. **Release** and **Reopen** go back a step.
5. Add a **Reply**, a **Note** or an **Attachment** from its own list. The
   ticket page links to them.

For a service on a network, follow [direct HTTPS](../../docs/WEBAPP-PROJECTION-V3.md#direct-https).

## Who can do what

| | Requester | Agent | Lead | Operator |
| --- | --- | --- | --- | --- |
| Tickets | Own. Edit until assigned | Workspace. Edit if free or their own | Workspace | None |
| Replies and attachments | On own tickets | Workspace | Workspace | None |
| Internal notes | None | Workspace | Workspace | None |
| Contacts | Own | Read workspace. Edit own | Workspace | None |
| Members | Self and staff | Workspace | Manage workspace, except self | Manage Leads |

- The server applies these rules to reads, writes, downloads and live events.
  Replies, notes and attachments can be changed only by their author.
- Nobody can delete a ticket, reply, note or attachment. Each has a
  [deletion policy](../../docs/WEBAPP-PROJECTION-V2.md#runtime-behavior),
  such as `ticket_can_delete`, that returns false. An account that may edit
  the row gets 403 for a direct `DELETE`, with or without a row guard. The
  row, its history and its file stay. The browser shows Edit without Delete.
- A ticket's `member_id` is its current holder: the requester while it is
  open, then the assignee. It is a checked reference, so a missing member is
  refused. A constraint also requires an assignee to be staff of the same
  workspace, and active while the ticket is in progress.
- A ticket's `contact_id` is a second checked reference. It names the
  requester's contact, which refers to their member account, in every stage.
  The server therefore refuses to delete the requester or the contact while
  the ticket exists. A constraint keeps the contact and the requester in agreement.
- **Assign** keeps the original requester in `requester`, and **Release** puts
  them back. `requester` and `resolution` change only through named actions.
  The stage must agree with both, so an ordinary edit cannot skip a step.
- Cross-row constraints keep a reply, note or file in its ticket's workspace.
- `/api/audit` covers every workspace, and the runtime opens it to accounts that
  can edit themselves. Nobody here can. Use the history on each ticket. Leads
  need another Lead, or the operator, to change their account.

## Back up, upgrade and roll back

The check performs this drill with the earlier release. It upgrades into a
fresh directory and never alters the old one.

1. Back up the old site's data with `--for-migration` and keep both digests.
2. Run `--plan-migration` with the new site and review the plan. Tickets gain
   `priority`, set to `Normal`, and `requester`, set to 0. They lose
   `assignee`, which the earlier release always kept at 0. Data without
   contacts, from any build before #4010, is not supported: a migration can
   fill a field but cannot create the contact rows it must refer to.
3. Apply it with `--migrate-from` into a new directory and start the new site.
4. To roll back, restore the same backup with the old site into another
   directory. Changes made after the backup are lost. To keep them, use the
   [recovery release](#roll-back-without-losing-later-work).

The exact commands are in [Migrate to a fresh directory](../../docs/WEBAPP-PROJECTION-V3.md#migrate-to-a-fresh-directory)
and [Back up and restore](../../docs/WEBAPP-PROJECTION-V3.md#back-up-and-restore).
Remove `ticket_migrate_priority` and `ticket_migrate_requester` before the next
schema change. Otherwise they run again and reset those fields.

### Roll back without losing later work

The first release cannot open current data, because it has no tables for
replies, notes and attachments. [support-desk-rollback.spx](support-desk-rollback.spx)
is a recovery release. It stores exactly the fields of the current release,
including priority, and returns to the first release's behavior: intake
without workflow actions. Because the stored fields match, the move copies
every row unchanged and runs no migration function in either direction.
Build it alongside the current site and rehearse both moves:

```sh
cargo run --locked -p semaprax -- webapp examples/support-desk/support-desk-rollback.spx -o "$DESK/site-rollback" --title "Support desk" &&
node examples/support-desk/rollback-check.mjs "$DESK/site" "$DESK/site-rollback"
```

Success ends with `support-desk-rollback-ok` and the request count. To roll
back:

1. Stop the current site so that no later write is missed.
2. Back up its data with the current site and `--for-migration`. Keep both
   digests and the old directory.
3. Run `--plan-migration` with the recovery site. Continue only if `changed`
   is `false` and `input_sha256` equals `output_sha256`. Any other plan means
   the two releases no longer store the same fields. Stop and keep the backup.
4. Apply the reviewed plan with `--migrate-from` into a new directory.
5. Start the recovery site there with the flags from
   [Run the desk](#run-the-desk), without `--live-updates`. Check an urgent
   ticket and an assigned one before reopening access.

To roll forward, repeat the steps with the two sites exchanged. Use the same
current source, or a fixed build that stores the same fields. A release that
changes them is an ordinary upgrade and needs its own migration review.

- Ticket priority, holder, requester, stage and resolution are kept, as are
  the other tables, row histories, passwords and the audit log.
- People can submit tickets with a priority, edit open ones, and add replies,
  notes and files.
- Assigned and resolved tickets stay readable but cannot be edited. Nobody
  can assign, release, resolve or reopen until the desk rolls forward.
- Read access is the same in both releases. The recovery release grants no
  additional write access, and nobody can delete a member.
- An assignee must remain staff of that workspace, and active while the
  ticket is in progress. The current release has the same rule, so the data
  stays valid for the roll forward.
- Everyone must sign in again after each move.
- The recovery release does not accept a backup from the first release, which
  has no priority. Restore that data with the first release instead.

## Limits

- One server process, one host. Every write rewrites the whole snapshot.
  Attachments are at most 256 KiB each and 16 MiB in total.
- People type the workspace number, the assignee number and, on replies and
  attachments, the requester's number. Wrong numbers are refused.
- Leads can assign to any active staff of their workspace, by action or by
  editing the holder. Agents can assign only to themselves. Assigning a
  resolved ticket reopens it.
- A member with tickets in progress cannot be disabled until a Lead reassigns
  or releases those tickets. For urgent removal, change their password first.
- Disable members instead of deleting them. A disabled requester keeps their
  tickets, and staff can still release or resolve them. Deletion is refused
  while a ticket, contact or message refers to the member. Members and
  contacts declare no deletion policy, so a Lead can still delete one to
  which nothing refers.
- A requester without a contact cannot submit a ticket. To readdress an open
  ticket, change its contact and its holder in the same edit.
- Tickets, replies, notes and attachments are permanent. The desk has no
  removal or redaction route for a mistaken or sensitive entry. Retained
  files keep counting toward the 16 MiB total. A requester and their contact
  stay undeletable for as long as their tickets exist, which is now forever.
- The retention rule covers the row `DELETE` route. Restoring an older
  backup or migrating into a fresh directory can still leave rows behind.
- When readdressing a ticket or reply, replace any private text in the
  same edit. The new requester sees the current row and later edits.
  [History checks](../../docs/WEBAPP-PROJECTION-V2.md#history-after-a-change-of-reader)
  hide the handover and older changes. Staff retain the entries they can
  read throughout. On a migrated ticket whose original fields no longer
  match the schema, the row history stays empty even after new edits.
  The original audit events remain in the snapshot.
- Missing and hidden reference targets give the same validation response.
  A blocked deletion still reveals that a dependency exists. Sign-in emails
  must be globally unique, so collisions can reveal a registered address.
  Numeric fields without a declared reference have no reference check.
- Accounts need a separate sign-in per workspace. There is no email delivery,
  password reset or retention policy.
- The generated self-test refuses applications with uploads. Use `check.mjs`.

## Not covered

- A frontend and backend on separate machines or origins. The split-host route
  uses separate processes and roots on one machine, behind one origin.
- A hosted deployment, or an upgrade under traffic.
- A real operator over several sessions, time to resolution, or realistic load.
- Browsers other than Chromium, and assistive technology.
