// Opt-in browser walk through the generated support desk.
//   node browser.mjs <site from support-desk.spx> <playwright package> [chromium executable]
// It uses an installed Playwright, never downloads one, and stays on loopback.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createRequire } from "node:module";
import { SERVE, member, password, start, succeed } from "./client.mjs";

const [site, playwright, executable] = process.argv.slice(2);
if (!site || !playwright) {
  console.error("usage: node browser.mjs <support-desk site> <playwright package> [chromium executable]");
  process.exit(2);
}
const { chromium } = createRequire(import.meta.url)(path.resolve(playwright));
const app = path.resolve(site), root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "semaprax-desk-browser-")));
const data = path.join(root, "data"), browsers = [], errors = [];
let desk = null;

async function person(email, hash) {
  const browser = await chromium.launch({ headless: true, ...(executable && { executablePath: path.resolve(executable) }) });
  browsers.push(browser);
  const page = await browser.newPage();
  page.setDefaultTimeout(20_000);
  page.on("pageerror", (error) => errors.push(`${email}: ${error}`));
  await page.goto(desk.url + "/" + hash);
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

try {
  const OPS = "ops@example.test", LEAD = "lead@one.test", AGENT = "agent@one.test", USER = "user@one.test";
  succeed(app, ["--init-account", "--data", data], JSON.stringify({ ...member(OPS, 0, "Operator"), password: password(OPS) }));
  desk = await start(app, data, SERVE);
  const hire = async (by, row) => {
    const reply = await desk.create(by, "member", { ...row, password: password(row.email) });
    assert.equal(reply.status, 201, reply.text);
    return String(reply.value.id);
  };
  await hire(await desk.signIn(OPS), member(LEAD, 1, "Lead"));
  const lead = await desk.signIn(LEAD);
  const agentId = await hire(lead, member(AGENT, 1, "Agent")), userId = await hire(lead, member(USER, 1, "Requester"));

  // Submit. The first attempt is invalid and keeps the draft.
  const user = await person(USER, "#/ticket/new");
  await field(user, "Workspace number").fill("1");
  await field(user, "Requester").selectOption({ label: USER });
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
  await agent.goto(desk.url + "/#/reply/new");
  await field(agent, "Workspace number").fill("1");
  await field(agent, "Ticket").selectOption("1");
  await field(agent, "Addressee number").fill(userId);
  await field(agent, "Author").selectOption({ label: AGENT });
  await field(agent, "Message").fill("Please install version 8.");
  await agent.getByRole("button", { name: "Create", exact: true }).click();
  await agent.waitForURL(/#\/reply\/1$/);
  await user.getByRole("link", { name: "Please install version 8.", exact: true }).waitFor();
  await agent.goto(desk.url + "/#/ticket/1");
  await act(agent, "Resolve", "Resolution", "Installed version 8");
  await sees(agent, "Done");
  await sees(user, "Done");
  await sees(user, "Installed version 8");
  assert.equal(await user.getByRole("link", { name: "Edit", exact: true }).count(), 0);
  assert.deepEqual(errors, []);
  console.log("support-desk-browser-ok");
} finally {
  await Promise.allSettled(browsers.map((browser) => browser.close()));
  await desk?.stop();
  fs.rmSync(root, { recursive: true, force: true });
}
