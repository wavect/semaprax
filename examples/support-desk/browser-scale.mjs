// Second part of the browser walk: search, pages, role isolation and recovery
// on a list of 120 synthetic tickets. It holds no desk rule. Expected lists
// come from the rows this file submits, in the order it submits them.
import assert from "node:assert/strict";
import net from "node:net";
import { member } from "./client.mjs";

const PAGE = 25, CASES = 120, TOPICS = ["toner", "badge", "laptop"];
const PEER = "peer@one.test", RIVAL = "lead@two.test";

/** A loopback connection to the desk that can be cut and restored. */
export async function startRelay(target) {
  const port = Number(new URL(target).port), open = new Set();
  let down = false;
  const listener = net.createServer((client) => {
    client.on("error", () => {});
    if (down) return client.destroy();
    const upstream = net.connect(port, "127.0.0.1");
    const close = () => { open.delete(close); client.destroy(); upstream.destroy(); };
    open.add(close);
    upstream.on("error", close);
    upstream.on("close", close);
    client.on("close", close);
    client.pipe(upstream);
    upstream.pipe(client);
  });
  await new Promise((resolve, reject) => { listener.once("error", reject); listener.listen(0, "127.0.0.1", resolve); });
  const cut = () => { down = true; for (const close of [...open]) close(); };
  return {
    url: "http://127.0.0.1:" + listener.address().port,
    cut,
    restore() { down = false; },
    stop: () => new Promise((resolve) => { cut(); listener.close(resolve); }),
  };
}

const main = (page) => page.locator("#main");
const button = (page, name) => page.getByRole("button", { name, exact: true });
const search = (page, text) => page.getByLabel("search", { exact: true }).fill(text);
const live = (page, text) => page.locator("#who .live").getByText(text, { exact: true }).waitFor();
const count = (page, number, pages, total) =>
  main(page).locator(".pager").getByText(`Page ${number} of ${pages} · ${total} rows`, { exact: true }).waitFor();

// The pager and the rows are drawn together. Compare the exact page of the
// whole expected list, so a missing, repeated or foreign row fails alike.
async function shows(page, subjects, number = 1) {
  const pages = Math.max(1, Math.ceil(subjects.length / PAGE));
  await count(page, number, pages, subjects.length);
  assert.deepEqual(await main(page).locator("tbody tr td:nth-child(2)").allTextContents(),
    subjects.slice((number - 1) * PAGE, number * PAGE));
  assert.equal(await button(page, "‹ Prev").isDisabled(), number === 1);
  assert.equal(await button(page, "Next ›").isDisabled(), number === pages);
}

/**
 * Continue with the agent's and the requester's signed-in pages.
 * `first` is the subject of the one ticket that already exists.
 */
