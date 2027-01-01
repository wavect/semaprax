# Workboard

Edit `workboard.spx` to change this task tracker. The eight generated
files in `site/` include the browser app and server. You need Node.js 22
or later to run them and SEMAPRAX to regenerate them. No package install
is needed. Project creation starts no server and creates no credentials.

## Start privately

Run all commands from this project directory on a trusted machine.
Keep the port private and do not forward it. Anyone who can reach the
server during setup has full access until the first password is saved.

Before starting Node, check the eight site files against the source with
the same trusted compiler. Keep the directory and its parent private and
unchanged through launch. The check writes nothing and loads no JavaScript.

```sh
semaprax webapp workboard.spx --verify-site site
```

Continue only if verification succeeds. On `SPX-WA104`, inspect the site
for missing, extra, linked or changed files. Regenerate in a fresh
directory and verify again before starting the server.

```sh
node site/server.mjs --host 127.0.0.1 --port 0 --data data --setup
```

Open the printed numeric URL exactly as shown in a recent browser.

1. Choose **Member**, then **+ New Member**. Enter your email, check
   **active**, leave **viewer** off and set a strong, unique password
   of at least eight UTF-8 bytes. Choose **Create**.
2. Sign in with that email and password. Choose **Task**, then **+ New Task**.
   Enter a **Task title**, change **Story points** to 8 and choose **Create**.
3. On the task detail page, choose **Edit**, change the title and **Save**.
   Choose **Complete** to finish both workflows together.

## Restart with your data

Press Ctrl+C and wait for the process to exit. Run only one server per
data directory. Reuse the same directory without `--setup` and open the
newly printed URL.

```sh
node site/server.mjs --host 127.0.0.1 --port 0 --data data
```

Self-service password changes are off by default. Add
`--self-service-password` to the restart command to let signed-in members,
including viewers, choose **Sessions** and **Change password**. They must
enter their current password and confirm a different one of at least eight
UTF-8 bytes. Changing it signs them out everywhere. For production, add
the flag to the HTTPS server command.

## Back up before changing the app

Keep `data/` and `backups/` private. The supplied `.gitignore` excludes
both directories and `site/`. A backup includes personal data, password
hashes and audit history. It omits sessions. Use the current server code
and a fresh backup name each time.

```sh
mkdir -p backups
node site/server.mjs --data data --backup-to backups/before-edit
```

Check for `backup complete; restored users must sign in again` followed by
`sha256=<64 lowercase hex>`. Save the 64 digits separately in a trusted
record with the matching source and compiler version. This digest checks
the published `state.json` bytes. It cannot authenticate a backup if both
the file and record can be replaced. Never delete `data/state.json` to
force a restart.

## Restore and verify locally

Use the matching generated app. Replace `HEX` with the saved digits alone.
Keep paths stable under trusted parents and choose a fresh destination.
The offline command accepts only these three flags and opens no listener.

```sh
node site/server.mjs --restore-from backups/before-edit --expect-sha256 HEX --data backups/restored
```

The backup must contain only the exact canonical, current, session-free
`state.json`. Links to the backup directory or file are refused. After
restore succeeds, start the new private copy on loopback.

```sh
node site/server.mjs --host 127.0.0.1 --port 0 --data backups/restored
```

Sign in and verify the records and audit history there. A restore can
reactivate disabled accounts and bring back old passwords. Reapply
revocations and rotate affected credentials before exposing the service.

## Inspect and regenerate

For a stored schema change, keep the old site and follow the upgrade
steps below. For other changes, edit `workboard.spx`, inspect the API
and graph, then stop the server before replacing the generated files.

```sh
semaprax webapp workboard.spx --api
semaprax webapp workboard.spx --graph
semaprax webapp workboard.spx -o site
semaprax webapp workboard.spx --verify-site site
```

If you customize the title, pass the same `--title` value to generation
and verification. Keep the source filename unchanged. After both commands
succeed, restart with the same data and reload the browser.

## Rehearse a schema upgrade

Verify `site/` against the old source before editing. Generate the new
site separately and verify it against the updated source. New, renamed
or retyped fields may need migration functions. Removed fields can lose
data. Use fresh paths and an existing private `backups/` directory.

```sh
semaprax webapp workboard.spx -o next-site
semaprax webapp workboard.spx --verify-site next-site
node site/server.mjs --data data --backup-to backups/trial --for-migration
node next-site/server.mjs --plan-migration backups/trial --expect-migration-sha256 MIGRATION_HEX
```

Save the backup receipt independently. Replace `MIGRATION_HEX` with the
digits from `migration_sha256`. Review the JSON plan, including affected
fields and row counts. Use its `plan_sha256` digits for `PLAN_HEX`.

```sh
node next-site/server.mjs --migrate-from backups/trial --expect-migration-sha256 MIGRATION_HEX \
  --expect-plan PLAN_HEX --data backups/trial-data
node next-site/server.mjs --host 127.0.0.1 --port 0 --data backups/trial-data
```

The new copy retains password hashes and starts without sessions.
Sign in again and check data, audit history and permissions.
Stop writes before repeating the backup,
plan and migration for cutover with fresh paths and newly reviewed digests.
Keep the old site and data private. Rolling back can lose newer writes
and reinstate old credentials.

## Deploying beyond loopback

Verify the deployed copy before running Node. For a fresh deployment,
provision the first account offline with `--init-account` and protected
JSON on stdin. Start HTTPS separately
with a dedicated origin, certificate and private key. Keep secrets
outside this project. See `docs/WEBAPP-PROJECTION-V3.md` in the
[SEMAPRAX repository](https://github.com/wavect/semaprax) at your compiler
revision for **Initialize the first account offline**, **Direct HTTPS**,
**Back up and restore** and **Explicit field migration**.

After upgrading all API clients, add `--require-projection` to the server
command to reject clients missing the deployed version. The browser sends
the digest automatically. Generate Rust clients with `--pin-projection`
using the same source, compiler and title. Include the digest on sign-in
and CSRF requests too. On a marked 412, reload or update the client and
review current data before submitting a new change.

## Check a replacement HTTPS certificate

Before restarting, run this check as the service user. Substitute your
deployed origin and replacement files. Use only the three options shown
after `--check-https`.

```sh
node site/server.mjs --check-https --https-origin https://app.example \
  --tls-cert /etc/workboard/chain.pem --tls-key /etc/workboard/key.pem
```

Check for success and review the certificate expiry in UTC before
restarting. The check runs offline without opening a listener or accessing
the data directory. Verify client trust and port availability separately.
