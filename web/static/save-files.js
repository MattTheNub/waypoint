// File access stays on this device. Detection shows a notice; only a user action
// reads a changed save into the Rust review, and only its confirmation changes a run.
export class SaveFiles {
  constructor({database, context, load, notice, error, maximum}) {
    Object.assign(this, {database, context, load, notice, error, maximum});
    this.records = new Map();
    this.pending = null;
    this.busy = false;
    this.generation = 0;
  }

  async stored(id, value) {
    const db = await this.database;
    return new Promise((resolve, reject) => {
      const transaction = db.transaction("tracker", value ? "readwrite" : "readonly");
      const store = transaction.objectStore("tracker");
      const request = value ? store.put(value, `save-file:${id}`) : store.get(`save-file:${id}`);
      transaction.oncomplete = () => resolve(request.result);
      transaction.onerror = () => reject(transaction.error);
    });
  }

  async record(id) {
    if (!this.records.has(id)) {
      const record = await this.stored(id).catch(() => null);
      if (!this.records.has(id)) this.records.set(id, record ?? null);
    }
    return this.records.get(id);
  }

  async choose(input) {
    if (!window.showOpenFilePicker) { input.click(); return; }
    const id = this.context().id;
    const generation = this.generation;
    try {
      const [handle] = await window.showOpenFilePicker({multiple: false, types: [
        {description: "Pokémon battery save", accept: {"application/octet-stream": [".sav", ".dsv"]}},
      ]});
      const file = await handle.getFile();
      if (this.context().id === id && this.generation === generation) await this.read(file, handle);
    } catch (error) {
      if (error.name !== "AbortError") this.error("The save file could not be opened.");
    }
  }

  async read(file, handle = null) {
    const {id} = this.context();
    if (!id) return;
    if (file.size > this.maximum) { this.error("Choose a battery save (.sav or .dsv)."); return; }
    const generation = ++this.generation;
    try {
      const data = new Uint8Array(await file.arrayBuffer());
      if (this.context().id !== id || generation !== this.generation) return;
      this.pending = {id, handle, stamp: `${file.lastModified}:${file.size}`};
      this.load(data);
    } catch {
      this.error("The save file could not be read.");
    }
  }

  async commit(id, syncTracker) {
    const pending = this.pending;
    this.pending = null;
    if (!pending || pending.id !== id || !pending.handle) return;
    const record = {handle: pending.handle, stamp: pending.stamp, enabled: syncTracker};
    this.records.set(id, record);
    await this.stored(id, record).catch(() => {});
    this.notice(false);
  }

  cancel() { this.generation++; this.pending = null; }

  async stop(id) {
    this.cancel();
    const record = await this.record(id);
    if (record) {
      record.enabled = false;
      await this.stored(id, record).catch(() => {});
    }
    this.notice(false);
  }

  async hasFile() {
    const {id, enabled} = this.context();
    const record = id && enabled ? await this.record(id) : null;
    return Boolean(record?.handle && record.enabled);
  }

  async check(review = false) {
    const {id, enabled} = this.context();
    if (!id || !enabled || this.busy) return;
    this.busy = true;
    try {
      const record = await this.record(id);
      if (!record?.handle || !record.enabled) return;
      let permission = await record.handle.queryPermission({mode: "read"});
      if (permission !== "granted" && review) permission = await record.handle.requestPermission({mode: "read"});
      if (permission !== "granted") return;
      const file = await record.handle.getFile();
      if (this.context().id !== id || !this.context().enabled) return;
      if (review) await this.read(file, record.handle);
      else this.notice(`${file.lastModified}:${file.size}` !== record.stamp);
    } catch {
      if (review) this.error("The linked save is unavailable. Choose the save file again.");
    } finally { this.busy = false; }
  }

  async dismiss() {
    const {id} = this.context();
    const record = await this.record(id);
    if (record?.handle) {
      try {
        const file = await record.handle.getFile();
        record.stamp = `${file.lastModified}:${file.size}`;
        await this.stored(id, record);
      } catch { /* A missing file can be selected again. */ }
    }
    this.notice(false);
  }
}
