// Offline assignment scenario for the opt-in browser regression. The caller
// supplies a page in Ana's signed-in Chromium context, the generated loopback
// server, the generated Wasm rules and an empty outbox whose three earlier
// entries are already on the server.
//
// Workload: two team assignments and one new reading, 82, as sequence 3.
// The interrupted write is synthetic. The page needs a connection
// to load, so every reload happens online. This covers neither a packaged
// offline client nor a physical device, browser restart or power loss.
//
// This file drives and asserts only. Every decision comes from fieldwork.* rules.
import assert from "node:assert/strict";

export async function assignmentScenario({ page, context, reload, call, record, stored, meter, activate, signIn }) {
  const snapshot = () => page.evaluate(() => localStorage.getItem("assignments"));
  const versions = rows => rows.map(row => [row.sequence, row.reading]);
  const earlier = [[0, 85], [1, 81], [2, 80]], unsent = [[3, 82]];

  try {
    await reload();
    const before = await stored();
    assert.deepEqual(versions(before), earlier);
    assert.deepEqual(await call("waiting"), []);

    // Nothing can be captured before the first authorized fetch.
    const empty = await record();
    assert.equal(await snapshot(), null);
    assert.deepEqual(await call("list"), []);
    assert.equal(await call("captureAssignment", meter, 82), "not-assigned");
    assert.equal(await record(), empty);

    // The server returns only the assignments of Ana's team.
    assert.equal(await call("refresh"), "updated");
    const visible = await call("list"), fetched = await snapshot();
    assert.deepEqual(visible.map(([, title]) => title), ["Inspect pump", "Read meter"]);

    // Another identity cannot open the saved snapshot or change either record.
    await reload();
    await assert.rejects(call("mismatch"), /another worker or device/);
    assert.equal(await snapshot(), fetched);
    assert.equal(await record(), empty);

    // Offline, the worker picks an assignment by its saved title.
    await context.setOffline(true);
    assert.equal(await call("refresh"), "retry");
    assert.equal(await snapshot(), fetched);
    const offline = await call("list");
    assert.deepEqual(offline, visible);
    const [chosen] = offline.find(([, title]) => title === "Read meter");
    assert.equal(chosen, meter);
    const absent = Math.max(...offline.map(([id]) => id)) + 1;
    assert.equal(await call("captureAssignment", absent, 82), "not-assigned");
    assert.equal(await record(), empty);
    assert.equal(await call("captureAssignment", chosen, 82), "stored");
    assert.deepEqual(await call("waiting"), unsent);
    const queued = await record();
    assert.notEqual(queued, empty);
    await context.setOffline(false);

    const keepsReading = async () => {
      assert.equal(await record(), queued);
      assert.deepEqual(await call("waiting"), unsent);
      assert.deepEqual(await stored(), before);
    };
    await reload();
    await keepsReading();

    // A successful refresh always changes the record, so equal bytes show that
    // the interrupted one replaced nothing.
    await call("interrupt");
    await assert.rejects(call("refresh"), /interrupted write/);
    assert.equal(await snapshot(), fetched);
    assert.deepEqual(await call("list"), visible);
    await reload();
    assert.equal(await snapshot(), fetched);
    assert.deepEqual(await call("list"), visible);
    await keepsReading();

    // A real account change on the loopback server ends the worker session.
    await activate(false);
    const refusal = page.waitForResponse(r => new URL(r.url()).pathname === "/api/session");
    assert.equal(await call("refresh"), "held");
    assert.equal((await refusal).status(), 401);
    const held = await snapshot();
    assert.notEqual(held, fetched);
    const refusesCapture = async () => {
      assert.deepEqual(await call("list"), []);
      assert.equal(await call("captureAssignment", meter, 83), "not-assigned");
      assert.equal(await snapshot(), held);
      await keepsReading();
    };
    await refusesCapture();
    await reload();
    await refusesCapture();

    // Reactivation alone must not release the stored hold.
    await activate(true);
    await signIn();
    await reload();
    await refusesCapture();

    // An authorized refresh restores the titles and leaves the queue alone.
    assert.equal(await call("refresh"), "updated");
    assert.deepEqual(await call("list"), visible);
    await keepsReading();

    // The reading survives a failed sync and is sent once after reconnecting.
    await context.setOffline(true);
    assert.equal(await call("sync"), "retry");
    await keepsReading();
    await context.setOffline(false);
    assert.equal(await call("sync"), "synced");
    await reload();
    assert.deepEqual(await call("waiting"), []);
    assert.deepEqual(await call("list"), visible);
    const after = await stored();
    assert.deepEqual(versions(after), [...earlier, ...unsent]);
    assert.deepEqual(after.slice(0, before.length), before);
    assert.equal(after.at(-1).assignment_id, meter);
  } finally {
    await context.setOffline(false);
  }
}
