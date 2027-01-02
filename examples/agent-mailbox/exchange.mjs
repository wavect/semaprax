// The same two endpoints issue requests concurrently, one outstanding per port.
function request(port, message, status, fields = {}) {
  return new Promise((resolve, reject) => {
    port.onmessage = ({ data }) => {
      port.onmessage = null;
      const expected = { status, ...fields };
      if (Object.keys(data).length !== Object.keys(expected).length ||
          Object.keys(expected).some(key => data[key] !== expected[key])) {
        reject(new Error("Unexpected mailbox reply"));
      } else {
        resolve();
      }
    };
    if (message) port.postMessage(message);
  });
}

export async function exchange(broker, a, b) {
  await Promise.all([a, b].map(port => request(port, null, "ready")));
  const outsider = new MessageChannel();
  broker.attach(outsider.port1, 3, 0, 1);
  const poll = { op: "receive" };
  const ticket = (to, seq) => ({ op: "ticket", to, seq, ticket: seq, priority: to });
  await request(outsider.port2, { op: "send", to: 2, seq: 1, value: "private" }, "denied");
  await request(a, { op: "send", to: 2, from: 3, seq: 1, value: 42 }, "invalid");
  await request(a, { op: "send", to: 2, seq: 1, value: 1000001 }, "invalid");
  await request(a, ticket(2, 2), "gap");
  await request(b, poll, "empty");
  await request(a, ticket(2, 1), "accepted");
  await request(a, ticket(2, 1), "duplicate");
  await request(a, ticket(2, 2), "accepted");
  await request(a, ticket(2, 3), "full");
  await request(outsider.port2, { op: "cancel", seq: 1 }, "missing");
  await request(a, { op: "cancel", seq: 1 }, "cancelled");
  await request(b, poll, "delivered", { from: 1, seq: 2, value: 12 });
  await request(b, poll, "empty");
  outsider.port2.close();
  broker.shutdown(3);

  const samples = [];
  for (let i = 1; i <= 64; i++) {
    const start = performance.now();
    await Promise.all([
      request(a, ticket(2, i + 2), "accepted"),
      request(b, ticket(1, i), "accepted"),
    ]);
    await Promise.all([
      request(b, poll, "delivered", { from: 1, seq: i + 2, value: (i + 1) * 10 + 2 }),
      request(a, poll, "delivered", { from: 2, seq: i, value: (i - 1) * 10 + 1 }),
    ]);
    samples.push(performance.now() - start);
  }
  samples.sort((x, y) => x - y);
  await request(a, ticket(2, 67), "accepted");
  broker.shutdown(1);
  await request(b, poll, "empty");
  await request(b, ticket(1, 65), "denied");
  const last = new MessageChannel();
  broker.attach(last.port1, 4, 2, 1);
  await request(last.port2, { op: "send", to: 2, seq: 1, value: 17 }, "accepted");
  broker.signOut();
  last.port2.close();
  const stats = broker.stats();
  return {
    ...stats, lost: stats.accepted - stats.delivered - stats.discarded - stats.queued,
    pairedRounds: samples.length, medianMs: samples[31], p95Ms: samples[60],
  };
}
