// Opt-in browser walk through the generated support desk.
//   node browser.mjs <site from support-desk.spx> <playwright package> [chromium executable] [--split]
// With --split a loopback proxy serves the UI from its own root. It uses an installed Playwright, never downloads one, and stays on loopback.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createRequire } from "node:module";
import { scaleWalk, startRelay } from "./browser-scale.mjs";
import { SERVE, member, password, start, succeed } from "./client.mjs";
import { splitSite, startProxy } from "./split.mjs";

const split = process.argv.includes("--split");
const [site, playwright, executable] = process.argv.slice(2).filter((arg) => arg !== "--split");
if (!site || !playwright) {
  console.error("usage: node browser.mjs <support-desk site> <playwright package> [chromium executable] [--split]");
  process.exit(2);
}
const { chromium } = createRequire(import.meta.url)(path.resolve(playwright));
const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "semaprax-desk-browser-")));
const data = path.join(root, "data"), browsers = [], errors = [];
let desk = null, relay = null, proxy = null, url = null;

async function person(email, hash) {
  const browser = await chromium.launch({ headless: true, ...(executable && { executablePath: path.resolve(executable) }) });
  browsers.push(browser);
  const page = await browser.newPage();
  page.setDefaultTimeout(20_000);
  page.on("pageerror", (error) => errors.push(`${email}: ${error}`));
  page.on("request", (request) => {
    if (new URL(request.url()).origin !== url) errors.push(`${email}: request left the UI origin: ${request.url()}`);
  });
  await page.goto(url + "/" + hash);
  await page.getByLabel("email", { exact: true }).fill(email);
  await page.getByLabel("password", { exact: true }).fill(password(email));
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.getByRole("button", { name: "Sign out", exact: true }).waitFor();
  return page;
}
// A label can include its control and help, so match its beginning.
const field = (page, label) => page.getByLabel(new RegExp("^" + label));
const sees = (page, text) => page.locator("#main").getByText(text, { exact: true }).first().waitFor();
async function act(page, verb, label, value) {
  const form = page.getByRole("form", { name: verb, exact: true });
  await form.getByLabel(label).fill(value);
  await form.getByRole("button", { name: verb, exact: true }).click();
}
// A detail page that offers Edit. Retained entities offer no Delete beside it.
const remove = (page) => page.getByRole("button", { name: "Delete", exact: true });
async function editable(page, removable) {
  await page.getByRole("link", { name: "Edit", exact: true }).first().waitFor();
  if (removable) await remove(page).waitFor();
  else assert.equal(await remove(page).count(), 0);
}

try {
  const OPS = "ops@example.test", LEAD = "lead@one.test", AGENT = "agent@one.test", USER = "user@one.test";
  const roots = split ? splitSite(path.resolve(site), root) : null;
  const app = roots?.backend ?? path.resolve(site);
  succeed(app, ["--init-account", "--data", data], JSON.stringify({ ...member(OPS, 0, "Operator"), password: password(OPS) }));
  desk = await start(app, data, SERVE);
  // Browsers reach the desk through a relay, so that the walk can cut the connection.
  relay = await startRelay(desk.url);
  if (roots) proxy = await startProxy(roots.frontend, relay.url);
  url = (proxy ?? relay).url;
  const hire = async (by, row) => {
    const reply = await desk.create(by, "member", { ...row, password: password(row.email) });
    assert.equal(reply.status, 201, reply.text);
    return String(reply.value.id);
  };
  const ops = await desk.signIn(OPS);
  await hire(ops, member(LEAD, 1, "Lead"));
  const lead = await desk.signIn(LEAD);
  const agentId = await hire(lead, member(AGENT, 1, "Agent")), userId = await hire(lead, member(USER, 1, "Requester"));
  const contact = await desk.create(lead, "contact", { tenant: 1, member_id: Number(userId), name: "User One" });
  assert.equal(contact.status, 201, contact.text);

  // Submit. The first attempt is invalid and keeps the draft.
  const user = await person(USER, "#/ticket/new");
  await field(user, "Workspace number").fill("1");
  await field(user, "Requester contact").selectOption(String(contact.value.id));
  await field(user, "Current holder").selectOption({ label: USER });
  await field(user, "Subject").fill("VPN rejects my login");
  await field(user, "Priority").selectOption("Urgent");
  const create = user.getByRole("button", { name: "Create", exact: true });
  await create.click();
  await user.getByText("Describe the request in at most 4000 bytes.").first().waitFor();
  await field(user, "Details").fill("It stopped after the update.");
  await create.click();
  await user.waitForURL(/#\/ticket\/1$/);
  await sees(user, "Waiting");

  // Each staff change reaches the requester's open page without a reload.
  const agent = await person(AGENT, "#/ticket/1");
  await act(agent, "Assign", "Assignee", agentId);
  await sees(agent, "In progress");
  await sees(user, "In progress");
  await editable(agent, false);
  await agent.goto(url + "/#/reply/new");
  await field(agent, "Workspace number").fill("1");
  await field(agent, "Ticket").selectOption("1");
  await field(agent, "Addressee number").fill(userId);
  await field(agent, "Author").selectOption({ label: AGENT });
  await field(agent, "Message").fill("Please install version 8.");
  await agent.getByRole("button", { name: "Create", exact: true }).click();
  await agent.waitForURL(/#\/reply\/1$/);
  await editable(agent, false);
  await user.getByRole("link", { name: "Please install version 8.", exact: true }).waitFor();
  await agent.goto(url + "/#/ticket/1");
  await act(agent, "Resolve", "Resolution", "Installed version 8");
  await sees(agent, "Done");
  await sees(user, "Done");
  await sees(user, "Installed version 8");
  assert.equal(await user.getByRole("link", { name: "Edit", exact: true }).count(), 0);
  // Control. Contacts declare no deletion policy, so their writer keeps Delete.
  const boss = await person(LEAD, "#/contact/" + contact.value.id);
  await editable(boss, true);
  await boss.context().browser().close();

  await scaleWalk({ desk, relay, url, person, hire, ops, lead, agent, user, first: "VPN rejects my login",
    requester: { id: Number(userId), contact: contact.value.id } });
  assert.deepEqual(errors, []);
  console.log(split ? "support-desk-browser-split-ok" : "support-desk-browser-ok");
} finally {
  await Promise.allSettled(browsers.map((browser) => browser.close()));
  await proxy?.stop();
  await relay?.stop();
  await desk?.stop();
  fs.rmSync(root, { recursive: true, force: true });
}
