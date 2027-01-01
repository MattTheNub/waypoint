const CLIENT_IDS_START = 2 ** 51;
const blankState = () => ({runs: {}, remote: {}, cursor: null, edits: [], conflicts: {}, token: null});

function openDatabase() {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("waypoint", 1);
    request.onupgradeneeded = () => request.result.createObjectStore("tracker");
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

function bytes(count) {
  return crypto.getRandomValues(new Uint8Array(count));
}

function editId() {
  return Array.from(bytes(16), byte => byte.toString(16).padStart(2, "0")).join("");
}

function runId(runs) {
  let id;
  do {
    id = CLIENT_IDS_START + bytes(7).reduce((value, byte, index) =>
      value * 256 + (index === 0 ? byte & 7 : byte), 0);
  } while (Object.hasOwn(runs, id));
  return id;
}

const labels = runs => Object.entries(runs).map(([id, run]) => ({id: Number(id), game_id: run.game_id}));
const gameId = (edit, runs) => edit.change.game_id ?? runs[edit.run_id]?.game_id;

export class OfflineTracker {
  constructor({register, execute, changed, preferredRun}) {
    this.register = register;
    this.execute = execute;
    this.changed = changed;
    this.preferredRun = preferredRun;
    this.catalogs = new Map();
    this.connected = false;
    this.syncing = null;
    this.syncAgain = false;
    this.database = openDatabase();
    this.state = blankState();
  }

  async transaction(change) {
    const db = await this.database;
    return new Promise((resolve, reject) => {
      const transaction = change
        ? db.transaction("tracker", "readwrite", {durability: "strict"})
        : db.transaction("tracker");
      const store = transaction.objectStore("tracker");
      const request = store.get("state");
      let outcome;
      let failure;
      request.onsuccess = () => {
        const state = request.result ?? blankState();
        try {
          outcome = {state, value: change?.(state)};
          if (change) store.put(state, "state");
        } catch (error) {
          failure = error;
          transaction.abort();
        }
      };
      transaction.oncomplete = () => {
        this.state = outcome.state;
        resolve(outcome.value);
      };
      transaction.onabort = () => reject(failure ?? transaction.error ?? new Error("Device save failed."));
    });
  }

  async catalog(id) {
    if (!this.catalogs.has(id)) {
      const load = fetch(`/api/games/${encodeURIComponent(id)}`)
        .then(async response => {
          if (!response.ok) throw new Error("This game could not be downloaded.");
          const json = await response.text();
          if (!this.register(json)) throw new Error("This game could not be read.");
          return json;
        }).catch(error => {
          this.catalogs.delete(id);
          throw error;
        });
      this.catalogs.set(id, load);
    }
    return this.catalogs.get(id);
  }

  snapshot(id, run) {
    return {id, run, summary: this.execute({game_id: run.game_id, run}).summary};
  }

  async request(url, body) {
    await this.transaction();
    if (url === "/api/runs" && !body) {
      if (this.state.cursor === null && navigator.onLine && !Object.keys(this.state.runs).length) await this.sync();
      const selected = this.state.runs[this.preferredRun] ?? Object.values(this.state.runs).at(-1);
      if (selected) void this.catalog(selected.game_id).catch(() => {});
      return labels(this.state.runs);
    }
    const match = /^\/api\/runs\/(\d+)(\/delete)?$/.exec(url);
    const id = Number(match?.[1]);
    if (!body) {
      const run = this.state.runs[id];
      if (!run) throw Object.assign(new Error("Run not found."), {status: 404});
      await this.catalog(run.game_id);
      return this.snapshot(id, run);
    }
    const existing = this.state.runs[id];
    const game = existing?.game_id ?? body.game_id;
    if (!game) throw Object.assign(new Error("Run not found."), {status: 404});
    await this.catalog(game);
    const result = await this.transaction(state => {
      const selected = match ? id : runId(state.runs);
      const run = state.runs[selected];
      if (match && !run) throw Object.assign(new Error("Run not found."), {status: 404});

      const change = !match ? {kind: "create", game_id: game, view_options: body.view_options ?? {show_area_locks: true, show_optional_areas: true, show_team_caps: false, show_trainer_teams: false}}
        : match[2] ? {kind: "delete"}
        : {kind: "update", action: body};
      const updated = this.execute({game_id: game, run, change});
      const before = change.kind === "delete" ? body.revision
        : Object.hasOwn(body, "base_value") ? body.base_value : updated.before;
      if (updated.run) state.runs[selected] = updated.run;
      else delete state.runs[selected];
      state.edits.push({id: editId(), run_id: selected, before, after: updated.after, change,
        target: updated.target});
      return updated.run
        ? {id: selected, run: updated.run, summary: updated.summary}
        : labels(state.runs);
    });
    this.changed(false);
    void this.sync();
    return result;
  }

  async http(url, data, timeout = 6500) {
    const headers = {Accept: "application/json"};
    if (this.state.token) headers.Authorization = `Bearer ${this.state.token}`;
    if (data !== undefined) headers["Content-Type"] = "application/json";
    const response = await fetch(url, {headers, signal: AbortSignal.timeout(timeout),
      method: data === undefined ? "GET" : "POST",
      body: data === undefined ? undefined : JSON.stringify(data)});
    const result = await response.json();
    if (!response.ok) throw Object.assign(new Error(result.error ?? "Waypoint could not sync."),
      {status: response.status});
    return result;
  }

  sync() {
    if (this.syncing) {
      this.syncAgain = true;
      return this.syncing;
    }
    if (!navigator.onLine) {
      this.connected = false;
      this.changed(false);
      return Promise.resolve();
    }
    this.syncing = this.exchange().catch(error => {
      this.connected = false;
      if (error.status === 401) this.pairingRequired = true;
      else if (!(error instanceof TypeError || error.name === "TimeoutError")) console.warn(error);
      this.changed(false);
    }).finally(() => {
      this.syncing = null;
      if (this.syncAgain) {
        this.syncAgain = false;
        void this.sync();
      }
    });
    return this.syncing;
  }

  async exchange() {
    await this.transaction();
    const state = this.state;
    const edits = [];
    let payloadBytes = 0;
    const blocked = new Map();
    for (const edit of state.edits) {
      const targets = blocked.get(edit.run_id) ?? new Set();
      if (targets.has("") || targets.has(edit.target) || (!edit.target && targets.size)) continue;
      if (state.conflicts[edit.id]) {
        targets.add(edit.target);
        blocked.set(edit.run_id, targets);
      } else {
        const bytes = new TextEncoder().encode(JSON.stringify(edit)).length;
        if (edits.length && payloadBytes + bytes > 8 * 1024 * 1024) break;
        edits.push(edit);
        payloadBytes += bytes;
      }
      if (edits.length === 256) break;
    }
    const reply = await this.http("/api/sync", {cursor: state.cursor, edits});
    this.pairingRequired = false;
    this.connected = true;
    const sent = new Set(edits.map(edit => edit.id));
    const applied = new Set(reply.applied);
    if (!reply.runs && !sent.size) {
      this.changed(false);
      return;
    }

    await this.transaction();
    const pending = this.state.edits.filter(edit => !applied.has(edit.id));
    await Promise.allSettled([...new Set(pending.map(edit =>
      gameId(edit, reply.runs ?? {}) ?? gameId(edit, this.state.runs)).filter(Boolean))]
      .map(id => this.catalog(id)));

    const changed = await this.transaction(current => {
      if ((current.cursor ?? -1) > reply.cursor) return false;
      current.cursor = reply.cursor;
      for (const id of sent) delete current.conflicts[id];
      current.edits = current.edits.filter(edit => !applied.has(edit.id));
      const present = new Set(current.edits.map(edit => edit.id));
      for (const conflict of reply.conflicts) {
        if (present.has(conflict.id)) current.conflicts[conflict.id] = conflict;
      }
      if (reply.runs) current.remote = reply.runs;
      if (!reply.runs && !applied.size && !reply.conflicts.length) return false;
      this.replay(current);
      return true;
    });
    this.changed(changed);
    if (edits.length === 256 && reply.applied.length) this.syncAgain = true;
  }

  replay(state) {
    const runs = {...state.remote};
    const unavailable = new Set();
    for (const edit of state.edits) {
      const id = edit.run_id;
      if (unavailable.has(id)) continue;
      const game = gameId(edit, runs) ?? gameId(edit, state.runs);
      if (!game) continue;
      try {
        const result = this.execute({game_id: game, change: edit.change, run: runs[id]});
        if (result.run) runs[id] = result.run;
        else delete runs[id];
      } catch {
        // Preserve the device copy if a concurrent edit could not be replayed here.
        if (!state.conflicts[edit.id]) {
          if (state.runs[id]) runs[id] = state.runs[id];
          else delete runs[id];
          unavailable.add(id);
        }
      }
    }
    state.runs = runs;
  }

  async resolve(id, keepLocal) {
    await this.transaction();
    await Promise.allSettled([...new Set(this.state.edits.map(edit =>
      gameId(edit, this.state.runs) ?? gameId(edit, this.state.remote)).filter(Boolean))]
      .map(game => this.catalog(game)));
    await this.transaction(state => {
      const edit = state.edits.find(edit => edit.id === id);
      const conflict = state.conflicts[id];
      if (!edit || !conflict) return;
      if (keepLocal) {
        if (!conflict.can_replace) throw new Error("This edit cannot replace the other version.");
        edit.before = conflict.remote;
      } else {
        state.edits = state.edits.filter(other => {
          if (other.run_id !== edit.run_id) return true;
          if (edit.change.kind === "delete") return other.id !== edit.id;
          return edit.target && other.target !== edit.target;
        });
      }
      const remaining = new Set(state.edits.map(edit => edit.id));
      for (const previous of Object.keys(state.conflicts)) {
        if (previous === id || !remaining.has(previous)) delete state.conflicts[previous];
      }
      this.replay(state);
    });
    this.changed(true);
    void this.sync();
  }

  async pair(code, label) {
    await this.transaction();
    const {token} = await this.http("/api/devices/pair", {code, label});
    await this.transaction(state => { state.token = token; });
    await this.sync();
  }
}
