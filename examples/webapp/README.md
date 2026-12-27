# Workboard

[workboard.spx](workboard.spx) defines a task tracker with member sign-in,
two coordinated workflows and typed task cards. The same source generates
the browser UI and local server.

From the repository root with SEMAPRAX and Node.js 22 or later, run

```sh
WORKBOARD="$(mktemp -d)"
semaprax webapp examples/webapp/workboard.spx -o "$WORKBOARD/app"
node "$WORKBOARD/app/server.mjs" --host 127.0.0.1 --port 0 --data "$WORKBOARD/data" --setup
```

Open the printed URL. Under **Member**, create an active member with an
email and a password of at least eight UTF-8 bytes, then sign in. Keep
setup private. Access is unrestricted until the first password is set.

Create a task with eight points. On either workflow board, edit **stage**
and **review** to `Done` together. The highlighted card changes from
**Ready** to **Complete**.

[Typed webapp views v1](../../docs/WEBAPP-VIEWS-V1.md) explains the view
fields, failure behavior, local-only access model and how to restart with
the same data. Compiler and browser verification is pending.
