import { expect } from "@playwright/test";

// Call with a destination-specific locator. Wait for the rendered result
// (including history when present), not a guessed network idle interval.
export async function routeReads(page, baseURL, route, expected, ready) {
  const reads = [];
  const capture = (request) => {
    const url = new URL(request.url());
    if (url.pathname.startsWith("/api/")) reads.push(request.method() + " " + url.href);
  };
  page.on("request", capture);
  try {
    await page.goto(new URL("#/" + route, baseURL).href);
    await ready();
    const get = (path) => "GET " + new URL("api/" + path, baseURL).href;
    expect(reads[0]).toBe(get("session"));
    // Independent collection reads can arrive in either order. Keep duplicates.
    expect(reads.slice(1).sort()).toEqual(expected.map(get).sort());
  } finally { page.off("request", capture); }
}
