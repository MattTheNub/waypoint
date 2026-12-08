const element = (tag, text, className) => {
  const node = document.createElement(tag);
  if (text != null) node.textContent = text;
  if (className) node.className = className;
  return node;
};

function deviceLabel() {
  const ua = navigator.userAgent;
  if (/iPhone/.test(ua)) return "iPhone";
  if (/iPad/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return "iPad";
  if (/Android/.test(ua)) return "Android";
  if (/Windows/.test(ua)) return "Windows computer";
  if (/Macintosh/.test(ua)) return "Mac";
  return "Computer";
}

function encounterName(value) {
  if (value == null) return "Run deleted";
  if (!Object.hasOwn(value, "encounter")) return typeof value === "boolean" ? (value ? "Set" : "Cleared") : String(value);
  const encounter = value.encounter;
  if (!encounter) return "Open";
  if (encounter.status === "missed") return "Missed";
  const caught = encounter.caught;
  const pokemon = caught.trades?.at(-1) ?? caught.original;
  return (pokemon.nickname ? `${pokemon.nickname} (${pokemon.species})` : pokemon.species)
    + (encounter.status === "dead" ? " · Fainted" : "");
}

export function deviceControls(tracker) {
  const dialog = document.querySelector("#device-dialog");
  const heading = dialog.querySelector("h2");
  const content = dialog.querySelector(".device-content");
  let view = "";
  let invite;
  let qrUrl;

  function update() {
    const count = Object.keys(tracker.state.conflicts).length;
    const pending = tracker.state.edits.length > 0;
    const synchronized = tracker.connected && !pending;
    for (const node of document.querySelectorAll("[data-sync-status]")) {
      const label = count ? `Review edits (${count})`
        : synchronized ? "Synced" : pending ? "Saved on this device" : "Offline";
      node.querySelector(".sr-only").textContent = label;
      node.title = label;
      node.setAttribute("aria-label", label);
      node.classList.toggle("sync-conflict", count > 0);
      node.classList.toggle("sync-pending", count === 0 && !synchronized);
      node.tabIndex = count ? 0 : -1;
      node.hidden = tracker.state.cursor === null && !pending && !count;
    }
    for (const node of document.querySelectorAll("[data-pair-device]")) {
      const label = tracker.pairingRequired ? "Link a device" : "Devices";
      node.querySelector(".sr-only").textContent = label;
      node.title = label;
      node.setAttribute("aria-label", label);
    }
  }

  function show(title, selected) {
    view = selected;
    heading.textContent = title;
    content.replaceChildren();
    if (!dialog.open) dialog.showModal();
  }

  function addButton(parent, text, action, kind = "") {
    const button = element("button", text, `button ${kind}`);
    button.type = "button";
    button.addEventListener("click", async () => {
      button.disabled = true;
      try { await action(); }
      catch (error) { addError(error.message); }
      finally { button.disabled = false; }
    });
    parent.append(button);
    return button;
  }

  function addError(message) {
    const old = content.querySelector(".form-error");
    if (old) old.remove();
    const error = element("p", message, "form-error");
    error.setAttribute("role", "alert");
    content.append(error);
  }

  function copyField(value, label) {
    const actions = element("div", null, "device-copy");
    const field = element("input", null, "field");
    field.value = value;
    field.readOnly = true;
    field.setAttribute("aria-label", label);
    field.addEventListener("focus", () => field.select());
    actions.append(field);
    addButton(actions, "Copy", async () => {
      if (!navigator.clipboard) {
        field.select();
        return;
      }
      await navigator.clipboard.writeText(value);
    });
    content.append(actions);
  }

  function linkForm(prefilled = "") {
    show("Link this device", "link");
    if (!prefilled) {
      content.append(element("p", "Open Devices on a linked device for a pairing link, or enter your recovery key.", "dialog-desc"));
    }
    const form = element("form");
    const label = element("label", "Pairing link or recovery key");
    const input = element("input", null, "field");
    input.required = true;
    input.autocomplete = "off";
    input.spellcheck = false;
    input.value = prefilled;
    label.append(input);
    const name = element("label", "Device name");
    const nameField = element("input", null, "field");
    nameField.value = deviceLabel();
    nameField.required = true;
    name.append(nameField);
    form.append(label, name);
    const submit = element("button", "Link this device", "button primary");
    submit.type = "submit";
    form.append(submit);
    form.addEventListener("submit", async event => {
      event.preventDefault();
      event.stopPropagation();
      submit.disabled = true;
      try {
        let code = input.value.trim();
        if (code.includes("#pair=")) code = code.split("#pair=").at(-1);
        await tracker.pair(code, nameField.value.trim());
        if (location.hash.startsWith("#pair=")) {
          history.replaceState(null, "", location.pathname + location.search);
        }
        dialog.close();
        update();
      } catch (error) {
        addError(error.message);
      } finally {
        submit.disabled = false;
      }
    });
    content.append(form);
    if (!globalThis.isSecureContext) {
      form.querySelectorAll("input, button").forEach(input => { input.disabled = true; });
      addError("Open Waypoint over HTTPS to link devices.");
    }
  }

  function showInvite() {
    show("Link a device", "invite");
    content.append(element("p", "Scan with your other device. This link works once and expires in 10 minutes.", "dialog-desc"));
    if (invite.qr) {
      const code = element("img", null, "pairing-qr");
      code.alt = "Device pairing QR code";
      qrUrl = URL.createObjectURL(new Blob([invite.qr], {type: "image/svg+xml"}));
      code.src = qrUrl;
      content.append(code);
    }
    copyField(invite.link, "One-time pairing link");
    addButton(content, "Back to devices", status, "plain");
  }

  async function status() {
    show("Devices", "devices");
    content.append(element("p", "Loading…", "dialog-desc"));
    const data = await tracker.http("/api/devices").catch(error => {
      content.replaceChildren();
      addError(error instanceof TypeError ? "Connect to the server to manage devices." : error.message);
    });
    if (view !== "devices" || !dialog.open || !data) return;
    if (!data.required) {
      content.replaceChildren(element("p", "Device pairing is off on this server. Your offline saves are available on this device.", "dialog-desc"));
      return;
    }
    if (!data.device) {
      linkForm();
      return;
    }
    content.replaceChildren();
    const actions = element("div", null, "dialog-actions");
    addButton(actions, "Link a device", async () => {
      if (!globalThis.isSecureContext) throw new Error("Open Waypoint over HTTPS to link devices.");
      invite = await tracker.http("/api/devices/invite", {origin: location.origin});
      showInvite();
    }, "primary");
    addButton(actions, "Generate recovery key", async () => {
      if (!globalThis.confirm("Generate a recovery key? Any previous key will stop working.")) return;
      const {key} = await tracker.http("/api/devices/recovery", {});
      show("Recovery key", "recovery");
      content.append(element("p", "Keep this somewhere safe. It can link a device if you lose your other devices.", "dialog-desc"));
      copyField(key, "Recovery key");
      addButton(content, "Back to devices", status, "plain");
    }, "plain");
    content.append(actions);
    const list = element("ul", null, "device-list");
    for (const device of data.devices) {
      const current = device.id === data.device.id;
      const row = element("li", device.label + (current ? " · This device" : ""));
      if (!current) addButton(row, "Unlink", async () => {
        if (!globalThis.confirm(`Unlink ${device.label}?`)) return;
        await tracker.http(`/api/devices/${device.id}/unlink`, {});
        await status();
      }, "plain");
      list.append(row);
    }
    content.append(list);
  }

  function conflicts() {
    show("Review edits", "conflicts");
    for (const conflict of Object.values(tracker.state.conflicts)) {
      const edit = tracker.state.edits.find(edit => edit.id === conflict.id);
      if (!edit) continue;
      const item = element("section", null, "sync-choice");
      const key = conflict.target.split(":").at(-1).replace(/-/g, " ");
      item.append(element("h3", key ? key[0].toUpperCase() + key.slice(1) : `Run ${edit.run_id}`));
      item.append(element("p", conflict.description, "dialog-desc"));
      const choices = element("dl");
      const remote = edit.change.kind === "delete" && conflict.remote != null
        ? "Keep the edited run" : encounterName(conflict.remote);
      choices.append(element("dt", "This device"), element("dd", encounterName(edit.after)),
        element("dt", "Synced version"), element("dd", remote));
      item.append(choices);
      const actions = element("div", null, "dialog-actions");
      const choose = async mine => {
        await tracker.resolve(edit.id, mine);
        if (Object.keys(tracker.state.conflicts).length) conflicts();
        else dialog.close();
      };
      if (conflict.can_replace) addButton(actions, "Use this device", () => choose(true));
      addButton(actions, "Use synced version", () => choose(false));
      item.append(actions);
      content.append(item);
    }
  }

  dialog.querySelector("[data-device-close]").addEventListener("click", () => dialog.close());
  dialog.addEventListener("close", () => {
    view = "";
    content.replaceChildren();
    invite = null;
    if (qrUrl) URL.revokeObjectURL(qrUrl);
    qrUrl = null;
  });
  document.addEventListener("click", event => {
    if (event.target.closest("[data-pair-device]")) void status();
    if (event.target.closest("[data-sync-status]") && Object.keys(tracker.state.conflicts).length) conflicts();
  });

  const code = location.hash.startsWith("#pair=") ? location.hash.slice(6) : "";
  if (code) linkForm(code);
  return {update, open: () => dialog.open};
}