export async function scaleWalk({ desk, relay, url, person, hire, ops, lead, agent, user, requester, first }) {
  const created = async (by, entity, row) => {
    const reply = await desk.create(by, entity, row);
    assert.equal(reply.status, 201, `${entity}: ${reply.text}`);
    return reply.value.id;
  };
  const submit = (by, tenant, owner, subject, topic, priority = "Normal") => created(by, "ticket", {
    tenant, contact_id: owner.contact, member_id: owner.id, subject, details: `Needs help with ${topic}.`,
    priority, stage: "Open", requester: 0, resolution: "",
  });
  const visit = (page, hash) => page.goto(url + "/" + hash);
  let documents = 0;
  for (const page of [agent, user]) page.on("request", (request) => { documents += request.resourceType() === "document"; });

  // ---- synthetic rows: two requesters in one workspace, one lead in another ----
  const peer = { id: Number(await hire(lead, member(PEER, 1, "Requester"))) };
  peer.contact = await created(lead, "contact", { tenant: 1, member_id: peer.id, name: "Peer One" });
  await hire(ops, member(RIVAL, 2, "Lead"));
  const rival = await desk.signIn(RIVAL);
  rival.contact = await created(rival, "contact", { tenant: 2, member_id: rival.id, name: "Lead Two" });
  const cases = [], foreign = [];
  for (let n = 0; n < CASES; n++) {
    const row = { subject: `Case ${String(n).padStart(3, "0")}`, topic: TOPICS[n % 3], urgent: n % 6 === 0, own: n % 4 === 0 };
    row.id = await submit(lead, 1, row.own ? requester : peer, row.subject, row.topic, row.urgent ? "Urgent" : "Normal");
    cases.push(row);
  }
  for (let n = 0; n < 3; n++) {
    foreign.push(`Other ${n}`);
    await submit(rival, 2, rival, foreign[n], "toner");
  }
  await created(lead, "note", { tenant: 1, ticket_id: 1, member_id: lead.id, body: "Known fault in version 7" });
  const pick = (test) => cases.filter(test).map((row) => row.subject);
  const everything = () => [first, ...pick(() => true)], toner = () => pick((row) => row.topic === "toner");

  // ---- staff: every page once, then search, filter and return ----
  await visit(agent, "#/note");
  await count(agent, 1, 1, 1);
  await visit(agent, "#/ticket");
  await button(agent, "List").click();
  const pages = Math.ceil(everything().length / PAGE);
  for (let number = 1; number <= pages; number++) {
    if (number > 1) await button(agent, "Next ›").click();
    await shows(agent, everything(), number);
  }
  await button(agent, "‹ Prev").click();
  await shows(agent, everything(), pages - 1);

  // A search matches details as well as the subject, ignores case and starts on page 1.
  await search(agent, "TONER");
  await shows(agent, toner());
  await button(agent, "Next ›").click();
  await shows(agent, toner(), 2);
  await agent.getByRole("link", { name: "view", exact: true }).first().click();
  await agent.getByRole("link", { name: "Back to list", exact: true }).click();
  await shows(agent, toner(), 2);
  assert.equal(await agent.getByLabel("search", { exact: true }).inputValue(), "TONER");
  const priority = agent.getByLabel("filter priority", { exact: true });
  await priority.selectOption("Urgent");
  await shows(agent, pick((row) => row.topic === "toner" && row.urgent));
  await priority.selectOption("");
  await shows(agent, toner());
  await search(agent, "no such request");
  await shows(agent, []);
  await search(agent, "TONER");
  await shows(agent, toner());
  await button(agent, "Next ›").click();
  await shows(agent, toner(), 2);

  // ---- the same questions from other roles ----
  const own = [first, ...pick((row) => row.own)], hidden = cases.find((row) => !row.own);
  await visit(user, "#/ticket");
  await button(user, "List").click();
  await shows(user, own);
  await button(user, "Next ›").click();
  await shows(user, own, 2);
  await search(user, hidden.subject);
  await shows(user, []);
  const refused = async (page) => {
    await visit(page, "#/ticket/" + hidden.id);
    await main(page).getByText(`Ticket ${hidden.id} not found.`).waitFor();
    assert.ok(!(await main(page).textContent()).includes(hidden.subject));
  };
  await refused(user);
  // Internal notes stay with staff, in their list and in the count on the ticket.
  await visit(user, "#/note");
  await count(user, 1, 1, 0);
  await visit(user, "#/ticket/1");
  await main(user).getByRole("heading", { name: "Note (via ticket_id) · 0", exact: true }).waitFor();
  await visit(user, "#/ticket");
  await search(user, "toner");
  const ownToner = pick((row) => row.own && row.topic === "toner");
  await shows(user, ownToner);
  for (const [email, expected] of [[RIVAL, foreign], ["ops@example.test", []]]) {
    const page = await person(email, "#/ticket");
    await button(page, "List").click();
    await shows(page, expected);
    await search(page, "toner");
    await shows(page, expected);
    await refused(page);
    await page.context().browser().close();
  }

  // ---- outage while reading: rows stay, then both screens catch up ----
  await live(agent, "Live");
  await live(user, "Live");
  relay.cut();
  await live(agent, "Connecting…");
  await live(user, "Connecting…");
  // The lead works directly on the server. The requester may see only the second ticket.
  const before = toner();
  for (const [owner, isOwn] of [[peer, false], [requester, true]]) {
    const row = { subject: `Case ${cases.length}`, topic: "toner", urgent: false, own: isOwn };
    row.id = await submit(lead, 1, owner, row.subject, row.topic);
    cases.push(row);
  }
  await shows(agent, before, 2);
  await shows(user, ownToner);
  relay.restore();
  await shows(agent, toner(), 2);
  await shows(user, [...ownToner, cases.at(-1).subject]);
  await live(agent, "Live");
  await live(user, "Live");

  // ---- outage while paging: nothing stale stays, and Retry resumes the same read ----
  const failed = async () => {
    await agent.getByRole("alert").filter({ hasText: "Cannot reach the server" }).waitFor();
    assert.equal(await main(agent).locator("tbody tr, a, input, select").count(), 0);
  };
  const subjects = main(agent).locator("th:nth-child(2)");
  const normal = pick((row) => !row.urgent).reverse();
  await search(agent, "case");
  await priority.selectOption("Normal");
  for (const order of ["ascending", "descending"]) {
    await subjects.getByRole("button").click();
    await main(agent).locator(`th:nth-child(2)[aria-sort=${order}]`).waitFor();
  }
  await shows(agent, normal);
  relay.cut();
  await button(agent, "Next ›").click();
  await failed();
  // A Retry that also fails keeps the controls for the next one.
  const retry = await button(agent, "Retry").elementHandle();
  await retry.click();
  await retry.waitForElementState("hidden");
  await failed();
  relay.restore();
  await button(agent, "Retry").click();
  await shows(agent, normal, 2);
  assert.equal(await agent.getByLabel("search", { exact: true }).inputValue(), "case");
  assert.equal(await priority.inputValue(), "Normal");
  assert.equal(await subjects.getAttribute("aria-sort"), "descending");
  assert.equal(await button(agent, "List").getAttribute("aria-pressed"), "true");
  assert.match(await agent.getByRole("link", { name: "Export CSV", exact: true }).getAttribute("href"), /[?&]q=case(&|$)/);

  // Navigation, another account and a new login of the same account each start
  // afresh. Swapped cookies reach Retry without the notice another tab sends.
  for (const [email, expected] of [[null, everything()], ["agent@one.test", everything()], [PEER, pick((row) => !row.own)], ["agent@one.test", everything()]]) {
    const other = email && await person(email, "#/ticket");
    const cookies = other && await other.context().cookies();
    await other?.context().browser().close();
    await priority.selectOption("Normal");
    await subjects.getByRole("button").click();
    await main(agent).locator("th:nth-child(2)[aria-sort]").waitFor();
    relay.cut();
    await search(agent, "badge");
    await failed();
    if (!email) await visit(agent, "#/note");
    const reads = [], watch = (request) => { if (request.url().includes("/api/ticket")) reads.push(request.url()); };
    agent.on("request", watch);
    relay.restore();
    if (email) {
      await agent.context().clearCookies();
      await agent.context().addCookies(cookies);
      await button(agent, "Retry").click();
    } else await visit(agent, "#/ticket");
    await button(agent, "List").click();
    await shows(agent, expected);
    agent.off("request", watch);
    assert.ok(reads.length > 0);
    for (const read of reads) assert.doesNotMatch(read, /[?&](q|sort|dir|filter\.\w+)=/);
    assert.equal(await agent.getByLabel("search", { exact: true }).inputValue(), "");
    assert.equal(await priority.inputValue(), "");
  }
  await search(agent, "toner");
  await shows(agent, toner());
  await live(agent, "Live");

  // ---- outage while submitting: the draft stays and one ticket results ----
  const subject = `Case ${cases.length}`;
  const field = (label) => user.getByLabel(new RegExp("^" + label));
  await visit(user, "#/ticket/new");
  await field("Workspace number").fill("1");
  await field("Requester contact").selectOption(String(requester.contact));
  await field("Current holder").selectOption(String(requester.id));
  await field("Subject").fill(subject);
  await field("Details").fill("Needs help with toner.");
  relay.cut();
  await button(user, "Create").click();
  await user.getByText("Request failed. No change was sent. Check the connection and try again.").first().waitFor();
  assert.equal(await field("Subject").inputValue(), subject);
  relay.restore();
  // The server commits the second attempt, but its reply never arrives.
  const replies = [], route = "**/api/ticket";
  await user.route(route, async (request) => {
    if (request.request().method() !== "POST") return request.continue();
    replies.push((await request.fetch()).status());
    return request.abort();
  });
  await button(user, "Create").click();
  await button(user, "Check submission").click();
  await user.getByText("Submission saved. Do not submit it again.").first().waitFor();
  assert.deepEqual(replies, [201]);
  await user.unroute(route);
  cases.push({ subject, topic: "toner", urgent: false, own: true });
  await button(user, "Review current data").click();
  await button(user, "List").click();
  await search(user, subject);
  await shows(user, [subject]);
  // The agent's open search receives it once, without a reload.
  await shows(agent, toner());
  assert.equal(documents, 0, "no page was reloaded");
}
