import { expect, test } from "@playwright/test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_TICKETS_ROOT;
const ticket = { contact: "owner@example.test", message: "Initial message", note_code: "A1", urgent: false };
const edited = { ...ticket, message: "Updated message" };

async function tickets(page, check, { preload, requireCreateTicket = false } = {}) {
  test.skip(!root, "set SEMAPRAX_TICKETS_ROOT to the tickets.spx projection");
  const fixture = await start(root, undefined, { preload, requireCreateTicket });
  const url = path => new URL(path, fixture.baseURL).href;
  const button = name => page.getByRole("button", { name, exact: true });
  const alert = page.getByRole("alert"), review = button("Review current data");
  const requests = [], errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("request", req => {
    if (req.url().startsWith(url("api/"))) requests.push([req.method(), new URL(req.url()).pathname]);
  });
  const writes = () => requests.filter(([method]) => method !== "GET");
  const state = join(fixture.dataDir, "state.json");
  function published(rows, actions) {
    const snapshot = JSON.parse(readFileSync(state, "utf8"));
    expect(JSON.parse(snapshot.db).rows.ticket).toEqual(rows.map(row => ({ id: "1", ...row })));
    const audit = snapshot.audit.trim().split("\n").map(line => JSON.parse(line));
    expect(audit.map(({ seq, entity, id, action }) => [seq, entity, id, action]))
      .toEqual(actions.map((action, index) => [index + 1, "ticket", 1, action]));
    if (preload) expect(existsSync(join(fixture.dataDir, "db.json"))).toBe(false);
  }
  async function recover(control, detail = false) {
    await expect(button(control)).toHaveCount(0);
    await expect(page.locator("#main form")).toHaveCount(0);
    await expect(review).toBeVisible();
    const before = requests.length;
    await review.click();
    await expect(page).toHaveURL(url(detail ? "#/ticket/1" : "#/ticket"));
    if (detail) await expect(page.getByRole("link", { name: "Edit", exact: true })).toBeVisible();
    else await expect(page.getByRole("link", { name: "+ New Ticket", exact: true })).toBeVisible();
    const reads = requests.slice(before);
    expect(reads).toContainEqual(["GET", detail ? "/api/ticket/1" : "/api/ticket/window"]);
    expect(reads.every(([method]) => method === "GET")).toBe(true);
    await expect(review).toHaveCount(0);
  }
  try {
    await page.goto(url("#/ticket/new"));
    await page.getByLabel("Contact email", { exact: true }).fill(ticket.contact);
    await page.getByLabel("Message", { exact: true }).fill(ticket.message);
    await page.getByLabel("Note code", { exact: true }).fill(ticket.note_code);
    await check({ url, button, alert, review, writes, requests, state, published, recover });
    expect(errors).toEqual([]);
  } finally { await stop(fixture); }
}

async function ticketControls(page, busy) {
  const form = page.locator("#main form");
  const submit = form.locator('button[type="submit"]');
  const fields = ["Contact email", "Message", "Note code", "Urgent"]
    .map(name => form.getByLabel(name, { exact: true }));
  const saving = page.getByText("Saving…", { exact: true });
  if (busy) {
    await expect(form).toHaveAttribute("aria-busy", "true");
    await expect(saving).toBeVisible();
    for (const control of [...fields, submit]) await expect(control).toBeDisabled();
    // Bypass the disabled button to exercise the handler's own duplicate guard.
    // The deadline tests inspect every fetch immediately after this event.
    await form.dispatchEvent("submit", { bubbles: true, cancelable: true });
    await expect(submit).toBeDisabled();
  } else {
    await expect(form).not.toHaveAttribute("aria-busy", "true");
    await expect(saving).toBeHidden();
    for (const control of [...fields, submit]) await expect(control).toBeEnabled();
  }
  await expect(fields[0]).toHaveValue(ticket.contact);
  await expect(fields[1]).toHaveValue(ticket.message);
  await expect(fields[2]).toHaveValue(ticket.note_code);
  await expect(fields[3]).not.toBeChecked();
}

