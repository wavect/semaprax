import { summary } from "./dashboard.mjs";
import { expect } from "@playwright/test";

// Fresh authenticated Task list. The policy requires stage == review.
export async function workflowPair(page, baseURL) {
  const title = '<img src=x onerror="throw 1"> & "literal"';
  const points = "9007199254740993";
  const detail = page.locator("#main > div > .custom-view.is-highlighted");
  const preview = page.locator('form section[aria-label="Draft preview"]');
  const checkView = async (card, badge) => {
    await expect(card.locator(".view-title")).toHaveText(title);
    await expect(card.locator(".view-subtitle")).toHaveText("Points " + points);
    await expect(card.locator(".view-badge")).toHaveText(badge);
    await expect(card.locator("img")).toHaveCount(0);
  };
  const button = (name) => page.getByRole("button", { name, exact: true });
  const board = async (field, state) => {
    await button("Board by " + field).click();
    const lanes = page.getByRole("region", { name: "Workflow by " + field });
    await expect(lanes.getByRole("heading")).toHaveText(["Open", "Done"]);
    const lane = lanes.getByRole("region", { name: state, exact: true });
    await expect(lane.getByRole("listitem")).toHaveCount(1);
    return lane;
  };
  const back = () => page.getByRole("link", { name: "Back to list" }).click();
  await page.getByRole("link", { name: "+ New Task" }).click();
  const input = page.getByLabel("points");
  await expect(input).toBeVisible();
  const requests = [];
  const capture = (request) => requests.push(request.url());
  page.on("request", capture);
  try {
    await expect(input).toHaveValue("3");
    await expect(preview).toBeHidden();
    await page.getByLabel("title").fill(title);
    await expect(preview.locator(".view-subtitle")).toHaveText("Points 3");
    await input.fill("");
    await expect(preview).toBeHidden();
    await button("Create").click();
    await expect(input).toHaveAccessibleDescription("must be an integer within the signed 64-bit range");
    await expect(input).toHaveValue("");
    await input.fill("0");
    await expect(preview.locator(".view-subtitle")).toHaveText("Points 0");
    await input.fill("7");
    await expect(preview.locator(".view-subtitle")).toHaveText("Points 7");
    await expect(preview.locator(".is-highlighted")).toHaveCount(0);
    for (const invalid of ["", "-1", "9223372036854775808"]) {
      await input.fill(invalid);
      await expect(preview).toBeHidden();
      await expect(preview.locator(".custom-view")).toHaveCount(0);
      await input.fill(points);
      await checkView(preview.locator(".is-highlighted"), "Ready");
    }
    await input.fill("9223372036854775807");
    await expect(preview.locator(".view-failed")).toContainText("View unavailable");
    await expect(preview.locator(".view-subtitle")).toHaveCount(0);
    await input.fill(points);
    await checkView(preview.locator(".is-highlighted"), "Ready");
    await expect(preview.locator("a, button")).toHaveCount(0);
    expect(requests).toEqual([]);
  } finally { page.off("request", capture); }
  await button("Create").click();
  await expect(page).toHaveURL(new URL("#/task/1", baseURL).href);
  await checkView(detail, "Ready");
  await summary(page, baseURL, 1, "1 task · " + points + " points");
  await page.goto(new URL("#/task", baseURL).href);
  for (const field of ["stage", "review"]) {
    const lane = await board(field, "Open");
    await checkView(lane.locator(".custom-view.is-highlighted"), "Ready");
  }
  const edit = page.getByRole("link", { name: "Edit", exact: true });
  await edit.click();
  const stage = page.locator("form").getByRole("combobox", { name: "Delivery stage", exact: true });
  const review = page.locator("form").getByRole("combobox", { name: "Review status", exact: true });
  await expect(stage.locator("option")).toHaveText(["Open", "Done"]);
  await expect(review.locator("option")).toHaveText(["Open", "Done"]);
  await expect(page.getByLabel("points")).toHaveValue(points);
  await checkView(preview, "Ready");
  const puts = [];
  const track = (request) => { if (request.method() === "PUT") puts.push(request.postData()); };
  page.on("request", track);
  try {
    await stage.selectOption("Done");
    await expect(preview).toBeHidden();
    await expect(preview.locator(".custom-view")).toHaveCount(0);
    await button("Save").click();
    await expect(page.getByText("you are not allowed to save this Task")).toBeVisible();
    expect(puts).toHaveLength(0);
    // Bypassing the form must still hit the server's full-row check.
    const csrf = await page.request.get(new URL("api/session/csrf", baseURL).href);
    const denied = await page.request.put(new URL("api/task/1", baseURL).href, {
      headers: { "content-type": "application/json", "x-csrf-token": (await csrf.json()).token },
      data: `{"title":${JSON.stringify(title)},"points":${points},"stage":"Done","review":"Open"}`,
    });
    expect(denied.status()).toBe(403);
    expect(await denied.json()).toEqual({ error: "not allowed to update this Task" });
    await review.selectOption("Done");
    await checkView(preview, "Complete");
    expect(puts).toHaveLength(0);
    await button("Save").click();
    await checkView(detail, "Complete");
    expect(puts).toHaveLength(1);
    expect(puts[0]).toContain('"points":' + points);
  } finally { page.off("request", track); }

  await back();
  await board("review", "Done");
  await board("stage", "Done");
  await edit.click();
  for (const select of [stage, review]) await expect(select.locator("option")).toHaveText(["Done"]);

  // Read-only synthetic IDs beyond Number precision. The denied neighbor
  // must not inherit the editable row's identity, title or edit link.
  const url = new URL("api/task", baseURL).href;
  const list = url + "/window?page=1";
  const high = "9007199254740993", other = "9007199254740992";
  const deniedRow = `{"id":${other},"title":"Denied","points":1,"stage":"Done","review":"Open"}`;
  const project = (route) => route.fulfill({ contentType: "application/json", body:
    `{"page":1,"total":2,"rows":[{"id":${high},"title":${JSON.stringify(title)},"points":${points},"stage":"Open","review":"Open"},${deniedRow}]}` });
  await page.route(list, project);
  try {
    await page.goto(new URL("#/task", baseURL).href);
    const lane = await board("stage", "Open");
    await expect(lane.getByRole("link", { name: title })).toHaveAttribute("href", "#/task/" + high);
    await expect(edit).toHaveCount(1);
    await expect(edit).toHaveAttribute("href", "#/task/" + high + "/edit");
    await page.route(url + "/" + other, (route) => route.fulfill({
      contentType: "application/json", body: deniedRow,
    }), { times: 1 });
    await page.goto(new URL("#/task/" + other + "/edit", baseURL).href);
    await expect(page.getByText("You may not edit this Task.")).toBeVisible();
    await expect(button("Save")).toHaveCount(0);
  } finally { await page.unroute(list, project); }
}
