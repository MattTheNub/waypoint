import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
const source = await readFile(new URL("../../web/static/save-files.js", import.meta.url), "utf8");
const {SaveFiles} = await import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`);
globalThis.window = {};
let context = {id: 1, enabled: true};
const imports = [], notices = [], errors = [], store = new Map();
let modified = 1, permission = "granted", requests = 0;
const file = () => ({lastModified: modified, size: 3, arrayBuffer: async () => new Uint8Array([1, 2, 3]).buffer});
const handle = {getFile: async () => file(), queryPermission: async () => permission,
  requestPermission: async () => { requests++; return "granted"; }};
class TestFiles extends SaveFiles {
  async stored(id, value) { if (value) store.set(id, value); return store.get(id); }
}
const options = {database: null, context: () => context, load: data => imports.push(data),
  notice: changed => notices.push(changed), error: message => errors.push(message), maximum: 10};
const files = new TestFiles(options);
await files.read(file(), handle);
assert.equal(imports.length, 1);
assert.equal(store.size, 0); // Importing opens a review; file association waits for confirmation.
files.cancel();
await files.commit(1, true);
assert.equal(store.size, 0);
await files.read(file(), handle);
await files.commit(1, true);
assert.equal(await files.hasFile(), true);
modified++;
await files.check();
assert.equal(notices.at(-1), true);
assert.equal(imports.length, 2); // Detecting a changed file never loads or applies it.
await files.check(true);
assert.equal(imports.length, 3);
await files.commit(1, true);
await files.check();
assert.equal(notices.at(-1), false);
modified++;
await files.dismiss();
await files.check();
assert.equal(notices.at(-1), false);
permission = "prompt";
await files.check();
assert.equal(requests, 0); // Permission prompts only follow an explicit check.
await files.check(true);
assert.equal(requests, 1);
const restarted = new TestFiles(options);
assert.equal(await restarted.hasFile(), true);
await restarted.stop(1);
await restarted.check(true);
assert.equal(requests, 1);
assert.equal(await restarted.hasFile(), false);
assert.equal(store.get(1).enabled, false);
let resolve;
const slow = {size: 3, lastModified: 3, arrayBuffer: () => new Promise(done => { resolve = done; })};
const previous = imports.length;
const pending = files.read(slow, handle);
context = {id: 2, enabled: true};
resolve(new ArrayBuffer(3));
await pending;
assert.equal(imports.length, previous); // An in-flight read cannot land in a different run.
await files.read({size: 11}, handle);
assert.match(errors.at(-1), /battery save/);