test("Tickets confirms published creates, edits and deletes despite mirror failure", async ({ page }) => {
  await tickets(page, async ({ url, button, alert, writes, published, recover }) => {
    const expected = [];
    async function commit(method, control) {
      const path = method === "POST" ? "/api/ticket" : "/api/ticket/1";
      expected.push([method, path]);
      const response = page.waitForResponse(r => r.request().method() === method && r.url() === url(path));
      await button(control).click();
      const result = await response;
      expect(result.status()).toBe(503);
      expect(await result.json()).toMatchObject({ committed: true });
      await expect(alert).toContainText("Change saved");
      await recover(control, method === "PUT");
      expect(writes()).toEqual(expected);
    }

    await commit("POST", "Create");
    published([ticket], ["create"]);
    await page.goto(url("#/ticket/1/edit"));
    await page.getByLabel("Message", { exact: true }).fill(edited.message);
    await commit("PUT", "Save");
    await expect(page.locator("#main").getByText(edited.message, { exact: true }).first()).toBeVisible();
    published([edited], ["create", "update"]);
    page.once("dialog", dialog => dialog.accept());
    await commit("DELETE", "Delete");
    published([], ["create", "update", "delete"]);
  }, { preload: new URL("./recovery-fault.mjs", import.meta.url) });
});

test("Tickets reviews a lost create reply without replaying the write", async ({ page }) => {
  await tickets(page, async ({ url, button, alert, review, requests, writes, published }) => {
    await page.route(url("api/ticket"), async route => {
      const saved = await route.fetch();
      expect(saved.status()).toBe(201);
      expect(await saved.json()).toEqual({ id: 1, ...ticket });
      await route.abort("failed");
    }, { times: 1 });
    await button("Create").click();
    await expect(alert).toContainText("Request failed");
    await expect(alert).toContainText("may have been saved");
    await expect(button("Create")).toHaveCount(0);
    await expect(page.locator("#main form")).toHaveCount(0);
    const beforeReview = requests.length;
    await expect(review).toBeVisible();
    await button("Return to draft").click();
    await ticketControls(page, false);
    await expect(page.getByLabel("Message", { exact: true })).toHaveValue(ticket.message);
    await expect(button("Create")).toBeEnabled();
    await expect(alert).toContainText("may have been saved");
    await review.click();
    await expect(page).toHaveURL(url("#/ticket"));
    await expect(page.getByRole("link", { name: "+ New Ticket", exact: true })).toBeVisible();
    await expect(review).toHaveCount(0);
    expect(requests.slice(beforeReview)).toContainEqual(["GET", "/api/ticket/window"]);
    expect(writes()).toEqual([["POST", "/api/ticket"]]);
    published([ticket], ["create"]);
  });
});

test("Tickets retains the draft when CSRF fails before dispatch", async ({ page }) => {
  await tickets(page, async ({ url, button, alert, review, requests, writes, state }) => {
    await page.route(url("api/session/csrf"), route => route.abort("failed"), { times: 1 });
    await button("Create").click();
    await expect(alert).toContainText("No change was sent");
    await expect(review).toHaveCount(0);
    await expect(button("Create")).toBeEnabled();
    await expect(page.getByLabel("Contact email", { exact: true })).toHaveValue(ticket.contact);
    await expect(page.getByLabel("Message", { exact: true })).toHaveValue(ticket.message);
    await expect(page.getByLabel("Note code", { exact: true })).toHaveValue(ticket.note_code);
    expect(requests).toContainEqual(["GET", "/api/session/csrf"]);
    expect(writes()).toEqual([]);
    expect(existsSync(state)).toBe(false);
  });
});

