import { createHash, X509Certificate } from "node:crypto";
import { readFileSync } from "node:fs";
import { test, expect, chromium } from "@playwright/test";
import { startHttps } from "../https.mjs";

test("the HTTPS browser signs in, saves a task and signs out under the generated policy", async () => {
  const { SEMAPRAX_WORKBOARD_ROOT: root, SEMAPRAX_TEST_CERT: cert, SEMAPRAX_TEST_KEY: key } = process.env;
  test.skip(!root || !cert || !key, "set the Workboard root and temporary test certificate paths");
  const fixture = await startHttps(root, cert, key);
  let browser;
  try {
    // Limit the Chromium test exception to this fixture's ephemeral public key.
    // The Node transport check separately validates the certificate and name.
    const leaf = new X509Certificate(readFileSync(cert));
    const spki = leaf.publicKey.export({ type: "spki", format: "der" });
    const pin = createHash("sha256").update(spki).digest("base64");
    browser = await chromium.launch({ args: ["--ignore-certificate-errors-spki-list=" + pin] });
    const page = await browser.newPage();
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    await page.addInitScript(() => {
      window.policyErrors = [];
      document.addEventListener("securitypolicyviolation", e => window.policyErrors.push(e.violatedDirective));
    });
    const response = await page.goto(fixture.baseURL);
    expect(response.headers()["content-security-policy"]).toContain("frame-ancestors 'none'");
    await page.getByLabel("email").fill(fixture.email);
    await page.getByLabel("password").fill(fixture.password);
    await page.getByRole("button", { name: "Sign in" }).click();
    const signOut = page.getByRole("button", { name: "Sign out" });
    await expect(signOut).toBeVisible();
    const cookies = await page.context().cookies(fixture.baseURL);
    for (const name of ["__Host-sid", "__Host-csrfSeed"]) {
      expect(cookies.find(c => c.name === name)).toMatchObject({
        secure: true, httpOnly: true, path: "/", sameSite: "Strict",
      });
    }
    await page.goto(fixture.baseURL + "#/task/new");
    await page.getByLabel("title").fill("TLS task");
    await page.getByLabel("points").fill("7");
    const saved = page.waitForResponse(r => r.url() === fixture.baseURL + "api/task" && r.request().method() === "POST");
    await page.getByRole("button", { name: "Create" }).click();
    expect((await saved).status()).toBe(201);
    await expect(page.locator(".view-title")).toHaveText("TLS task");
    await signOut.click();
    await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
    expect(await page.evaluate(() => window.policyErrors)).toEqual([]);
    expect(errors).toEqual([]);
  } finally {
    await browser?.close();
    await fixture.stop();
  }
});
