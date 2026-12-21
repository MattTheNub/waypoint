import {OfflineTracker} from "./offline.js";
import {deviceControls} from "./devices.js";
import {SaveFiles} from "./save-files.js";
import {writeShowdownResult} from "./showdown-bridge.mjs";

// Bridge browser APIs to the Rust UI. Run state, commands, and rendering live in WebAssembly.
(async () => {
  const root = document.querySelector("#app");
  const dialog = document.querySelector("#modal");
  const notice = document.querySelector("#notice");
  const encoder = new TextEncoder();
  const decoder = new TextDecoder();
  const drafts = new Map();
  const expanded = new Map();
  let draftRun;
  let draftVersion = 0;
  let activeForm;
  let noticeTimer;
  let topbarHeight = 0;
  let restoringCalcFocus = false;
  let renderVersion = 0;
  let loadedCalcRun;
  let savedOverflowAnchor = null;
  let wasm;
  let offlineOutput;
  let refreshNeeded = false;
  let activeRequests = 0;
  let gameLabels;
  let startedBackgroundWork = false;
  const overlay = location.pathname.startsWith("/overlay/");
  if (!overlay) {
    gameLabels = fetch("/api/games").then(async response => {
      if (!response.ok) throw new Error("Could not load the games.");
      return response.text();
    }).catch(error => {
      gameLabels = null;
      throw error;
    });
    gameLabels.catch(() => {});
  }

  const afterFirstRender = () => {
    if (overlay || startedBackgroundWork) return;
    startedBackgroundWork = true;
    if (!tracker.connected) void tracker.sync();
    if ("serviceWorker" in navigator) {
      setTimeout(() => navigator.serviceWorker.register("/worker.js")
        .catch(error => console.warn("Offline installer:", error)), 300);
    }
  };

  const pickerField = id => document.getElementById(id.startsWith("calc:") ? id : `encounter-${id}`);
  const pickerQuery = field => field.value === field.dataset.selectionLabel ? "" : field.value;

  const updateTopbarHeight = topbar => {
    topbarHeight = topbar?.offsetHeight ?? 0;
    document.documentElement.style.setProperty("--topbar-height", `${topbarHeight}px`);
  };
  const topbarSize = new ResizeObserver(([entry]) => updateTopbarHeight(entry.target));

  const updateJumpDock = () => {
    const intro = root.querySelector(".page-intro");
    root.classList.toggle("jump-docked", Boolean(intro && intro.getBoundingClientRect().bottom <= topbarHeight + 8));
  };
  window.addEventListener("scroll", updateJumpDock, {passive: true});
  window.addEventListener("resize", updateJumpDock);

  const read = (pointer, length) => decoder.decode(new Uint8Array(wasm.memory.buffer, pointer, length));
  const transfer = (callback, bytes, ...args) => {
    const pointer = wasm.allocate(bytes.length);
    new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
    return wasm[callback](...args, pointer, bytes.length);
  };
  const send = (callback, text, ...args) => transfer(callback, encoder.encode(text), ...args);
  const emit = (command, value = "", fields = {}) => {
    send("event", JSON.stringify({command, value, fields}));
  };

  const tracker = new OfflineTracker({
    preferredRun: Number(new URLSearchParams(location.search).get("run")) || null,
    register: json => send("offline_catalog", json),
    execute: input => {
      send("offline_operation", JSON.stringify(input));
      if (offlineOutput.error) throw new Error(offlineOutput.error);
      return offlineOutput;
    },
    changed: refresh => {
      controls?.update();
      refreshNeeded ||= refresh;
      setTimeout(refreshTracker, 0);
    },
  });
  const controls = overlay ? null : deviceControls(tracker);
  const saveFiles = new SaveFiles({
    database: tracker.database,
    context: () => {
      const main = root.querySelector("main[data-run]");
      return {id: Number(main?.dataset.run) || null, enabled: main?.dataset.saveSync === "true"};
    },
    load: bytes => transfer("import_save", bytes),
    error: message => {
      notice.textContent = message;
      clearTimeout(noticeTimer);
      noticeTimer = setTimeout(() => { notice.textContent = ""; }, 5000);
    },
    notice: changed => {
      root.querySelector("[data-save-change]")?.remove();
      if (!changed) return;
      const main = root.querySelector("main[data-run]");
      const banner = document.createElement("aside");
      banner.className = "save-change-notice";
      banner.dataset.saveChange = "";
      banner.setAttribute("role", "status");
      banner.innerHTML = '<span>Save file changed.</span><button class="button plain" data-check-save>Review changes</button><button class="button plain" data-dismiss-save>Dismiss</button>';
      main?.prepend(banner);
    },
    maximum: 0x8007a,
  });
  async function updateSaveControls() {
    const run = root.querySelector("main[data-run]")?.dataset.run;
    const available = await saveFiles.hasFile();
    if (root.querySelector("main[data-run]")?.dataset.run !== run) return;
    for (const button of root.querySelectorAll(".save-controls [data-check-save]")) button.hidden = !available;
    if (available) void saveFiles.check();
  }
  if (!overlay) {
    setInterval(() => {
      if (!document.hidden && !dialog.open && !drafts.size) void saveFiles.check();
    }, 5000);
    window.addEventListener("focus", () => { if (!dialog.open) void saveFiles.check(); });
  }


  function refreshTracker() {
    if (!refreshNeeded || activeRequests || dialog.open || controls?.open() ||
        drafts.size || document.activeElement?.matches("input, textarea, select")) return;
    refreshNeeded = false;
    emit("sync_refresh");
  }

  const {instance} = await WebAssembly.instantiateStreaming(fetch("/app.wasm"), {browser: {
    showdown_damage(input, length, output, capacity) {
      return writeShowdownResult(wasm.memory, read, input, length, output, capacity);
    },
    render(pointer, length) {
      const active = document.activeElement;
      const previousRun = root.querySelector("[data-run]")?.dataset.run;
      const previousView = root.querySelector('.navigation [aria-current="page"]')?.dataset.value;
      const oldJump = [...root.querySelectorAll(".jump-button")].find(button => {
        const style = getComputedStyle(button);
        return style.display !== "none" && style.visibility === "visible" && style.opacity !== "0";
      });
      const oldJumpBounds = oldJump?.getBoundingClientRect();
      const scrollTop = window.scrollY;
      const control = root.contains(active) && active?.matches("button[data-command], a[data-command]")
        ? {command: active.dataset.command, value: active.dataset.value, id: active.id}
        : null;
      const anchor = control && (active.closest("[id]") ?? active);
      const anchorId = anchor?.id;
      const anchorTop = anchor?.getBoundingClientRect().top;
      for (const panel of root.querySelectorAll("details[id]")) {
        expanded.set(panel.id, panel.open);
      }
      root.classList.add("restoring-layout");
      savedOverflowAnchor ??= document.documentElement.style.overflowAnchor;
      document.documentElement.style.overflowAnchor = "none";
      root.innerHTML = read(pointer, length);
      const run = root.querySelector("[data-run]")?.dataset.run;
      const nextView = root.querySelector('.navigation [aria-current="page"]')?.dataset.value;
      if (previousView && nextView && previousView !== nextView) {
        if (oldJump && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
          const fading = oldJump.cloneNode(true);
          fading.classList.add("jump-exit");
          Object.assign(fading.style, {top: `${oldJumpBounds.top}px`, left: `${oldJumpBounds.left}px`, right: "auto", width: `${oldJumpBounds.width}px`, height: `${oldJumpBounds.height}px`, transform: "none", opacity: "1"});
          fading.removeAttribute("data-command");
          fading.tabIndex = -1;
          fading.setAttribute("aria-hidden", "true");
          document.body.append(fading);
          fading.animate([{opacity: 1}, {opacity: 0}], {duration: 180, easing: "ease-in", fill: "forwards"})
            .finished.finally(() => fading.remove());
        }
        for (const button of root.querySelectorAll(".jump-button")) button.classList.add("jump-enter");
      }
      if (run !== loadedCalcRun) {
        loadedCalcRun = run;
        if (run) queueMicrotask(() => {
          let saved = "";
          try { saved = localStorage.getItem(`waypoint:calc:${run}`) ?? ""; } catch { /* storage may be disabled */ }
          emit("calc_drafts_load", run, {toml: saved});
        });
      }
      if (run !== draftRun) {
        for (const draft of drafts.values()) clearTimeout(draft.timer);
        drafts.clear();
        expanded.clear();
        draftRun = run;
      }
      for (const panel of root.querySelectorAll("details[id]")) {
        if (expanded.has(panel.id)) panel.open = expanded.get(panel.id);
      }
      for (const form of root.querySelectorAll(".quick-entry")) {
        const draft = drafts.get(form.dataset.value);
        if (!draft) continue;
        for (const [name, value] of Object.entries(draft.fields)) {
          form.elements.namedItem(name).value = value;
        }
      }
      // Measure after restoring open panels so a save doesn't replay their opening transitions.
      const topbar = root.querySelector(".topbar");
      topbarSize.disconnect();
      updateTopbarHeight(topbar);
      if (topbar) topbarSize.observe(topbar);
      updateJumpDock();
      const buttons = control ? [...root.querySelectorAll("button[data-command], a[data-command]")]
        .filter(button => button.dataset.value === control.value) : [];
      const replacement = (control?.id && document.getElementById(control.id)) ||
        buttons.find(button => button.dataset.command === control?.command) || buttons[0];
      const nextAnchor = (anchorId ? document.getElementById(anchorId) : null) ?? replacement;
      (replacement ?? nextAnchor?.querySelector(":scope > summary"))?.focus?.({preventScroll: true});
      if (previousRun && previousRun === run) {
        if (nextAnchor && anchorTop !== undefined) {
          window.scrollTo({top: scrollTop + nextAnchor.getBoundingClientRect().top - anchorTop, behavior: "instant"});
        } else {
          window.scrollTo({top: scrollTop, behavior: "instant"});
        }
      } else if (previousRun && previousRun !== run) {
        window.scrollTo({top: 0, behavior: "instant"});
      }
      const version = ++renderVersion;
      requestAnimationFrame(() => requestAnimationFrame(() => {
        if (version === renderVersion) {
          root.classList.remove("restoring-layout");
          document.documentElement.style.overflowAnchor = savedOverflowAnchor;
          savedOverflowAnchor = null;
        }
      }));
      controls?.update();
      void updateSaveControls();
      afterFirstRender();
    },
    modal(pointer, length) {
      const html = read(pointer, length);
      if (!html) {
        dialog.close();
        return;
      }
      const oldForm = dialog.querySelector("[data-calc-form]");
      const oldPanels = [...(oldForm?.querySelectorAll("details") ?? [])].map(panel => panel.open);
      const oldField = oldForm?.contains(document.activeElement) ? document.activeElement : null;
      const scrollTop = dialog.scrollTop;
      dialog.innerHTML = html;
      const calcForm = dialog.querySelector("[data-calc-form]");
      dialog.classList.toggle("calc-dialog", Boolean(calcForm));
      if (oldForm && calcForm) {
        calcForm.querySelectorAll("details").forEach((panel, index) => { panel.open = oldPanels[index] ?? false; });
        restoringCalcFocus = true;
        if (oldField?.id) document.getElementById(oldField.id)?.focus({preventScroll: true});
        else if (oldField?.name) calcForm.elements.namedItem(oldField.name)?.focus?.({preventScroll: true});
        restoringCalcFocus = false;
        dialog.scrollTop = scrollTop;
      }
      if (!dialog.open) dialog.showModal();
    },
    calc_output(error, pointer, length) {
      const target = dialog.querySelector(error ? "#calc-import-error" : "#calc-results");
      if (!target) return;
      const message = read(pointer, length);
      if (error) {
        target.textContent = message;
        target.hidden = !message;
      } else {
        const focused = target.contains(document.activeElement) ? document.activeElement.id : null;
        target.innerHTML = message;
        if (focused) document.getElementById(focused)?.focus({preventScroll: true});
        for (const move of target.querySelectorAll('input[data-base-power]')) {
          const [side, index] = move.value.split(":");
          const power = dialog.querySelector(`input[name="${side}_power${index}"]`);
          if (power && !power.value) power.placeholder = move.dataset.basePower;
        }
      }
    },
    calc_drafts(idPointer, idLength, dataPointer, dataLength) {
      const id = read(idPointer, idLength);
      const data = read(dataPointer, dataLength);
      try {
        if (data.trim()) localStorage.setItem(`waypoint:calc:${id}`, data);
        else localStorage.removeItem(`waypoint:calc:${id}`);
      } catch { /* calculator still works without persistent storage */ }
    },
    form_error(pointer, length) {
      const error = activeForm?.querySelector(".form-error");
      if (error) {
        error.textContent = read(pointer, length);
        error.hidden = !error.textContent;
      }
      activeForm?.querySelectorAll("[type=submit]").forEach(submit => { submit.disabled = false; });
    },
    notify(pointer, length) {
      notice.textContent = read(pointer, length);
      clearTimeout(noticeTimer);
      noticeTimer = setTimeout(() => { notice.textContent = ""; }, 3500);
    },
    offline_output(pointer, length) {
      offlineOutput = JSON.parse(read(pointer, length));
    },
    request(token, post, urlPointer, urlLength, bodyPointer, bodyLength) {
      const url = read(urlPointer, urlLength);
      const body = post ? JSON.parse(read(bodyPointer, bodyLength)) : undefined;
      const submitted = post ? activeForm : null;
      activeRequests++;
      const request = async () => {
        if (overlay) {
          await tracker.transaction().catch(() => {});
          const key = new URLSearchParams(location.search).get("key");
          const endpoint = key ? `${url}?key=${encodeURIComponent(key)}` : url;
          return JSON.stringify(await tracker.http(endpoint));
        }
        if (url.startsWith("/api/runs")) return JSON.stringify(await tracker.request(url, body));
        if (url.startsWith("/api/games/")) {
          return tracker.catalog(decodeURIComponent(url.slice("/api/games/".length)));
        }
        if (url === "/api/games" && gameLabels) return gameLabels;
        const response = await fetch(url);
        if (!response.ok) throw Object.assign(new Error("Could not load the games."), {status: response.status});
        return response.text();
      };
      request().then(async result => {
        const id = Number(url.split("/")[3]);
        if (body?.action === "review_save") await saveFiles.commit(id, Boolean(JSON.parse(result).run?.save_import?.enabled));
        if (body?.action === "stop_save_sync") await saveFiles.stop(id);
        send("response", result, token, 200);
      })
        .catch(error => send("response", JSON.stringify({error: error.message}), token,
          error.status ?? (error instanceof TypeError ? 0 : 400)))
        .finally(() => {
          if (submitted === activeForm) activeForm = null;
          activeRequests--;
          setTimeout(refreshTracker, 0);
        });
    },
    navigate(pointer, length, replace) {
      const url = read(pointer, length);
      const calc = new URL(url, location.href).searchParams.has("calc");
      history[replace ? "replaceState" : "pushState"](replace ? (calc ? history.state : null) : {waypointCalc: calc}, "", url);
    },
    back() { history.back(); },
    dismiss_calc_history(pointer, length) {
      if (history.state?.waypointCalc) history.back();
      else history.replaceState(null, "", read(pointer, length));
    },
    focus_element(pointer, length) {
      const element = document.getElementById(read(pointer, length));
      if (element?.matches("details")) {
        element.open = true;
        element.querySelector(":scope > summary")?.focus({preventScroll: true});
        element.scrollIntoView({block: "start"});
        return;
      }
      element?.focus({preventScroll: true});
      element?.scrollIntoView({block: element.matches("h1, h2") ? "start" : "nearest"});
    },
    picker(idPointer, idLength, htmlPointer, htmlLength, active) {
      const id = read(idPointer, idLength);
      const field = pickerField(id);
      const list = document.getElementById(`choices-${id}`);
      if (!field || !list) return;
      const previousScroll = list.scrollTop;
      const wasHidden = list.hidden;
      list.innerHTML = read(htmlPointer, htmlLength);
      list.hidden = htmlLength === 0;
      field.setAttribute("aria-expanded", String(!list.hidden));
      if (list.hidden) {
        field.removeAttribute("aria-activedescendant");
        if (field.dataset.calcSet) field.value = field.dataset.selectionLabel;
        return;
      }
      if (wasHidden && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
        list.animate([{opacity: 0}, {opacity: 1}], {duration: 135, easing: "ease-out"});
      }
      const rect = field.getBoundingClientRect();
      const bounds = field.dataset.calcSet ? dialog.getBoundingClientRect() :
        {left: 0, right: window.innerWidth, top: topbarHeight, bottom: window.innerHeight};
      const width = Math.min(Math.max(rect.width, 290), bounds.right - bounds.left - 24);
      const left = Math.max(bounds.left + 12, Math.min(rect.left, bounds.right - width - 12));
      list.style.setProperty("--picker-width", `${width}px`);
      list.style.setProperty("--picker-offset", `${left - rect.left}px`);
      const roomBelow = bounds.bottom - rect.bottom;
      const roomAbove = rect.top - bounds.top;
      const above = roomBelow < Math.min(260, list.scrollHeight + 8) && roomAbove > roomBelow;
      list.classList.toggle("above", above);
      list.style.setProperty("--picker-room", `${Math.max(0, (above ? roomAbove : roomBelow) - 8)}px`);
      const option = active < 0 ? null : document.getElementById(`choice-${id}-${active}`);
      if (!option) {
        field.removeAttribute("aria-activedescendant");
        list.scrollTop = 0;
        return;
      }
      field.setAttribute("aria-activedescendant", option.id);
      list.scrollTop = previousScroll;
      if (option.offsetTop < list.scrollTop) list.scrollTop = option.offsetTop;
      const bottom = option.offsetTop + option.offsetHeight;
      if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight;
    },
    set_species(idPointer, idLength, valuePointer, valueLength) {
      const field = pickerField(read(idPointer, idLength));
      if (!field) return;
      const form = field.form;
      const value = read(valuePointer, valueLength);
      if (field.dataset.calcSet) {
        queueMicrotask(() => {
          if (form.isConnected && dialog.open) updateCalc(form, field.dataset.calcSet, value);
        });
        return;
      }
      field.value = value;
      updateStateFromSpecies(form);
      queueMicrotask(() => {
        if (form.isConnected) saveDraft(form, 0);
      });
    },
    encounter_updated(pointer, length) {
      const update = JSON.parse(read(pointer, length));
      const draft = drafts.get(update.id);
      const latest = !draft || draft.version === update.version;
      if (draft && latest) {
        clearTimeout(draft.timer);
        drafts.delete(update.id);
      }
      const stats = root.querySelector(".run-stats");
      if (stats && stats.innerHTML !== update.stats) stats.innerHTML = update.stats;
      for (const [id, html] of update.milestones ?? []) {
        const previous = document.getElementById(`milestone-${id}`);
        if (!previous) continue;
        const open = Array.from(previous.querySelectorAll("details"), panel => panel.open);
        const hadFocus = previous.contains(document.activeElement);
        previous.outerHTML = html;
        const milestone = document.getElementById(`milestone-${id}`);
        milestone.querySelectorAll("details").forEach((panel, index) => {
          panel.open = open[index] ?? false;
        });
        if (hadFocus) milestone.querySelector("summary").focus({preventScroll: true});
      }
      const form = document.getElementById(`entry-${update.id}`);
      if (!form) return false;
      const previousState = form.dataset.state;
      form.dataset.state = update.fields.state;
      if (latest) {
        for (const [name, value] of Object.entries(update.fields)) {
          const field = form.elements.namedItem(name);
          if (field.value !== value && document.activeElement !== field) field.value = value;
        }
        const icon = form.querySelector(".encounter-icon");
        const hadSprite = icon.querySelector(".pokemon-sprite");
        if (icon.innerHTML !== update.icon) icon.innerHTML = update.icon;
        const actions = form.querySelector(".encounter-actions");
        const focusedAction = actions.contains(document.activeElement);
        if (actions.innerHTML !== update.actions) {
          actions.innerHTML = update.actions;
          if (focusedAction) (actions.querySelector("[data-encounter-state]") ?? form.elements.species)
            .focus({preventScroll: true});
        }
        const syncControl = form.querySelector(".sync-control-slot");
        if (syncControl && syncControl.innerHTML !== update.syncControl) syncControl.innerHTML = update.syncControl;
        const caught = update.fields.state === "alive" && previousState !== "fainted" &&
          (previousState !== "alive" || !hadSprite) && icon.querySelector(".pokemon-sprite");
        if (caught && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
          icon.classList.add("capture-feedback");
          icon.addEventListener("animationend", function finishCatch(event) {
            if (event.animationName !== "catch-pop") return;
            icon.classList.remove("capture-feedback");
            icon.removeEventListener("animationend", finishCatch);
          });
        }
      }
      form.dataset.hideResolved = String(update.hideResolved);
      hideResolved(form);
      return update.advance && latest && form.contains(document.activeElement);
    },
    encounter_failed(pointer, length) {
      const {id, version, message} = JSON.parse(read(pointer, length));
      const draft = drafts.get(id);
      if (draft?.version === version) draft.sent = false;
      const error = document.getElementById(`entry-${id}`)?.querySelector(".form-error");
      if (error) {
        error.textContent = message;
        error.hidden = false;
      }
    },
    clipboard(pointer, length) {
      const value = read(pointer, length);
      Promise.resolve().then(() => navigator.clipboard.writeText(value))
        .then(() => emit("copied"), () => emit("copy_failed"));
    },
    report_error(pointer, length) {
      console.error(read(pointer, length));
    },
    poll_after(milliseconds) {
      setTimeout(() => emit("poll"), milliseconds);
    },
    overlay_style() {
      document.documentElement.classList.add("overlay-page");
      document.title = "Waypoint · Stream Overlay";
    }
  }});
  wasm = instance.exports;
  wasm.init();

  document.addEventListener("click", event => {
    if (event.target.closest("[data-open-save]")) {
      flushDrafts();
      void saveFiles.choose(dialog.querySelector("#calc-save"));
      return;
    }
    if (event.target.closest("[data-check-save]")) {
      flushDrafts();
      void saveFiles.check(true);
      return;
    }
    if (event.target.closest("[data-dismiss-save]")) { void saveFiles.dismiss(); return; }
    if (event.target.closest('[data-command="close"]')) saveFiles.cancel();
    const action = event.target.closest("button[data-encounter-state]");
    if (action) {
      const form = action.form;
      const state = action.dataset.encounterState;
      if (state === "open" || state === "missed") {
        form.elements.species.value = "";
        form.elements.nickname.value = "";
      } else if (!form.elements.species.value.trim()) {
        return;
      }
      form.elements.state.value = state;
      emit("picker_close", form.dataset.value);
      saveDraft(form, 0);
      return;
    }
    const choice = event.target.closest("[data-picker-option]");
    if (choice) {
      const field = choice.closest(".species-picker").querySelector("[data-picker]");
      emit("picker_choose", field.dataset.picker, {index: choice.dataset.pickerOption});
      return;
    }
    const dexChoice = event.target.closest("[data-dex-choice]");
    if (dexChoice) {
      event.preventDefault();
      chooseDex(dexChoice.closest(".dex-picker").querySelector("[data-dex-picker]"), dexChoice.closest("li"));
      return;
    }
    const field = event.target.closest("[data-picker][role=combobox]");
    if (field) {
      if (field.dataset.calcSet && field.value === field.dataset.selectionLabel) field.select();
      if (field.getAttribute("aria-expanded") === "false") pickerFilter(field);
    }
    const button = event.target.closest("button[data-command], a[data-command]");
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    if (button) {
      event.preventDefault();
      if (button.closest("#run-menu")) button.closest("#run-menu").open = false;
      if (["mode", "choose_run", "delete_run", "toggle_view_option", "jump_next", "save_review_open", "stop_save_sync", "resume_save_sync"].includes(button.dataset.command)) flushDrafts();
      if (["evolve", "undo_evolution"].includes(button.dataset.command)) flushDraft(button.dataset.value);
      emit(button.dataset.command, button.dataset.value);
      return;
    }
    const menu = event.target.closest(".toolbar-menu");
    for (const open of root.querySelectorAll(".toolbar-menu[open]")) {
      if (open !== menu) open.open = false;
    }
    const summary = event.target.closest("[data-area-lock][open] > summary");
    if (!summary) return;
    const lock = summary.parentElement;
    const pinnedOffset = summary.getBoundingClientRect().top - lock.getBoundingClientRect().top;
    if (pinnedOffset <= 1) return;
    event.preventDefault();
    const scrollTop = window.scrollY - pinnedOffset;
    lock.open = false;
    window.scrollTo({top: scrollTop, behavior: "instant"});
  });
  document.addEventListener("change", event => {
    const field = event.target;
    if (field.form?.matches(".save-review")) {
      if (field.name.startsWith("entry:")) field.form.elements.namedItem(`save:${field.name.slice(6)}`).checked = Boolean(field.value);
      for (const row of field.form.querySelectorAll("[data-save-dependency]")) {
        const linked = field.form.elements.namedItem(`save:${row.dataset.saveDependency}`)?.checked;
        const entry = field.form.elements.namedItem(`entry:${row.dataset.saveDependency}`)?.value;
        const checkbox = row.querySelector('[type="checkbox"]');
        checkbox.disabled = !linked || entry !== row.dataset.saveEntry;
        if (checkbox.disabled) checkbox.checked = false;
      }
    }
    if (field.id === "calc-save") {
      const file = field.files[0];
      if (!file) return;
      void saveFiles.read(file);
      field.value = "";
      return;
    }
    if (field.form?.matches(".save-review") && field.name.startsWith("entry:")) {
      field.setCustomValidity("");
      field.form.elements.namedItem(`save:${field.name.slice(6)}`).checked = Boolean(field.value);
      return;
    }
    if (field.form?.matches(".save-review") && field.name.startsWith("save:")) {
      field.form.elements.namedItem(`entry:${field.name.slice(5)}`)?.setCustomValidity("");
      return;
    }
    if (field.form?.matches("[data-calc-form]")) {
      if (!field.dataset.calcSet) updateCalc(field.form, field.name);
      return;
    }
    const select = event.target.closest("select[data-command]");
    if (!select) return;
    if (select.dataset.command === "choose_run") flushDrafts();
    emit(select.dataset.command, select.value);
    if (select.dataset.command === "jump_stage") select.selectedIndex = 0;
  });
  function updateCalc(form, field = "", selectedSet) {
    if (!form.reportValidity()) return;
    const fields = Object.fromEntries(new FormData(form));
    fields.override_level = String(form.elements.override_level.valueAsNumber);
    if (selectedSet !== undefined) fields[field] = selectedSet;
    emit("calc_update", field, fields);
  }
  function updateStateFromSpecies(form) {
    const {species, state} = form.elements;
    if (species.value.trim() && (state.value === "open" || state.value === "missed")) state.value = "alive";
  }
  function saveDraft(form, delay = 500, advance = false) {
    const id = form.dataset.value;
    const fields = Object.fromEntries(new FormData(form));
    const previous = drafts.get(id);
    if (previous && !advance && Object.keys(fields).every(key => fields[key] === previous.fields[key])) {
      if (delay === 0) flushDraft(id);
      return;
    }
    if (previous) clearTimeout(previous.timer);
    const error = form.querySelector(".form-error");
    error.hidden = true;
    const draft = {fields, advance, version: String(++draftVersion), sent: false};
    drafts.set(id, draft);
    if (!fields.species.trim() && fields.state === "open" && form.dataset.state === "open") {
      draft.localOnly = true;
      return;
    }
    if (delay === 0) flushDraft(id);
    else if (fields.species.trim() || form.dataset.state === "open") {
      draft.timer = setTimeout(() => flushDraft(id), delay);
    }
  }
  function flushDraft(id) {
    const draft = drafts.get(id);
    if (!draft || draft.sent || draft.localOnly) return;
    clearTimeout(draft.timer);
    draft.sent = true;
    emit("edit_encounter", id, {...draft.fields, version: draft.version, advance: String(draft.advance)});
  }
  function flushDrafts() {
    for (const id of drafts.keys()) flushDraft(id);
  }
  function hideResolved(form) {
    if (form.dataset.hideResolved === "true" && form.dataset.state !== "open" &&
        !form.contains(document.activeElement) && !drafts.has(form.dataset.value)) {
      form.closest(".editable").hidden = true;
    }
  }
  function pickerFilter(field) {
    emit("picker_filter", field.dataset.picker, {query: pickerQuery(field)});
  }
  const dexRows = field => [...field.closest(".dex-picker").querySelectorAll("li[data-dex-name]")];
  function closeDexPicker(field, restore = false) {
    const list = document.getElementById(field.getAttribute("aria-controls"));
    if (!list) return;
    list.hidden = true;
    field.setAttribute("aria-expanded", "false");
    field.removeAttribute("aria-activedescendant");
    if (restore) field.value = field.dataset.selected;
  }
  function showDexPicker(field) {
    const list = document.getElementById(field.getAttribute("aria-controls"));
    if (!list) return;
    const query = field.value.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
    let shown = 0;
    for (const [index, row] of dexRows(field).entries()) {
      row.id ||= `${list.id}-${index}`;
      row.hidden = !row.dataset.dexName.includes(query) || shown >= 24;
      row.setAttribute("aria-selected", "false");
      if (!row.hidden) shown++;
    }
    list.querySelector(".dex-empty").hidden = shown > 0;
    list.hidden = false;
    field.setAttribute("aria-expanded", "true");
    const first = dexRows(field).find(row => !row.hidden);
    if (first) {
      first.setAttribute("aria-selected", "true");
      field.setAttribute("aria-activedescendant", first.id);
    } else field.removeAttribute("aria-activedescendant");
  }
  function chooseDex(field, row) {
    if (!row) return;
    closeDexPicker(field);
    emit(field.dataset.dexPicker === "species" ? "dex_species" : "dex_move", row.querySelector("button").dataset.value);
  }
  document.addEventListener("input", event => {
    const field = event.target;
    if (event.isComposing || !field.matches("input")) return;
    if (field.dataset.dexPicker) { showDexPicker(field); return; }
    if (field.dataset.calcSet) {
      pickerFilter(field);
      return;
    }
    const form = field.closest(".quick-entry");
    if (!form) return;
    if (field.name === "species") {
      updateStateFromSpecies(form);
      if (field.hasAttribute("data-picker")) pickerFilter(field);
    }
    saveDraft(form);
  });
  document.addEventListener("change", event => {
    const field = event.target;
    const form = field.closest(".quick-entry");
    if (!form || !field.matches("select[name=method]")) return;
    saveDraft(form, 0);
  });
  // Focus can also change from a synchronous Rust host call.
  document.addEventListener("focusin", event => {
    const field = event.target;
    if (field.dataset.dexPicker) { field.select(); showDexPicker(field); return; }
    if (!field.matches("[data-picker][role=combobox]")) return;
    if (field.dataset.calcSet) field.select();
    if (restoringCalcFocus) return;
    queueMicrotask(() => {
      if (document.activeElement === field) pickerFilter(field);
    });
  });
  document.addEventListener("focusout", event => {
    const field = event.target;
    if (field.dataset.dexPicker) {
      queueMicrotask(() => {
        if (field.isConnected && !field.closest(".dex-picker").contains(document.activeElement)) {
          const exact = dexRows(field).find(row => row.querySelector("button").dataset.value.toLowerCase() === field.value.trim().toLowerCase());
          if (exact && field.value !== field.dataset.selected) chooseDex(field, exact);
          else closeDexPicker(field, true);
        }
      });
      return;
    }
    if (field.dataset.calcSet) {
      queueMicrotask(() => {
        if (field.isConnected && document.activeElement !== field) {
          field.value = field.dataset.selectionLabel;
          emit("picker_close", field.dataset.picker);
        }
      });
      return;
    }
    const form = field.closest(".quick-entry");
    if (!form) return;
    queueMicrotask(() => {
      if (field.hasAttribute("data-picker") && document.activeElement !== field) {
        emit("picker_close", field.dataset.picker);
      }
      if (form.isConnected && !form.contains(document.activeElement)) {
        flushDraft(form.dataset.value);
        hideResolved(form);
      }
    });
  });
  document.addEventListener("mousedown", event => {
    if (event.button === 0 && event.target.closest("[data-picker-option]")) event.preventDefault();
    if (event.button === 0 && event.target.closest("[data-dex-choice]")) event.preventDefault();
  });
  document.addEventListener("keydown", event => {
    const field = event.target;
    if (event.isComposing) return;
    if (field.dataset.dexPicker && ["ArrowDown", "ArrowUp", "Enter", "Escape"].includes(event.key)) {
      const list = document.getElementById(field.getAttribute("aria-controls"));
      if (event.key === "Escape") { event.preventDefault(); closeDexPicker(field, true); return; }
      if (list.hidden) showDexPicker(field);
      const visible = dexRows(field).filter(row => !row.hidden);
      if (!visible.length) return;
      event.preventDefault();
      const active = visible.findIndex(row => row.id === field.getAttribute("aria-activedescendant"));
      if (event.key === "Enter") { chooseDex(field, visible[Math.max(0, active)]); return; }
      const next = visible[(active + (event.key === "ArrowDown" ? 1 : visible.length - 1)) % visible.length];
      visible.forEach(row => row.setAttribute("aria-selected", String(row === next)));
      field.setAttribute("aria-activedescendant", next.id);
      next.scrollIntoView({block: "nearest"});
      return;
    }
    if (!field.matches("[data-picker][role=combobox]")) return;
    const command = {
      ArrowDown: "picker_next",
      ArrowUp: "picker_prev",
      Escape: field.getAttribute("aria-expanded") === "true" ? "picker_close" : null,
      Enter: field.hasAttribute("aria-activedescendant") ? "picker_choose" : null,
    }[event.key];
    if (!command && field.dataset.calcSet && event.key === "Enter") {
      event.preventDefault();
      if (document.getElementById(`choice-${field.dataset.picker}-0`)) {
        emit("picker_choose", field.dataset.picker, {index: "0"});
      }
      return;
    }
    if (!command) return;
    event.preventDefault();
    emit(command, field.dataset.picker, {query: pickerQuery(field)});
  });
  document.addEventListener("error", event => {
    if (event.target.matches?.("img[data-sprite]")) event.target.hidden = true;
  }, true);
  document.addEventListener("submit", event => {
    const form = event.target;
    event.preventDefault();
    if (form.matches("[data-calc-form]")) {
      updateCalc(form);
      return;
    }
    if (form.matches(".quick-entry")) {
      emit("picker_close", form.dataset.value);
      updateStateFromSpecies(form);
      saveDraft(form, 0, true);
      return;
    }
    if (form.matches(".save-review") && event.submitter?.value !== "sets_only") {
      for (const select of form.querySelectorAll('select[name^="entry:"]')) {
        const checked = form.elements.namedItem(`save:${select.name.slice(6)}`).checked;
        select.setCustomValidity(checked && !select.value ? "Choose an encounter for this Pokémon." : "");
        if (!select.reportValidity()) return;
      }
    }
    if (activeForm?.querySelector("[type=submit]:disabled")) return;
    const data = Object.fromEntries(new FormData(form, event.submitter));
    activeForm = form;
    form.querySelectorAll("[type=submit]").forEach(submit => { submit.disabled = true; });
    emit(form.dataset.command, form.dataset.value, data);
  });
  window.addEventListener("popstate", () => {
    flushDrafts();
    emit("location", location.pathname + location.search + location.hash);
  });
  if (!overlay) {
    window.addEventListener("online", () => tracker.sync());
    window.addEventListener("offline", () => tracker.sync());
    window.addEventListener("focus", () => tracker.sync());
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) flushDrafts();
      else tracker.sync();
    });
    window.addEventListener("pagehide", flushDrafts);
    document.addEventListener("focusout", () => setTimeout(refreshTracker, 0));
    dialog.addEventListener("cancel", event => { event.preventDefault(); emit("close"); });
    dialog.addEventListener("close", () => { saveFiles.cancel(); refreshTracker(); });
    document.querySelector("#device-dialog").addEventListener("close", refreshTracker);
    setInterval(() => {
      if (!document.hidden) {
        tracker.sync();
        refreshTracker();
      }
    }, 5000);
  }
  emit("location", location.pathname + location.search + location.hash);
})().catch(error => {
  console.error(error);
  document.querySelector("#app").innerHTML = '<main class="loading">Waypoint could not load. Reload to try again.</main>';
});