// Trigger expiry deterministically. The browser receives a real AbortSignal on
// each fetch, including the request that commits the ticket on the server.
async function controlDeadlines(page) {
  await page.addInitScript(() => {
    const timers = new Map(), calls = [];
    AbortSignal.timeout = ms => {
      const controller = new AbortController();
      timers.set(controller.signal, { controller, ms, id: timers.size });
      return controller.signal;
    };
    const fetch = window.fetch.bind(window);
    window.deadline = { calls };
    window.fetch = async (url, options = {}) => {
      const { method = "GET", signal } = options;
      const path = new URL(url, location.href).pathname;
      const timer = timers.get(signal);
      calls.push([method, path, timer?.ms, timer?.id]);
      const response = await fetch(url, options);
      if (method === "POST" && path === "/api/ticket") {
        // Headers arrived. Hold only body consumption until its own signal fires.
        response.text = () => new Promise((resolve, reject) => {
          signal.addEventListener("abort", () => reject(signal.reason), { once: true });
          window.deadline.bodyStatus = response.status;
        });
      }
      return response;
    };
    window.deadline.expire = () => {
      const last = [...timers.values()].at(-1);
      last.controller.abort(new DOMException("Deadline expired", "TimeoutError"));
    };
  });
}

test("Tickets deadline before CSRF headers leaves the draft unsent", async ({ page }) => {
  await controlDeadlines(page);
  await tickets(page, async ({ url, button, alert, review, writes, state }) => {
    let held;
    await page.route(url("api/session/csrf"), route => { held = route; }, { times: 1 });
    try {
      await button("Create").click();
      await expect.poll(() => !!held).toBe(true);
      await ticketControls(page, true);
      expect(await page.evaluate(() => window.deadline.calls)).toEqual([
        ["GET", "/api/session/csrf", 30000, 0],
      ]);
      await page.evaluate(() => window.deadline.expire());
      await expect(alert).toContainText("No change was sent");
      await ticketControls(page, false);
      await expect(review).toHaveCount(0);
      await expect(button("Create")).toBeEnabled();
      await expect(page.getByLabel("Contact email", { exact: true })).toHaveValue(ticket.contact);
      await expect(page.getByLabel("Message", { exact: true })).toHaveValue(ticket.message);
      await expect(page.getByLabel("Note code", { exact: true })).toHaveValue(ticket.note_code);
      expect(writes()).toEqual([]);
      expect(existsSync(state)).toBe(false);
    } finally { await held?.abort(); }
  });
});

test("Tickets deadline during a committed POST body allows review without replay", async ({ page }) => {
  await controlDeadlines(page);
  await tickets(page, async ({ button, alert, writes, published, recover }) => {
    await button("Create").click();
    await expect.poll(() => page.evaluate(() => window.deadline.bodyStatus)).toBe(201);
    await ticketControls(page, true);
    published([ticket], ["create"]);
    expect(await page.evaluate(() => window.deadline.calls)).toEqual([
      ["GET", "/api/session/csrf", 30000, 0],
      ["POST", "/api/ticket", 30000, 1],
    ]);
    await page.evaluate(() => window.deadline.expire());
    await expect(alert).toContainText("Request failed");
    await expect(alert).toContainText("may have been saved");
    await recover("Create");
    expect(await page.evaluate(() => window.deadline.calls.slice(2))).toEqual([
      ["GET", "/api/ticket/window", 30000, 2],
    ]);
    expect(writes()).toEqual([["POST", "/api/ticket"]]);
    published([ticket], ["create"]);
  });
});

