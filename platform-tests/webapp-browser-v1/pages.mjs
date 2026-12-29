// Run with the absolute path of a generated Workboard. Use descending
// database order so that taking the first N entries cannot pass.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3);
const base = 9007199254740991n;
const id = (n) => String(base + BigInt(n));
const task = Array.from({ length: 101 }, (_, i) => ({
  id: id(i + 1), title: i === 99 ? "Tea + 雪" : "Team " + (i + 1),
  points: String(i % 11), stage: i % 2 ? "Done" : "Open", review: i % 2 ? "Done" : "Open",
})).reverse();
const fixture = await start(resolve(process.argv[2]), { version: 1, rows: { task }, next: { task: id(102) } });
const api = (path, opts) => fetch(new URL("api/" + path, fixture.baseURL), { redirect: "error", ...opts });
async function read(path, status = 200, opts) {
  const res = await api(path, opts);
  assert.equal(res.status, status, path);
  return res.text();
}
const page = (query, status, opts) => read("task/page?" + query, status, opts);
try {
  const full = await read("task");
  assert.equal(JSON.parse(full).length, task.length);
  const byId = new Map([...full.matchAll(/\{"id":(\d+),[^{}]*\}/g)].map(([row, key]) => [key, row]));
  assert.equal(byId.size, 101);
  const expected = (ids, next) => '{"rows":[' + ids.map(n => byId.get(id(n))).join(",") + '],"next_after":' + (next ? id(next) : "null") + "}";
  const first = await page("limit=25");
  assert.equal(first, expected(Array.from({ length: 25 }, (_, i) => i + 1), 25));
  assert.equal(await page("limit=2"), expected([1, 2], 2));
  assert.equal(await page("after=" + id(2) + "&limit=2"), expected([3, 4], 4));
  assert.equal(await page("after=" + id(1) + "&limit=100"), expected(Array.from({ length: 100 }, (_, i) => i + 2)));
  assert.equal(await page("after=9223372036854775807&limit=1"), expected([]));
  assert.equal(await page("limit=1&q=tea+%2B+%E9%9B%AA&filter.stage=Done"), expected([100]));
  assert.equal(await page("limit=2&filter.stage=Open&filter.review=Done"), expected([]));
  assert.equal(await page("limit=1&after=" + id(98) + "&filter.stage=Done"), expected([100]));
  assert.equal(await page("limit=1&q=&filter.review=Open"), expected([1], 1));
  assert.equal(await page("limit=1&filter.stage=Done&after=" + id(1)), expected([2], 2));

  for (const bad of [
    "", "limit", "limit=", "limit=0", "limit=01", "limit=101", "limit=1e1", "limit=-1",
    "limit=2&%6Cimit=3", "limit=1&after=0", "limit=1&after=01", "limit=1&after=-1",
    "limit=1&after=9223372036854775808", "limit=1&after=1&after=2", "limit=1&",
    "limit=1&filter.stage=done", "limit=1&filter.title=Open", "limit=1&format=csv",
    "limit=1&filter.stage=Open&filter.%73tage=Done", "limit=1&q=ok&q=", "limit=1&q=%FF", "limit=1&q=%",
  ]) await page(bad, 400);
  // Compare raw rows to keep adjacent IDs above 2^53 distinguishable.
  const window = (query, status, opts) => read("task/window?" + query, status, opts);
  function block(page, matches) {
    const rows = matches.slice(25 * (page - 1), 25 * page).map(r => byId.get(r.id));
    return '{"page":' + page + ',"total":' + matches.length + ',"rows":[' + rows.join(",") + ']}';
  }
  for (const n of [1, 2, 4, 5, 6, 2147483647]) {
    assert.equal(await window("page=" + n), block(Math.min(n, 5), task));
  }
  assert.equal(await window("page=2&sort=id"), block(2, [...task].reverse()));
  assert.equal(await window("page=3&sort=id&dir=desc"), block(3, task));
  const points = [...task].sort((a, b) => Number(b.points) - Number(a.points));
  assert.equal(await window("page=2&sort=points&dir=desc"), block(2, points));
  const done = task.filter(r => r.stage === "Done");
  assert.equal(await window("page=3&filter.stage=Done"), block(2, done));
  assert.equal(await window("page=2&q=tea+%2B+%E9%9B%AA&filter.review=Done"), block(1, [task[1]]));
  assert.equal(await window("page=2&filter.stage=Done&filter.review=Open"), block(1, []));
  for (const bad of [
    "", "page", "page=", "page=0", "page=-1", "page=01", "page=1e2", "page=2147483648",
    "page=1&%70age=2", "page=1&limit=2", "page=1&after=1", "page=1&format=csv", "page=1&",
    "page=1&sort=", "page=1&sort=__proto__", "page=1&sort=title&sort=id", "page=1&dir=asc",
    "page=1&sort=id&dir=asc&dir=desc", "page=1&sort=id&dir=up", "page=1&q=%FF", "page=1&q=%",
    "page=1&stage=Open", "page=1&filter.stage=open", "page=1&filter.title=Open", "page=1&q=x&q=y",
  ]) assert.equal(await window(bad, 400), '{"error":"invalid window query"}');
  await window("page=1", 412, { headers: { "x-semaprax-source": "stale" } });
  await window("page=1", 401, { headers: { "x-semaprax-session": "invalid" } });
  await window("page=1", 403, { method: "DELETE" });
  const session = await api("session");
  assert.equal(session.status, 200);
  const pin = session.headers.get("x-semaprax-session");
  await session.text();
  assert.match(pin, /^[a-f0-9]{64}$/);
  await page("limit=1", 401, { headers: { "x-semaprax-session": "invalid" } });
  await page("limit=1", 403, { method: "DELETE" });
  const csrf = await api("session/csrf");
  const headers = { "x-semaprax-session": pin, "x-csrf-token": (await csrf.json()).token,
    cookie: csrf.headers.get("set-cookie").split(";")[0] };
  await page("limit=1", 405, { method: "DELETE", headers });
  await window("page=1", 405, { method: "DELETE", headers });
  // The label projection preserves stored order and exact IDs even though
  // pages explicitly sort by ID. Do not parse the wire integers as doubles.
  const groups = "~labels?entity=task&entity=member";
  const labels = task.map(({ id, title }) => '{"id":' + id + ',"label":' + JSON.stringify(title) + '}');
  const expectedLabels = '[{"entity":"task","labels":[' + labels.join(",") + ']},{"entity":"member","labels":[]}]';
  assert.equal(await read(groups, 200, { headers: { "x-semaprax-session": pin } }), expectedLabels);
  assert.equal(await read("~labels?%65ntity=ta%73k&entity=member"), expectedLabels);
  for (const bad of [
    "", "?", "?entity", "?entity=", "?entity=task&", "?entity=task&%65ntity=ta%73k",
    "?entity=task&entity=unknown", "?entity=task&entity=%FF", "?entity=task&entity=%",
    "?entity=task&q=Tea", "?entity=Task", "?entity=__proto__", "?entity=task%00",
  ]) {
    assert.equal(await read("~labels" + bad, 400), '{"error":"invalid label query"}');
  }
  await read(groups, 401, { headers: { "x-semaprax-session": "invalid" } });
  await read(groups, 403, { method: "DELETE" });
  await read(groups, 405, { method: "DELETE", headers });
  assert.equal(await read("task"), full);
  assert.equal(await read("audit"), "[]");
  console.log("Workboard 101 rows and first 25 response bytes", Buffer.byteLength(full), Buffer.byteLength(first));
} finally {
  await stop(fixture);
}

