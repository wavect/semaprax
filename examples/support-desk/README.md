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
| Generated | The `site/` directories: schema, browser application and server |
| Test drivers, no desk rules | [check.mjs](check.mjs), [browser.mjs](browser.mjs), [client.mjs](client.mjs), [split-check.mjs](split-check.mjs) |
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

The [browser walkthrough](BROWSER-WALK.md) checks five pages of tickets,
role-specific search results, a connection outage and a lost submission
reply. Use an installed Playwright package to run it in Chromium.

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
   `assignee`, which the earlier schema always kept at 0. Data without
   contacts, from any build before #4010, is not supported: a migration can
   fill a field but cannot create the contact rows it must refer to.
3. Apply it with `--migrate-from` into a new directory and start the new site.
4. To roll back, restore the same backup with the old site into another
   directory. Changes made after the backup are lost.

The exact commands are in [Migrate to a fresh directory](../../docs/WEBAPP-PROJECTION-V3.md#migrate-to-a-fresh-directory)
and [Back up and restore](../../docs/WEBAPP-PROJECTION-V3.md#back-up-and-restore).
Remove `ticket_migrate_priority` and `ticket_migrate_requester` before the next
schema change. Otherwise they run again and reset those fields.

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
  while a ticket, contact or message refers to the member. The runtime has no
  switch that turns deletion off, so a Lead can still delete a member to whom
  nothing refers.
- A requester without a contact cannot submit a ticket. To readdress an open
  ticket, change its contact and its holder in the same edit.
- Anyone who can edit a ticket, reply, note or file can also delete it. The
  entry remains in stored audit data, but its history page is gone.
- If staff readdress an open ticket or a reply, its new requester can read its history.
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