test("Tickets retries a lost create reply with the same ticket", async ({ page }) => {
  await tickets(page, async ({ url, button, alert, review, writes, published }) => {
    const csrf = page.waitForResponse(url("api/session/csrf"));
    const tickets = [];
    page.on("request", request => {
      if (request.method() === "POST" && request.url() === url("api/ticket")) {
        tickets.push(request.headers()["x-semaprax-create-ticket"]);
      }
    });
    await page.route(url("api/ticket"), async route => {
      const saved = await route.fetch();
      expect(saved.status()).toBe(201);
      expect(await saved.json()).toEqual({ id: 1, ...ticket });
      await route.abort("failed");
    }, { times: 1 });
    await button("Create").click();
    expect((await csrf).headers()["x-semaprax-require-create-ticket"]).toBe("1");
    await expect(alert).toContainText("may have been saved");
    await button("Return to draft").click();
    await ticketControls(page, false);
    const response = page.waitForResponse(r => r.request().method() === "POST" && r.url() === url("api/ticket"));
    await button("Create").click();
    expect((await response).status()).toBe(409);
    await expect(review).toBeVisible();
    expect(tickets).toHaveLength(2);
    expect(tickets[0]).toMatch(/^[0-9a-f]{112}$/);
    expect(tickets[1]).toBe(tickets[0]);
    expect(writes()).toEqual([["POST", "/api/ticket"], ["POST", "/api/ticket"]]);
    published([ticket], ["create"]);
  }, { requireCreateTicket: true });
});

test("Tickets compares a committed edit with its submitted snapshot after a lost reply", async ({ page }) => {
  await tickets(page, async ({ url, button, alert, requests, writes, published }) => {
    await button("Create").click();
    await expect(page).toHaveURL(url("#/ticket/1"));
    await page.goto(url("#/ticket/1/edit"));
    const message = page.getByLabel("Message", { exact: true });
    await expect(message).toHaveValue(ticket.message);
    await message.fill(edited.message);
    await page.route(url("api/ticket/1"), async route => {
      if (route.request().method() !== "PUT") return route.continue();
      const saved = await route.fetch();
      expect(saved.status()).toBe(200);
      await route.abort("failed");
    }, { times: 1 });
    await button("Save").click();
    await expect(alert).toContainText("Request failed");
    await expect(message).toHaveValue(edited.message);
    await message.fill("Changed after submission");
    const before = requests.length;
    await button("Compare changes").click();
    const changes = page.getByRole("region", { name: "Stored changes" });
    await expect(changes).toContainText("Stored values match your submission.");
    await expect(changes.getByRole("button", { name: "Reapply my edits", exact: true })).toHaveCount(0);
    await expect(message).toHaveValue("Changed after submission");
    expect(requests.slice(before)).toEqual([["GET", "/api/ticket/1"]]);
    expect(writes()).toEqual([["POST", "/api/ticket"], ["PUT", "/api/ticket/1"]]);
    published([edited], ["create", "update"]);
    await button("Continue editing").click();
    await expect(button("Review current data")).toHaveCount(0);
    await expect(message).toHaveValue("Changed after submission");
    expect(requests.slice(before)).toEqual([["GET", "/api/ticket/1"]]);
    await button("Save").click();
    await expect(page).toHaveURL(url("#/ticket/1"));
    published([{ ...ticket, message: "Changed after submission" }], ["create", "update", "update"]);
  });
});

test("Tickets compares an undelivered edit and retains its row guard", async ({ page }) => {
  await tickets(page, async ({ url, button, alert, requests, writes, published }) => {
    await button("Create").click();
    await expect(page).toHaveURL(url("#/ticket/1"));
    await page.goto(url("#/ticket/1/edit"));
    const message = page.getByLabel("Message", { exact: true });
    await expect(message).toHaveValue(ticket.message);
    await message.fill(edited.message);
    let originalGuard;
    await page.route(url("api/ticket/1"), async route => {
      if (route.request().method() !== "PUT") return route.continue();
      originalGuard = route.request().headers()["x-semaprax-if-row"];
      await route.abort("failed");
    }, { times: 1 });
    await button("Save").click();
    await expect(alert).toContainText("Request failed");
    await expect(message).toHaveValue(edited.message);
    const before = requests.length;
    await button("Compare changes").click();
    const changes = page.getByRole("region", { name: "Stored changes" });
    await expect(changes).toContainText("Stored values differ from your submission.");
    await expect(changes).toContainText("Stored values match again.");
    expect(requests.slice(before)).toEqual([["GET", "/api/ticket/1"]]);
    expect(writes()).toEqual([["POST", "/api/ticket"], ["PUT", "/api/ticket/1"]]);
    published([ticket], ["create"]);
    expect(originalGuard).toMatch(/^[a-f0-9]{64}$/);
    const response = page.waitForResponse(r => r.url() === url("api/ticket/1") && r.request().method() === "PUT");
    await button("Save").click();
    const saved = await response;
    expect(saved.status()).toBe(200);
    expect(saved.request().headers()["x-semaprax-if-row"]).toBe(originalGuard);
    await expect(page).toHaveURL(url("#/ticket/1"));
    published([edited], ["create", "update"]);
  });
});

