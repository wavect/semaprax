# Support desk

A bounded support desk for several workspaces. A requester submits a ticket,
staff assign it, both sides discuss it, and an agent resolves it. Each ticket
keeps its change history.

The HTTP scenario passed 243 requests in 7.797 seconds on macOS arm64 with
Node 24.15.0 and optimized compiler `09c740b724`. Two headless Chromium
processes also passed the browser scenario. This is an opt-in local pilot
with synthetic people. It has had no external deployment and no operator has
used it. The adoption issue stays open for the items under [Not covered](#not-covered).

## What is written and what is generated

| Part | Files |
| --- | --- |
| Application logic, authorization, UI definitions, migration | [support-desk.spx](support-desk.spx) |
| Earlier release, the starting point of the upgrade drill | [support-desk-v1.spx](support-desk-v1.spx) |
| Generated | The `site/` directories: schema, browser application and server |
| Test drivers, no desk rules | [check.mjs](check.mjs), [browser.mjs](browser.mjs), [client.mjs](client.mjs) |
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

With an installed Playwright package, drive the generated UI in two browsers:

```sh
node examples/support-desk/browser.mjs "$DESK/site" /absolute/path/to/node_modules/playwright
```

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
2. Each Lead creates the Agents and Requesters of that workspace.
3. A requester opens **Ticket**, then **+ New Ticket**.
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
| Members | Self and staff | Workspace | Manage workspace, except self | Manage Leads |

- The server applies these rules to reads, writes, downloads and live events.
  Replies, notes and attachments can be changed only by their author.
- `assignee` and `resolution` change only through named actions. The stage
  must agree with both, so an ordinary edit cannot skip a step.
- Cross-row constraints keep a reply, note or file in its ticket's workspace.
- `/api/audit` covers every workspace, and the runtime opens it to accounts that
  can edit themselves. Nobody here can. Use the history on each ticket. Leads
  need another Lead, or the operator, to change their account.

## Back up, upgrade and roll back

The check performs this drill with the earlier release. It upgrades into a
fresh directory and never alters the old one.

1. Back up the old site's data with `--for-migration` and keep both digests.
2. Run `--plan-migration` with the new site and review the plan. The only
   ticket change is `priority`, which becomes `Normal`.
3. Apply it with `--migrate-from` into a new directory and start the new site.
4. To roll back, restore the same backup with the old site into another
   directory. Changes made after the backup are lost.

The exact commands are in [Migrate to a fresh directory](../../docs/WEBAPP-PROJECTION-V3.md#migrate-to-a-fresh-directory)
and [Back up and restore](../../docs/WEBAPP-PROJECTION-V3.md#back-up-and-restore).
Remove `ticket_migrate_priority` before the next schema change. Otherwise it
runs again and resets every priority.

## Limits

- One server process, one host. Every write rewrites the whole snapshot.
  Attachments are at most 256 KiB each and 16 MiB in total.
- People type the workspace number, the assignee number and, on replies and
  attachments, the requester's number. Wrong numbers are refused.
- A Lead can assign a ticket to a member number that does not exist. Reassign
  it to correct this. Agents can assign only to themselves.
- Disable members instead of deleting them. Deletion is refused while a ticket
  or message refers to them, but not while they are only an assignee.
- Anyone who can edit a ticket, reply, note or file can also delete it. The
  entry remains in stored audit data, but its history page is gone.
- If staff readdress a ticket or reply, its new requester can read its history.
- Error messages reveal whether a row number or sign-in email exists in
  another workspace. They never include its contents.
- Accounts need a separate sign-in per workspace. There is no email delivery,
  password reset or retention policy.
- The generated self-test refuses applications with uploads. Use `check.mjs`.

## Not covered

- A frontend served separately from its backend. The generated server serves
  both from one origin.
- A hosted deployment, or an upgrade under traffic.
- A real operator over several sessions, time to resolution, or realistic load.
- Browsers other than Chromium, and assistive technology.
