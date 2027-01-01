import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

test("served text lengths match browser UTF-8 bytes and string iteration as bigint", async ({ page }) => {
  const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(root);
  try {
    await page.goto(fixture.baseURL);
    const mismatches = await page.evaluate(async () => {
      const { len, lenChars } = await import("/runtime.js");
      const encoder = new TextEncoder();
      const failures = [];
      function check(label, text) {
        const bytes = len(text), chars = lenChars(text);
        const expectedBytes = BigInt(encoder.encode(text).length);
        const expectedChars = BigInt(Array.from(text).length);
        if (bytes !== expectedBytes || chars !== expectedChars) {
          failures.push({ label, bytes, chars, expectedBytes, expectedChars });
        }
      }
      for (const text of [
        "", "ASCII\0\r\n", "\x7f\u0080\u07ff\u0800\ud7ff\ue000\uffff",
        "\ud800", "\udfff", "\udfff\ud800", "\ud800a\udfff", "\ud800\ud800\udc00\udfff",
        "\ud800\udc00", "\udbff\udfff", "é e\u0301 東京 👩‍💻",
      ]) check(JSON.stringify(text), text);
      for (const boundary of [16, 32, 64, 128, 256, 1024, 4096, 65536]) {
        for (const n of [boundary - 1, boundary, boundary + 1]) {
          const prefix = "a".repeat(n);
          check("ASCII " + n, prefix);
          check("pair at " + n, prefix + "😀終");
        }
      }
      check("large ASCII", "a".repeat(1 << 20));
      check("large mixed", "aé終😀\ud800".repeat(65536));
      return failures;
    });
    expect(mismatches).toEqual([]);
  } finally { await stop(fixture); }
});