test("Tickets compares only while the interrupted editor is current", async ({ page }) => {
  await tickets(page, async ({ url, button, review, writes, published }) => {
    await button("Create").click();
    await expect(page).toHaveURL(url("#/ticket/1"));
    await page.goto(url("#/ticket/1/edit"));
    const row = url("api/ticket/1");
    await page.getByLabel("Message", { exact: true }).fill(edited.message);
    await page.route(row, route => route.abort(), { times: 1 });
    await button("Save").click();
    const compare = button("Compare changes");
    await expect(compare).toBeVisible();
    const original = await compare.elementHandle();
    const held = new Promise(resolve => page.route(row, resolve, { times: 1 }));
    await compare.click();
    const route = await held;
    const response = await route.fetch();
    await review.click();
    await expect(page.getByRole("link", { name: "Edit", exact: true })).toBeVisible();
    await route.fulfill({ response });
    await expect.poll(() => original.evaluate(node => node.disabled)).toBe(false);
    expect(await original.evaluate(node => node.parentElement.textContent)).not.toContain("your submission");
    await expect(compare).toHaveCount(0);
    await expect(page).toHaveURL(url("#/ticket/1"));
    expect(writes()).toEqual([["POST", "/api/ticket"], ["PUT", "/api/ticket/1"]]);
    published([ticket], ["create"]);
  });
});

test("Tickets checks a committed submission after a lost reply", async ({ page }) => {
  await tickets(page, async ({ url, button, alert, requests, writes, published }) => {
    let original;
    await page.route(url("api/ticket"), async route => {
      original = route.request().headers();
      const saved = await route.fetch();
      expect(saved.status()).toBe(201);
      await route.abort("failed");
    }, { times: 1 });
    await button("Create").click();
    await expect(alert).toContainText("may have been saved");
    const check = button("Check submission");
    await expect(check).toBeVisible();
    const before = requests.length;
    const response = page.waitForResponse(r => r.url() === url("api/ticket/once") && r.request().method() === "GET");
    await check.click();
    const checked = await response;
    expect(checked.status()).toBe(200);
    expect(await checked.json()).toEqual({ committed: true });
    const headers = checked.request().headers();
    for (const name of ["x-semaprax-create-ticket", "x-semaprax-source", "x-semaprax-projection"]) {
      expect(Boolean(headers[name]) && headers[name] === original[name]).toBe(true);
    }
    expect(/^[a-f0-9]{112}$/.test(headers["x-semaprax-create-ticket"])).toBe(true);
    expect("x-semaprax-session" in headers || "x-csrf-token" in headers).toBe(false);
    await expect(alert).toContainText("Submission saved");
    await expect(button("Return to draft")).toHaveCount(0);
    await expect(button("Create")).toHaveCount(0);
    expect(requests.slice(before)).toEqual([["GET", "/api/ticket/once"]]);
    expect(writes()).toEqual([["POST", "/api/ticket"]]);
    published([ticket], ["create"]);
  }, { requireCreateTicket: true });
});

