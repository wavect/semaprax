// Browser regression transport only; not a shipped client. It runs in a page
// on the generated server's origin and uses that page's signed-in session.
// It reads three rows and decides nothing: test-assignments.mjs passes the
// reply to the fieldwork.snapshot.* rules in src/domain.spx.
const LIMIT = 262144;

// Resolves to { status, value, pin }. A redirect, another origin, a body over
// the limit, invalid UTF-8 or a 200 that is not JSON rejects instead.
async function get(path, headers = {}) {
  const response = await fetch("/api/" + path, {
    headers, signal: AbortSignal.timeout(10000), cache: "no-store", credentials: "same-origin", mode: "same-origin", redirect: "error",
  });
  if (response.status !== 200) {
    await response.body?.cancel();
    return { status: response.status };
  }
  if (response.headers.get("content-type")?.split(";")[0].trim().toLowerCase() !== "application/json") throw new Error("server reply is not JSON");
  // Bound bytes before decoding or JSON parsing even for a faulty server.
  const reader = response.body.getReader(), decoder = new TextDecoder("utf-8", { fatal: true });
  let received = 0, text = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    received += value.length;
    if (received > LIMIT) {
      await reader.cancel();
      throw new Error("server response too large");
    }
    text += decoder.decode(value, { stream: true });
  }
  text += decoder.decode();
  return { status: 200, value: JSON.parse(text), pin: response.headers.get("x-semaprax-session") };
}

function word(value) {
  if (!Number.isSafeInteger(value) || value < 0) throw new TypeError("malformed server row");
  return BigInt(value);
}

// device is the registered device ID as a bigint. Resolves to the reply that
// refresh() in test-assignments.mjs takes: { status } for a refused read, or
// { status: 200, session, device, rows } with device null when the server
// does not show that row. A reply of the wrong shape is reported as 422.
export async function fetchAssignments(device) {
  if (typeof device !== "bigint" || device < 1n) throw new TypeError("device must be a positive bigint");
  const session = await get("session");
  if (session.status !== 200) return { status: session.status };
  if (!session.pin || !/^[0-9a-f]{64}$/.test(session.pin)) throw new Error("session pin missing");
  const headers = { "x-semaprax-session": session.pin };
  const own = await get("device/" + device, headers);
  if (own.status !== 200 && own.status !== 404) return { status: own.status };
  const list = await get("assignment", headers);
  if (list.status !== 200) return { status: list.status };
  try {
    if (!Array.isArray(list.value) || list.value.length > 32) throw new TypeError("malformed server row");
    return {
      status: 200,
      session: { member: word(session.value.id), team: word(session.value.team) },
      device: own.status === 200 ? { id: word(own.value.id), member: word(own.value.member_id), team: word(own.value.team) } : null,
      rows: list.value.map(row => ({ assignment: word(row.id), team: word(row.team), title: row.title })),
    };
  } catch (error) {
    if (!(error instanceof TypeError)) throw error;
    return { status: 422 };
  }
}
