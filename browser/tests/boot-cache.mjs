import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {runInNewContext} from "node:vm";

Object.defineProperty(globalThis, "navigator", {value: {onLine: true}, configurable: true});

const offlineSource = await readFile(new URL("../../web/static/offline.js", import.meta.url), "utf8");
const {OfflineTracker} = await import(`data:text/javascript;base64,${Buffer.from(offlineSource).toString("base64")}`);

function tracker(runs) {
  const instance = Object.create(OfflineTracker.prototype);
  instance.state = {runs, cursor: null};
  instance.preferredRun = 2;
  instance.transaction = async () => {};
  instance.catalog = async id => { instance.prefetched = id; };
  instance.sync = async () => {
    instance.synced = true;
    instance.state.runs = {2: {game_id: "white"}};
  };
  return instance;
}

const warm = tracker({2: {game_id: "white"}});
assert.deepEqual(await warm.request("/api/runs"), [{id: 2, game_id: "white"}]);
assert.equal(warm.synced, undefined);
assert.equal(warm.prefetched, "white");

const cold = tracker({});
assert.deepEqual(await cold.request("/api/runs"), [{id: 2, game_id: "white"}]);
assert.equal(cold.synced, true);

const workerSource = await readFile(new URL("../../web/static/worker.js", import.meta.url), "utf8");
const saved = new Map();
const cached = {ok: true, value: "cached"};
saved.set("/api/games/white", cached);
let requests = 0;
const context = {
  self: {addEventListener() {}},
  caches: {open: async () => ({match: async key => saved.get(key), put: async (key, value) => saved.set(key, value)})},
  fetch: async () => {
    requests++;
    return {ok: true, value: "network", clone() { return this; }};
  },
};
runInNewContext(`${workerSource}\nglobalThis.cachedCatalogForTest = cachedCatalog;`, context);
assert.equal(await context.cachedCatalogForTest("/api/games/white"), cached);
assert.equal(requests, 0);
assert.equal((await context.cachedCatalogForTest("/api/games/black")).value, "network");
assert.equal((await context.cachedCatalogForTest("/api/games/black")).value, "network");
assert.equal(requests, 1);