test("Tickets checks an unsent submission before a manual same-ticket resume", async ({ page }) => {
  await tickets(page, async ({ url, button, alert, requests, writes, published }) => {
    const tokens = [];
    page.on("request", request => {
      if (request.method() === "POST" && request.url() === url("api/ticket"))
        tokens.push(request.headers()["x-semaprax-create-ticket"]);
    });
    await page.route(url("api/ticket"), route => route.abort("failed"), { times: 1 });
    await button("Create").click();
    await expect(alert).toContainText("may have been saved");
    const before = requests.length;
    const result = page.waitForResponse(r => r.url() === url("api/ticket/once") && r.request().method() === "GET");
    await button("Check submission").click();
    expect(await (await result).json()).toEqual({ committed: false });
    await expect(alert).toContainText("No commit confirmed");
    await expect(alert).toContainText(/in.flight/i);
    expect(requests.slice(before)).toEqual([["GET", "/api/ticket/once"]]);
    await button("Return to draft").click();
    await ticketControls(page, false);
    await button("Create").click();
    await expect(page).toHaveURL(url("#/ticket/1"));
    expect(tokens).toHaveLength(2);
    expect(/^[a-f0-9]{112}$/.test(tokens[0]) && tokens[1] === tokens[0]).toBe(true);
    expect(writes()).toEqual([["POST", "/api/ticket"], ["POST", "/api/ticket"]]);
    published([ticket], ["create"]);
  }, { requireCreateTicket: true });
});

test("Tickets leaves malformed status uncertain and ignores a late answer after navigation", async ({ page }) => {
  await tickets(page, async ({ url, button, alert, requests, writes }) => {
    await page.route(url("api/ticket"), route => route.abort("failed"), { times: 1 });
    await button("Create").click();
    await expect(button("Check submission")).toBeVisible();
    const before = requests.length;
    await page.route(url("api/ticket/once"), route => route.fulfill({ status: 200, json: { committed: "true" } }), { times: 1 });
    await button("Check submission").click();
    await expect(alert).toContainText("Cannot confirm submission");
    await expect(button("Check submission")).toBeVisible();
    expect(requests.slice(before)).toEqual([["GET", "/api/ticket/once"]]);
    let release, seen;
    const held = new Promise(resolve => { release = resolve; });
    const ready = new Promise(resolve => { seen = resolve; });
    try {
      await page.route(url("api/ticket/once"), async route => {
        const response = await route.fetch();
        seen();
        await held;
        await route.fulfill({ response });
      }, { times: 1 });
      await button("Check submission").click();
      await ready;
      await page.evaluate(() => { location.hash = "#/ticket"; });
      await expect(page.getByRole("link", { name: "+ New Ticket", exact: true })).toBeVisible();
      const reply = page.waitForResponse(url("api/ticket/once"));
      release();
      expect((await reply).status()).toBe(200);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => resolve())));
      await expect(page).toHaveURL(url("#/ticket"));
      await expect(page.locator("body")).not.toContainText(/No commit confirmed|Submission saved|Cannot confirm submission/);
      expect(writes()).toEqual([["POST", "/api/ticket"]]);
      expect(JSON.stringify(requests)).not.toContain(ticket.contact);
    } finally { release(); }
  }, { requireCreateTicket: true });
});

test("Tickets can check a rejected duplicate ticket without retrying again", async ({ page }) => {
  await tickets(page, async ({ url, button, alert, requests, writes, published }) => {
    await page.route(url("api/ticket"), async route => {
      expect((await route.fetch()).status()).toBe(201);
      await route.abort("failed");
    }, { times: 1 });
    await button("Create").click();
    await button("Return to draft").click();
    const duplicate = page.waitForResponse(r => r.url() === url("api/ticket") && r.request().method() === "POST");
    await button("Create").click();
    expect((await duplicate).status()).toBe(409);
    await expect(button("Check submission")).toBeVisible();
    const before = requests.length;
    await button("Check submission").click();
    await expect(alert).toContainText("Submission saved");
    expect(requests.slice(before)).toEqual([["GET", "/api/ticket/once"]]);
    expect(writes()).toEqual([["POST", "/api/ticket"], ["POST", "/api/ticket"]]);
    published([ticket], ["create"]);
  }, { requireCreateTicket: true });
});