// A reverse run wraps both prefix sizes before the shuffled odd IDs arrive.
// The selector must switch to heap order. Equal keys span page boundaries,
// so breaking ties by ID (or reversing ties for desc) changes the wire rows.
const shuffled = Array.from({ length: 109 }, (_, i) => {
  const n = i < 55 ? 108 - i * 2 : (i * 43 % 54) * 2 + 1;
  const stage = n % 2 ? "Done" : "Open";
  return {
    id: id(n + 2), title: ["Tea 雪", "Tea Z", "Tea a", "Other"][n % 4],
    points: id(n % 3 + 1), stage, review: stage,
  };
});
const oracle = await start(resolve(process.argv[2]), { version: 1, rows: { task: shuffled }, next: { task: id(111) } });
try {
  const get = async (suffix) => {
    const response = await fetch(new URL("api/task" + suffix, oracle.baseURL), { redirect: "error" });
    assert.equal(response.status, 200, suffix);
    return response.text();
  };
  const full = await get("");
  const raw = new Map([...full.matchAll(/\{"id":(\d+),[^{}]*\}/g)].map(([row, key]) => [key, row]));
  assert.equal(raw.size, shuffled.length);
  const check = async (sort, dir, pages, matches = shuffled, filters = "") => {
    const key = r => sort === "title" ? r.title : BigInt(r[sort]);
    const ordered = [...matches].sort((a, b) => {
      const x = key(a), y = key(b);
      return (dir === "asc" ? 1 : -1) * (x < y ? -1 : x > y ? 1 : 0);
    });
    for (const requested of pages) {
      const query = `/window?page=${requested}&sort=${sort}&dir=${dir}${filters}`;
      const page = Math.min(requested, Math.max(1, Math.ceil(ordered.length / 25)));
      const rows = ordered.slice(25 * (page - 1), 25 * page).map(r => raw.get(r.id));
      assert.equal(await get(query), `{"page":${page},"total":${ordered.length},"rows":[${rows.join(",")}]}`, query);
    }
  };
  for (const dir of ["asc", "desc"]) {
    for (const sort of ["id", "points", "title"]) await check(sort, dir, [1, 2, 2147483647]);
    await check("points", dir, [1, 2, 3], shuffled.filter(r => r.stage === "Done" && r.title.startsWith("Tea")),
      "&q=TEA&filter.stage=Done");
  }
  await check("title", "asc", [2147483647], [], "&q=absent");
} finally {
  await stop(oracle);
}
