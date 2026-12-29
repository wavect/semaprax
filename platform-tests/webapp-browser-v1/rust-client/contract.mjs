// Compare each projected wire type to the actual generated app on disk.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const [, , directory, inventory] = process.argv;
const { app, account, entities, enums } = await import(pathToFileURL(directory + "/schema.js"));
const doc = JSON.parse(readFileSync(inventory, "utf8"));
assert.equal(doc.module, app.module);
assert.equal(doc.account?.entity, account?.entity);
assert.equal(doc.account?.login, account?.login);
assert.equal(doc.entities.length, entities.length);
assert.equal(!!doc.routes.login, !!account);
assert.equal(!!doc.preconditions.session, !!account);
for (const [name, cases] of Object.entries(doc.enums)) assert.deepEqual(cases, enums[name]);
for (const [i, entity] of entities.entries()) {
  const descriptor = doc.entities[i];
  assert.equal(descriptor.name, entity.name);
  assert.equal(descriptor.path, entity.path);
  assert.deepEqual(descriptor.fields, entity.fields);
  assert.deepEqual(descriptor.computed, entity.computed.map(({ value, ...field }) => field));
  assert.equal(descriptor.read_policy, !!entity.canRead);
  assert.equal(descriptor.write_policy, !!entity.canWrite);
  assert.deepEqual(descriptor.actions, (entity.actions || []).map(({ name, inputs }) => ({
    name, inputs: inputs || [], method: "POST", status: 200,
    path: "/api/" + entity.path + "/{id}/actions/" + name,
    guarded_path: "/api/" + entity.path + "/{id}/actions/" + name + "/guarded",
  })));
}
console.log(app.module, "contract matches", entities.length, "generated entities");
