import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {showdownDamage, writeShowdownResult} from "../../web/static/showdown-bridge.mjs";

const path = process.argv[2] ?? new URL("../../target/wasm32-unknown-unknown/release/waypoint_browser.wasm", import.meta.url);
const module = await WebAssembly.compile(await readFile(path));
const encoder = new TextEncoder();
const decoder = new TextDecoder();

function boot(url) {
  let wasm;
  const requests = [];
  function read(pointer, length) {
    return decoder.decode(new Uint8Array(wasm.memory.buffer, pointer, length));
  }
  function send(callback, value, ...args) {
    const bytes = encoder.encode(JSON.stringify(value));
    const pointer = wasm.allocate(bytes.length);
    new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
    wasm[callback](...args, pointer, bytes.length);
  }
  const browser = {
    importSave(bytes) {
      const pointer = wasm.allocate(bytes.length);
      new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
      wasm.import_save(pointer, bytes.length);
    },
    reduce(game, run, action) {
      const bytes = encoder.encode(JSON.stringify(game));
      const pointer = wasm.allocate(bytes.length);
      new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
      wasm.offline_catalog(pointer, bytes.length);
      send("offline_operation", {game_id: game.id, run, change: {kind: "update", action}});
      assert.equal(browser.offline.error, undefined);
      return {id: 1, run: browser.offline.run, summary: browser.offline.summary};
    },
    nextRequest() { return requests[0]; },
    event(command, value = "", fields = {}) { send("event", {command, value, fields}); },
    reply(url, value, body) {
      const request = requests.shift();
      assert.equal(request?.url, url);
      if (!Object.hasOwn(body ?? {}, "base_value")) delete request.body?.base_value;
      assert.deepEqual(request.body, body);
      send("response", value, request.token, 200);
    },
  };
  wasm = new WebAssembly.Instance(module, {browser: {
    showdown_damage(input, length, output, capacity) {
      return writeShowdownResult(wasm.memory, read, input, length, output, capacity);
    },
    request(token, post, p, n, bp, bn) {
      requests.push({token, url: read(p, n), body: post ? JSON.parse(read(bp, bn)) : undefined});
    },
    render(p, n) { browser.html = read(p, n); },
    focus_element(p, n) { browser.focus = read(p, n); },
    picker(p, n, hp, hn, active) { browser.choices = {id: read(p, n), html: read(hp, hn), active}; },
    set_species(p, n, sp, sn) { browser.selection = [read(p, n), read(sp, sn)]; },
    encounter_updated(p, n) {
      browser.encounter = JSON.parse(read(p, n));
      return browser.encounter.advance;
    },
    encounter_failed(p, n) { browser.error = JSON.parse(read(p, n)); },
    navigate(p, n) { browser.url = read(p, n); },
    back() { browser.backRequested = true; },
    dismiss_calc_history(p, n) { browser.url = read(p, n); browser.dismissedCalc = true; },
    report_error(p, n) { assert.fail(read(p, n)); },
    modal(p, n) { browser.modal = read(p, n); },
    form_error() {},
    notify() {},
    calc_output(error, pointer, length) { browser.calcOutput = {error, html: read(pointer, length)}; },
    calc_drafts(idPointer, idLength, dataPointer, dataLength) {
      browser.calcDrafts = {id: read(idPointer, idLength), toml: read(dataPointer, dataLength)};
    },
    clipboard() {},
    poll_after() {},
    overlay_style() {},
    offline_output(p, n) { browser.offline = JSON.parse(read(p, n)); },
  }}).exports;
  wasm.init();
  browser.event("location", url);
  return browser;
}

const summary = {
  level_cap: 15, cap_source: "Roxanne", next_battle: "roxanne", next_lock: "woods",
  captured: 0, living: 0, missed: 0, death_count: 0, recent_deaths: [], badges: 0, total_badges: 8,
};
const overlay = boot("/overlay/1");
overlay.reply("/api/runs/1/overview", {
  game: "Pokémon Emerald", summary,
  next_battle_name: "Roxanne", active_lock_name: null,
});
assert.match(overlay.html, /<h1 class="overlay-title">Pokémon Emerald<\/h1>/);
assert.match(overlay.html, /Level cap <strong>15/);
const noCapOverlay = boot("/overlay/1");
noCapOverlay.reply("/api/runs/1/overview", {
  game: "Pokémon Emerald", summary: {...summary, level_cap: null, cap_source: null},
  next_battle_name: null, active_lock_name: null,
});
assert.match(noCapOverlay.html, /Level cap <strong>∞<\/strong>/);

const game = {id: "emerald", name: "Pokémon Emerald", region: "Hoenn", generation: 3,
  pokedex: {
    Mudkip: {id: 258, types: ["Water"], icon: [234, 138, 19, 18]},
    Poochyena: {id: 261, types: ["Dark", "Dark"], icon: [10, 10, 20, 18]},
    Wurmple: 265, Nosepass: 299, Swampert: 260,
  },
  evolution_families: [[258, 259, 260]],
  moves: {
    Tackle: {type: "Normal", category: "physical", power: 35},
    "Take Down": {type: "Normal", category: "physical", power: 90},
    Acrobatics: {type: "Flying", category: "physical", power: 55},
    "Rock Tomb": {type: "Rock", category: "physical", power: 50, accuracy: 80, pp: 10},
    "Sand Attack": {type: "Ground", category: "status", accuracy: 100, pp: 15},
  },
  learnsets: {Mudkip: {Tackle: ["3L1"], "Rock Tomb": ["3M"], "Take Down": ["3E"]}},
  calc: {species: {
    Mudkip: {stats: [50, 70, 50, 50, 50, 40], growth: "medium_slow", id: 258, abilities: ["Torrent"]},
    Nosepass: {stats: [30, 45, 135, 45, 90, 30], growth: "medium_fast", id: 299, abilities: ["Sturdy"]},
  }, move_names: [], item_names: []},
  stages: [{name: "Stone Badge", entries: [
    {type: "encounter", id: "starter", name: "Starter", area: "Route 101", starter: true, suggestions: ["Mudkip"]},
    {type: "encounter", id: "route-101", name: "Route 101", area: "Route 101", suggestions: ["Poochyena", "Wurmple"]},
    {type: "area_lock", id: "woods", name: "Old lock title", notes: "Old lock notes", start: "Petalburg", end: "Rustboro",
      trainers: [
        {name: "Lyle", location: "Woods", team: [{species: "Wurmple", level: 3}]},
        {name: "Aqua Grunt", location: "Woods", required: true, battle: "aqua-grunt", sprite: "https://example.org/emerald/aqua-grunt.png",
          bag_items: [{name: "X Sp. Atk", count: 1}],
          team: [{species: "Poochyena", level: 9, item: "Oran Berry", moves: ["Howl", "Sand Attack"]}]},
        {name: "James", location: "Woods", team: [{species: "Wurmple", level: 3}]},
        {name: "Haley", location: "Woods", team: [{species: "Wurmple", level: 3}]},
      ]},
    {type: "area_lock", id: "roxanne-lock", location: "Rustboro Gym",
      steps: [{name: "Rustboro Gym", trainers: [
        {name: "Youngster Josh", location: "Rustboro Gym", team: [{species: "Geodude", level: 10, moves: ["Rock Tomb"]}]},
      ], forced_wild: [{name: "Wild Poochyena", team: [{species: "Poochyena", level: 10}]}]}]},
    {type: "battle", id: "roxanne", name: "Roxanne", kind: "gym", location: "Rustboro Gym", specialty: "Rock",
      badge: {name: "Stone Badge", icon: [101, 269, 16, 14]},
      bag_items: [{name: "Potion", count: 2}],
      team: [{species: "Nosepass", level: 15, item: "Oran Berry", moves: ["Rock Tomb"]}]},
    {type: "battle", id: "aqua-grunt", name: "Aqua Grunt", kind: "story", location: "Woods",
      specialty: "", team: [{species: "Poochyena", level: 9}]},
    {type: "area_lock", id: "museum", start: "Slateport City Pokémon Center", end: "Slateport City Pokémon Center",
      steps: [{name: "Oceanic Museum"}]},
  ]}],
};
const run = {
  game_id: "emerald", revision: 0, league_started: false, encounters: {}, defeated: [], locks: {},
  view_options: {show_area_locks: true, show_team_caps: false},
};

const variantGame = structuredClone(game);
variantGame.starter_families = {Mudkip: ["Marshtomp", "Swampert"]};
variantGame.stages[0].entries.push({
  type: "side_area", id: "rival-check", name: "Rival check",
  steps: [{name: "Route 103", trainers: [{
    name: "Brendan / May", location: "Route 103",
    opponent_teams: {
      Brendan: {Mudkip: [{species: "Mudkip", level: 5, ability: "Torrent",
        moves: ["Tackle"], nature: 3, ivs: [4, 4, 4, 4, 4, 4],
        evs: [0, 0, 0, 0, 0, 0], stats: [20, 12, 10, 10, 10, 9]}]},
      May: {Mudkip: [{species: "Nosepass", level: 9, ability: "Sturdy",
        moves: ["Rock Tomb"], nature: 8, ivs: [12, 12, 12, 12, 12, 12],
        evs: [8, 0, 0, 0, 0, 0], stats: [25, 14, 30, 14, 22, 11]}]},
    },
  }]}],
});
const rivalTracker = boot("/");
const rivalRun = {...run, encounters: {starter: {status: "caught", caught: {
  original: {species: "Mudkip", nickname: ""}, method: "starter"}}}};
rivalTracker.reply("/api/runs", [{id: 1, game_id: run.game_id}]);
rivalTracker.reply("/api/games", [{id: game.id, name: game.name}]);
rivalTracker.reply("/api/runs/1", {id: 1, run: rivalRun, summary});
rivalTracker.reply("/api/games/emerald", variantGame);
rivalTracker.event("calc", "rival-check:0");
assert.doesNotMatch(rivalTracker.modal ?? "", /Damage calculator/);
rivalTracker.event("choose_opponent", "May");
rivalTracker.reply("/api/runs/1", {id: 1, run: {...rivalRun, revision: 1, opponent_choice: "May"}, summary},
  {action: "choose_opponent", name: "May", revision: 0});
rivalTracker.event("calc", "rival-check:0");
assert.match(rivalTracker.modal, /data-selection-label="Nosepass · Lv 9"/);
assert.match(rivalTracker.modal, /name="enemy_iv0" value="12"/);
assert.match(rivalTracker.modal, /name="enemy_ev0" value="8"/);

const tracker = boot("/");
tracker.reply("/api/runs", [{id: 1, game_id: run.game_id}]);
tracker.reply("/api/games", [{id: game.id, name: game.name}]);
tracker.reply("/api/runs/1", {id: 1, run, summary});
tracker.reply("/api/games/emerald", game);
for (const id of ["heartgold", "soulsilver"]) {
  const version = boot("/");
  const versionGame = {...game, id, name: `Pokémon ${id}`};
  const versionRun = {...run, game_id: id};
  version.reply("/api/runs", [{id: 1, game_id: id}]);
  version.reply("/api/games", [{id, name: versionGame.name}]);
  version.reply("/api/runs/1", {id: 1, run: versionRun, summary});
  version.reply(`/api/games/${id}`, versionGame);
  assert.match(version.html, /data-command="save_review_open"[^>]*aria-label="Import save"[^>]*><svg aria-hidden="true"\s+class="control-icon lucide lucide-save"[\s\S]*?viewBox="0 0 24 24"/);
  version.event("save_review_open");
  assert.match(version.modal, /id="dialog-title">Import save<\/h2>/);
}
tracker.event("mode", "dex");
assert.match(tracker.html, /data-dex-picker="species"[^>]*role="combobox"/);
assert.match(tracker.html, /data-dex-picker="move"[^>]*role="combobox"/);
assert.doesNotMatch(tracker.html, /dex-browser|dex-species-list/);
tracker.event("dex_species", "Mudkip");
assert.match(tracker.html, /Level-up moves[\s\S]*Lv 1[\s\S]*Tackle/);
assert.match(tracker.html, /Machine moves \(TM\/HM\/TR\)[\s\S]*Rock Tomb/);
tracker.event("mode", "tracker");
const noCapTracker = boot("/");
noCapTracker.reply("/api/runs", [{id: 1, game_id: run.game_id}]);
noCapTracker.reply("/api/games", [{id: game.id, name: game.name}]);
noCapTracker.reply("/api/runs/1", {id: 1, run, summary: {...summary, level_cap: null, cap_source: null}});
noCapTracker.reply("/api/games/emerald", game);
assert.match(noCapTracker.html, /<dt>Level cap<\/dt><dd>∞<\/dd>/);
assert.match(tracker.html, /data-command="jump_next"[^>]*><span class="jump-label">Jump to next/);
tracker.event("jump_next");
assert.equal(tracker.focus, "inline-woods");
tracker.event("mode", "box");
assert.doesNotMatch(tracker.html, /data-command="jump_next"/);
tracker.event("mode", "dex");
assert.doesNotMatch(tracker.html, /data-command="jump_next"/);
tracker.event("mode", "tracker");
assert.match(tracker.html, /class="button jump-button header-jump" data-command="jump_next"/);
assert.match(tracker.html, /<h1 id="page-title" tabindex="-1">Pokémon Emerald<\/h1>/);
assert.equal(tracker.focus, "page-title");
assert.match(tracker.html, /<header class="topbar">[\s\S]*?<dl class="run-stats"[\s\S]*?<\/dl>[\s\S]*?<\/header>\s*<main/);
assert.doesNotMatch(tracker.html, /href="\/overlay\//);
assert.doesNotMatch(tracker.html.match(/<header class="topbar">[\s\S]*?<\/header>/)[0], /badge-icon/);
assert.match(tracker.html, /id="milestone-roxanne"[\s\S]*?class="badge-icon pending" role="img" aria-label="Stone Badge, Pending"/);
assert.match(tracker.html, /id="inline-roxanne-lock" data-area-lock>\s*<summary>.*<strong>Rustboro Gym<\/strong><small>Area Lock · 0 required trainers · Lv 10<\/small>/);
assert.match(tracker.html, /id="inline-woods" data-area-lock>\s*<summary>.*<small>Area Lock · 1 required trainer · Lv 3–9<\/small>.*class="milestone-controls".*<\/summary>/);
assert.match(tracker.html, /id="inline-museum" data-area-lock>\s*<summary>.*Oceanic Museum.*<small>Area Lock<\/small>/);
assert.doesNotMatch(tracker.html, /id="milestone-aqua-grunt"/);
assert.doesNotMatch(tracker.html, /trainer-team-preview/);
assert.match(tracker.html, /<strong>Wild Poochyena<\/strong>.*>Forced wild<\/span>.*<\/summary>/);
assert.doesNotMatch(tracker.html, /data-command="record_win" data-value="aqua-grunt"/);
assert.match(tracker.html, /class="battle-bag"><dt>Bag items<\/dt><dd>.*\/items\/potion\.png[^>]*>Potion ×2/);
assert.match(tracker.html, /data-command="calc" data-value="roxanne">Damage calc<\/button>/);
tracker.event("calc", "roxanne");
assert.match(tracker.modal, /id="dialog-title">Damage calculator/);
assert.match(tracker.modal, /id="calc-save"/);
assert.match(tracker.modal, /name="enemy" value="team:0"/);
assert.match(tracker.modal, /data-selection-label="Nosepass · Lv 15"/);
assert.match(tracker.modal, /Set Pokémon to level/);
assert.match(tracker.modal, /name="override_level"[^>]*value="15"/);
assert.match(tracker.modal, /<summary>Battle effects<\/summary>/);
assert.match(tracker.modal, /<summary>Move effects<\/summary>/);
assert.doesNotMatch(tracker.modal, /name="isFairyAura"/);
tracker.event("picker_filter", "calc:enemy", {query: "nOsE"});
assert.match(tracker.choices.html, /Trainer team[\s\S]*Nosepass · Lv 15[\s\S]*Pokédex[\s\S]*Nosepass/);
assert.doesNotMatch(tracker.choices.html, /Mudkip/);
tracker.event("picker_filter", "calc:player", {query: "nos"});
assert.match(tracker.choices.html, /Pokédex[\s\S]*Nosepass/);
assert.doesNotMatch(tracker.choices.html, /Trainer team/);
tracker.event("picker_next", "calc:player", {query: "nos"});
tracker.event("picker_choose", "calc:player");
assert.deepEqual(tracker.selection, ["calc:player", "dex:Nosepass"]);
tracker.event("picker_filter", "calc:player", {query: "no match"});
assert.match(tracker.choices.html, /No matching sets/);
tracker.event("picker_close", "calc:player");
assert.match(tracker.modal, /Mudkip Tackle vs\. .*Nosepass: \d+-\d+ \(\d+/);
assert.match(tracker.modal, /Possible damage amounts:/);
assert.match(tracker.modal, /name="player_power0"[^>]*placeholder="35"/);
assert.doesNotMatch(tracker.modal, /<strong>35 BP ·/);
assert.match(tracker.modal, /class="calc-sprite"[^>]*\/pokemon\/258\.png/);
assert.match(tracker.modal, /<legend>Opponent<\/legend>[\s\S]*?class="calc-held-item"[^>]*title="Oran Berry"[^>]*>[^<]*<img[^>]*\/items\/oran-berry\.png/);
tracker.event("calc_update", "weather", {player: "dex:Mudkip", enemy: "team:0", attack: "player:0",
  player_move0: "Tackle", enemy_move0: "Rock Tomb", enemy_item: "Oran Berry", weather: "rain"});
assert.match(tracker.calcOutput.html, /Possible damage amounts:/);
tracker.event("calc_update", "player_item", {player: "dex:Mudkip", enemy: "team:0", attack: "player:0",
  player_move0: "Tackle", enemy_move0: "Rock Tomb", player_item: "Silk Scarf", enemy_item: "Oran Berry"});
assert.match(tracker.modal, /Silk Scarf Mudkip Tackle vs\./);
assert.match(tracker.modal, /class="calc-held-item"[^>]*title="Silk Scarf"[^>]*><img[^>]*\/items\/silk-scarf\.png/);
tracker.event("calc_update", "player_move0", {player: "dex:Mudkip", enemy: "team:0", attack: "player:0",
  player_move0: "Take Down", enemy_move0: "Rock Tomb"});
assert.doesNotMatch(tracker.modal, /class="calc-held-item"/);
assert.match(tracker.modal, /name="player_power0"[^>]*placeholder="90"/);
assert.match(tracker.modal, /recoil damage/);
tracker.event("calc_update", "player_move0", {player: "dex:Mudkip", enemy: "team:0", attack: "player:0",
  player_move0: "Acrobatics", enemy_move0: "Rock Tomb"});
assert.match(tracker.modal, /Acrobatics<\/strong><p>Move data unavailable<\/p>/);
tracker.event("calc_update", "player_item", {player: "dex:Mudkip", enemy: "team:0", attack: "player:0",
  player_move0: "Acrobatics", player_item: "Oran Berry", enemy_move0: "Rock Tomb"});
assert.match(tracker.modal, /Acrobatics<\/strong><p>Move data unavailable<\/p>/);
assert.match(tracker.modal, /class="calc-held-item"[^>]*title="Oran Berry"/);
tracker.event("calc_update", "player_item", {player: "dex:Mudkip", enemy: "team:0", attack: "player:0",
  player_move0: "Acrobatics", player_item: "", enemy_move0: "Rock Tomb"});
assert.doesNotMatch(tracker.modal, /class="calc-held-item"/);
const calcFields = {player: "dex:Mudkip", enemy: "team:0", attack: "player:0",
  player_move0: "Tackle", enemy_move0: "Rock Tomb", player_level: "12"};
tracker.event("calc_update", "player_level", calcFields);
assert.match(tracker.modal, /name="player_level" value="12">/);
tracker.event("calc_update", "set_level", {...calcFields, set_level: "on", override_level: "27"});
assert.match(tracker.modal, /name="player_level" value="27" disabled>/);
assert.match(tracker.modal, /name="enemy_level" value="15">/);
const {player_level: naturalLevel, ...overridden} = calcFields;
tracker.event("calc_update", "override_level", {...overridden, set_level: "on", override_level: "24"});
assert.match(tracker.modal, /name="player_level" value="24" disabled>/);
tracker.event("calc_update", "set_level", {...overridden, override_level: "24"});
assert.match(tracker.modal, new RegExp(`name="player_level" value="${naturalLevel}">`));
tracker.event("calc_update", "set_level", {...calcFields, set_level: "on", override_level: "24"});
tracker.event("close");
tracker.event("calc", "roxanne");
assert.match(tracker.modal, /name="set_level" checked/);
assert.match(tracker.modal, /name="override_level"[^>]*value="24"/);
assert.match(tracker.modal, /name="player_level" value="24" disabled>/);
tracker.event("close");
const draftGame = structuredClone(game);
draftGame.encounter_tables = {"Route 101": {
  Starter: [{pokemon: "Mudkip", min_level: 5, max_level: 5}],
  Walk: [{pokemon: "Poochyena", min_level: 2, max_level: 3, condition: "After rain"}],
}};
draftGame.pokedex.Marshtomp = {id: 259, types: ["Water", "Ground"], icon: [12, 16, 20, 22]};
draftGame.calc.species.Marshtomp = {stats: [70, 85, 70, 60, 70, 50], growth: "medium_slow", id: 259, abilities: ["Torrent"]};
draftGame.evolutions = {Mudkip: ["Marshtomp"]};
draftGame.stages[0].entries.find(entry => entry.id === "roxanne").warning_before = "No party change";
draftGame.stages[0].entries.find(entry => entry.id === "roxanne").format = "multi";
draftGame.stages[0].entries.find(entry => entry.id === "roxanne").forced_heal_after = "Outside lock heal";
draftGame.stages[0].entries.find(entry => entry.id === "woods").trainers[1].warning_before = "No party change";
draftGame.stages[0].entries.find(entry => entry.id === "woods").trainers[1].format = "double";
draftGame.stages[0].entries.find(entry => entry.id === "woods").trainers[1].can_fight_singly = true;
draftGame.stages[0].entries.push({type: "side_area", id: "optional-cave", name: "Optional Cave",
  steps: [{name: "Optional Cave", heal_after_each_battle: "Partner", forced_heal: "Partner", trainers: [
    {name: "Cave Trainer", location: "Optional Cave", team: [{species: "Nosepass", level: 12}]},
  ]}],
});
draftGame.stages[0].entries.push({type: "side_area", id: "optional-beach", name: "Optional Beach",
  steps: [{name: "Optional Beach", trainers: [
    {name: "Beach Trainer", location: "Optional Beach", team: [{species: "Nosepass", level: 12}]},
  ]}],
});
draftGame.learnsets.Mudkip["Take Down"] = ["3L20", "3E"];
draftGame.learnsets.Mudkip.Acrobatics = ["3E"];
draftGame.learnsets.Mudkip["Sand Attack"] = ["3S"];
draftGame.learnsets.Poochyena = {Tackle: ["3L1"], "Sand Attack": ["3T"]};
const draftRun = {...run, encounters: {
  starter: {status: "caught", caught: {original: {species: "Mudkip", nickname: "Reef"}, method: "starter"}},
  "route-101": {status: "caught", caught: {original: {species: "Poochyena", nickname: "Scout"}, method: "wild"}},
}};
const draftTracker = boot("/");
draftTracker.reply("/api/runs", [{id: 1, game_id: draftRun.game_id}]);
draftTracker.reply("/api/games", [{id: draftGame.id, name: draftGame.name}]);
draftTracker.reply("/api/runs/1", {id: 1, run: draftRun, summary});
draftTracker.reply("/api/games/emerald", draftGame);
assert.match(draftTracker.html, /class="warning-row"[^>]*>[\s\S]*class="warning-icon"[\s\S]*No party change[\s\S]*id="milestone-roxanne"/);
assert.match(draftTracker.html, /class="warning-row"[^>]*>[\s\S]*No party change[\s\S]*id="trainer-woods-1"/);
assert.match(draftTracker.html, /class="battle-format" title="Multi battle"/);
assert.match(draftTracker.html, /class="battle-format" title="Fight separately as singles or together as a double battle"[\s\S]*?Singles \/ Double/);
assert.match(draftTracker.html, /id="optional-areas-optional-cave"><summary>2 optional areas<\/summary>[\s\S]*?id="milestone-optional-cave"[\s\S]*?id="milestone-optional-beach"/);
assert.doesNotMatch(draftTracker.html, /id="milestone-optional-cave"[\s\S]*?(?:Auto-heal segment|Forced heal)/);
assert.doesNotMatch(draftTracker.html, /Outside lock heal/);
assert.doesNotMatch(draftTracker.html, /data-command="lock_start" data-value="optional-cave"/);
draftTracker.event("calc", "optional-cave:0");
assert.match(draftTracker.modal, /Cave Trainer/);
draftTracker.event("close");
draftTracker.event("mode", "planner");
assert.match(draftTracker.html, /id="optional-areas-optional-cave"><summary>2 optional areas<\/summary>[\s\S]*?id="plan-optional-cave"[\s\S]*?id="plan-optional-beach"/);
assert.match(draftTracker.html, /data-command="trainer_lookup" data-value="optional-cave:0"/);
assert.match(draftTracker.html, /data-command="trainer_lookup" data-value="woods:0"/);
assert.match(draftTracker.html, /data-command="trainer_lookup" data-value="roxanne"/);
const hiddenOptional = draftTracker.reduce(draftGame, draftRun, {action: "toggle_view_option", option: "optional_areas"});
assert.equal(hiddenOptional.run.view_options.show_optional_areas, false);
const hiddenOptionalTracker = boot("/");
hiddenOptionalTracker.reply("/api/runs", [{id: 1, game_id: draftRun.game_id}]);
hiddenOptionalTracker.reply("/api/games", [{id: draftGame.id, name: draftGame.name}]);
hiddenOptionalTracker.reply("/api/runs/1", hiddenOptional);
hiddenOptionalTracker.reply("/api/games/emerald", draftGame);
assert.doesNotMatch(hiddenOptionalTracker.html, /id="milestone-optional-(?:cave|beach)"/);
assert.match(hiddenOptionalTracker.html, /aria-pressed="false"><span>Show optional areas<\/span><span class="setting-state">Off<\/span>/);
hiddenOptionalTracker.event("mode", "planner");
assert.doesNotMatch(hiddenOptionalTracker.html, /id="plan-optional-(?:cave|beach)"/);
draftTracker.event("trainer_lookup", "optional-cave:0");
assert.match(draftTracker.modal, /Cave Trainer[\s\S]*Nosepass/);
draftTracker.event("close");
draftTracker.event("mode", "tracker");
assert.match(draftTracker.html, /<li class="is-duplicate"><button type="button" class="encounter-table-pokemon" data-command="dex_species" data-value="Poochyena" aria-label="View Poochyena in Pokédex">/);
assert.match(draftTracker.html, /After rain/);
const starterTable = draftTracker.html.match(/id="encounter-table-starter"[^>]*>[\s\S]*?<\/div>/)[0];
const routeTable = draftTracker.html.match(/id="encounter-table-route-101"[^>]*>[\s\S]*?<\/div>/)[0];
assert.match(starterTable, /data-value="Mudkip"/);
assert.doesNotMatch(starterTable, /data-value="Poochyena"/);
assert.match(routeTable, /data-value="Poochyena"/);
assert.doesNotMatch(routeTable, /data-value="Mudkip"/);
draftTracker.event("dex_species", "Poochyena");
assert.match(draftTracker.html, /<h2>Poochyena<\/h2>/);
draftTracker.event("mode", "tracker");
draftTracker.event("mode", "planner");
assert.match(draftTracker.html, /class="warning-row"[^>]*>[\s\S]*class="warning-icon"[\s\S]*No party change[\s\S]*id="plan-roxanne"/);
draftTracker.event("mode", "tracker");
const directCalc = boot("/?run=1&calc=roxanne");
directCalc.reply("/api/runs", [{id: 1, game_id: draftRun.game_id}]);
directCalc.reply("/api/games", [{id: draftGame.id, name: draftGame.name}]);
directCalc.reply("/api/runs/1", {id: 1, run: draftRun, summary});
directCalc.reply("/api/games/emerald", draftGame);
assert.match(directCalc.modal, /Damage calculator/);
assert.match(directCalc.modal, /name="battle" value="doubles" checked/);
for (const format of ["triple", "rotation"]) {
  const formatGame = structuredClone(draftGame);
  formatGame.generation = 5;
  const battle = formatGame.stages[0].entries.find(entry => entry.id === "roxanne");
  battle.format = format;
  Object.assign(battle.team[0], {
    ability_choices: ["Sturdy", "Magnet Pull"],
    nature: 0,
    ivs: [0, 0, 0, 0, 0, 0],
    evs: [0, 0, 0, 0, 0, 0],
    stats: [34, 18, 45, 18, 32, 14],
  });
  const formatCalc = boot("/?run=1&calc=roxanne");
  formatCalc.reply("/api/runs", [{id: 1, game_id: draftRun.game_id}]);
  formatCalc.reply("/api/games", [{id: formatGame.id, name: formatGame.name}]);
  formatCalc.reply("/api/runs/1", {id: 1, run: draftRun, summary});
  formatCalc.reply("/api/games/emerald", formatGame);
  assert.match(formatCalc.modal, new RegExp(`name="battle" value="${format}" checked`));
  assert.match(formatCalc.modal, /name="enemy_ability"><option value="" selected>Choose ability<\/option><option value="Sturdy">/);
  assert.match(formatCalc.modal, /Choose the trainer’s ability before calculating damage/);
}
assert.match(draftTracker.html, /data-command="calc" data-value="">Damage calc<\/button>/);
draftTracker.event("calc", "");
assert.match(draftTracker.modal, /Your Pokémon/);
assert.match(draftTracker.modal, /Opponent/);
assert.doesNotMatch(draftTracker.modal, /group="Trainer team"/);
draftTracker.event("close");
draftTracker.event("mode", "dex");
draftTracker.event("dex_move", "Rock Tomb");
assert.match(draftTracker.html, /Can learn <span>1<\/span>[\s\S]*data-command="dex_species" data-value="Mudkip"/);
assert.match(draftTracker.html, /Cannot learn <span>1<\/span>[\s\S]*data-command="dex_species" data-value="Poochyena"/);
assert.match(draftTracker.html, /class="dex-box-source">TM<\/small>/);
assert.ok(draftTracker.html.indexOf('class="dex-box-choice') < draftTracker.html.indexOf('data-dex-name="mudkip"'));
draftTracker.event("dex_move", "Tackle");
assert.match(draftTracker.html, /class="dex-box-source">Lv 1<\/small>/);
draftTracker.event("dex_move", "Sand Attack");
assert.match(draftTracker.html, /class="dex-box-source">Tutor<\/small>/);
const deadRun = structuredClone(draftRun);
deadRun.encounters["route-101"] = {status: "dead", caught: deadRun.encounters["route-101"].caught, cause: "", sequence: 1};
const deadTracker = boot("/");
deadTracker.reply("/api/runs", [{id: 1, game_id: deadRun.game_id}]);
deadTracker.reply("/api/games", [{id: draftGame.id, name: draftGame.name}]);
deadTracker.reply("/api/runs/1", {id: 1, run: deadRun, summary});
deadTracker.reply("/api/games/emerald", draftGame);
deadTracker.event("mode", "dex");
deadTracker.event("dex_move", "Rock Tomb");
assert.match(deadTracker.html, /dex-box-choice is-fainted[^>]*>[\s\S]*Scout/);
assert.doesNotMatch(deadTracker.html, /dex-box-result[^>]*data-value="Poochyena"/);
draftTracker.event("dex_species", "Mudkip");
assert.match(draftTracker.html, /class="button plain dex-evolution-target" data-command="dex_species" data-value="Marshtomp"><span class="pokemon-sprite/);
assert.match(draftTracker.html, /class="dex-move-row is-above-cap"[^>]*><small>Lv 20<\/small><strong>Take Down/);
assert.doesNotMatch(draftTracker.html, /<small>Egg<\/small>|<small>Event<\/small>/);
draftTracker.event("dex_species", "Poochyena");
assert.match(draftTracker.html, /<h2>Poochyena<\/h2>/);
draftTracker.event("mode", "tracker");
draftTracker.event("calc", "roxanne");
assert.match(draftTracker.modal, /Reset sets/);
assert.match(draftTracker.modal, /name="battle" value="doubles" checked/);
assert.match(draftTracker.modal, /Evolve for this calc[\s\S]*Marshtomp/);
assert.match(draftTracker.modal, /name="player_evolution"[^>]*list="calc-evolutions-player"|list="calc-evolutions-player"[^>]*name="player_evolution"/);
draftTracker.event("calc_update", "weather", {player: "save:0", enemy: "team:0", attack: "player:0", battle: "doubles", weather: "rain"});
assert.match(draftTracker.modal, /name="weather" value="rain" checked/);
draftTracker.event("calc_data", "Mudkip");
assert.match(draftTracker.html, /Back to calculator/);
assert.match(draftTracker.html, /<h1 id="page-title" tabindex="-1">Pokédex/);
assert.equal(draftTracker.url, "/?run=1&from_calc=roxanne#dex");
draftTracker.event("dex_return_calc");
assert.equal(draftTracker.backRequested, true);
draftTracker.event("location", "/?run=1&calc=roxanne");
assert.match(draftTracker.modal, /Damage calculator/);
assert.match(draftTracker.modal, /name="weather" value="rain" checked/);
assert.match(draftTracker.modal, /name="battle" value="doubles" checked/);
draftTracker.event("location", "/?run=1&from_calc=roxanne#dex");
assert.equal(draftTracker.modal, "");
draftTracker.event("location", "/?run=1&calc=roxanne");
assert.match(draftTracker.modal, /Damage calculator/);
draftTracker.event("calc_update", "player_move0", {player: "save:0", enemy: "team:0", attack: "player:0",
  player_move0: "Take Down", enemy_move0: "Rock Tomb"});
assert.match(draftTracker.modal, /name="player_move0"[^>]*value="Take Down"/);
draftTracker.event("calc_update", "player_stage1", {player: "save:0", enemy: "team:0", attack: "player:0",
  player_move0: "Take Down", player_stage1: "2", enemy_move0: "Rock Tomb"});
assert.match(draftTracker.calcDrafts.toml, /stages = \[0, 0, 0, 0, 0, 0\]/);
draftTracker.event("location", "/?run=1");
assert.equal(draftTracker.modal, "");
draftTracker.event("location", "/?run=1&calc=roxanne");
assert.match(draftTracker.modal, /name="player_move0"[^>]*value="Take Down"/);
assert.match(draftTracker.modal, /name="player_stage1"[^>]*>[\s\S]*?<option value="0" selected>/);
draftTracker.event("close");
assert.match(draftTracker.calcDrafts.toml, /Take Down/);
const resumedDraft = boot("/");
resumedDraft.reply("/api/runs", [{id: 1, game_id: draftRun.game_id}]);
resumedDraft.reply("/api/games", [{id: draftGame.id, name: draftGame.name}]);
resumedDraft.reply("/api/runs/1", {id: 1, run: draftRun, summary});
resumedDraft.reply("/api/games/emerald", draftGame);
const legacyStageDraft = draftTracker.calcDrafts.toml.replace("stages = [0, 0, 0, 0, 0, 0]", "stages = [0, 2, 0, 0, 0, 0]");
resumedDraft.event("calc_drafts_load", "1", {toml: legacyStageDraft});
resumedDraft.event("calc", "roxanne");
assert.match(resumedDraft.modal, /name="player_move0"[^>]*value="Take Down"/);
assert.match(resumedDraft.modal, /name="player_stage1"[^>]*>[\s\S]*?<option value="0" selected>/);
draftTracker.event("calc", "roxanne");
assert.match(draftTracker.modal, /name="player_move0"[^>]*value="Take Down"/);
draftTracker.event("calc_update", "player_evolution", {player: "save:0", enemy: "team:0", attack: "player:0",
  player_move0: "Take Down", player_evolution: "Marshtomp", enemy_move0: "Rock Tomb"});
assert.match(draftTracker.modal, /Temporary evolution from Mudkip/);
assert.match(draftTracker.modal, /<strong>Marshtomp<\/strong>/);
draftTracker.event("calc_reset");
assert.doesNotMatch(draftTracker.calcDrafts.toml, /Take Down/);
assert.match(draftTracker.modal, /<strong>Mudkip<\/strong>/);
assert.match(draftTracker.modal, /name="player_move0"[^>]*value="Tackle"/);
draftTracker.event("close");
const fastGame = structuredClone(game);
fastGame.stages[0].entries.find(entry => entry.id === "woods").alternate_start = "Oldale Pokémon Center";
fastGame.calc.species.Nosepass.stats[5] = 150;
fastGame.stages[0].entries.find(entry => entry.id === "roxanne").team[0].moves = ["Rock Tomb", "Take Down"];
const fastTracker = boot("/");
fastTracker.reply("/api/runs", [{id: 1, game_id: run.game_id}]);
fastTracker.reply("/api/games", [{id: game.id, name: game.name}]);
fastTracker.reply("/api/runs/1", {id: 1, run, summary});
fastTracker.reply("/api/games/emerald", fastGame);
assert.match(fastTracker.html, /<strong title="Petalburg or Oldale Pokémon Center">Petalburg or Oldale<\/strong>/);
assert.match(fastTracker.html, /class="lock-stop endpoint"><span class="lock-waypoint">Petalburg or Oldale Pokémon Center<\/span>/);
fastTracker.event("calc", "roxanne");
assert.match(fastTracker.modal, /id="calc-attack-1-1" value="enemy:1" checked[^>]*>Take Down/);
fastTracker.event("calc_update", "attack", {player: "dex:Mudkip", enemy: "team:0", attack: "player:0",
  player_move0: "Tackle", enemy_move0: "Rock Tomb", enemy_move1: "Take Down"});
fastTracker.event("calc_update", "weather", {player: "dex:Mudkip", enemy: "team:0", attack: "player:0",
  player_move0: "Tackle", enemy_move0: "Rock Tomb", enemy_move1: "Take Down", weather: "rain"});
assert.match(fastTracker.calcOutput.html, /id="calc-attack-0-0" value="player:0" checked[^>]*>Tackle/);
assert.ok(tracker.html.indexOf('id="inline-roxanne-lock"') < tracker.html.indexOf('id="inline-roxanne"'));
assert.doesNotMatch(tracker.html, /hero-art|Up next/);
assert.match(tracker.html, /class="quick-entry" id="entry-starter"/);
assert.match(tracker.html, /role="combobox" aria-autocomplete="list"/);
assert.doesNotMatch(tracker.html, /<select name="state"/);
assert.doesNotMatch(tracker.html, /data-command="filter"/);
assert.match(tracker.html, /data-encounter-state="missed"[^\n]*>Miss<\/button>/);
assert.match(tracker.html, /<h1[^>]*>Pokémon Emerald<\/h1>/);
assert.match(tracker.html, /class="run-menu-choice" data-command="choose_run" data-value="1" aria-current="true">Pokémon Emerald<\/button>/);
assert.match(tracker.html, /id="run-settings"/);
assert.match(tracker.html, /id="run-settings"><summary class="button icon-only" aria-label="Run settings"[^>]*><svg aria-hidden="true"\s+class="control-icon lucide lucide-settings"[\s\S]*?viewBox="0 0 24 24"/);
tracker.event("new");
assert.match(tracker.modal, /<select name="game_id"/);
assert.match(tracker.modal, /name="show_area_locks" checked/);
assert.match(tracker.modal, /name="show_team_caps"/);
tracker.event("picker_filter", "route-101", {query: ""});
assert.match(tracker.choices.html, /This location/);
assert.match(tracker.choices.html, /local-sprite/);
assert.match(tracker.choices.html, /data-type="dark"/);
assert.equal([...tracker.choices.html.matchAll(/data-type="dark"/g)].length, 1);
assert.ok(tracker.choices.html.indexOf("Poochyena") < tracker.choices.html.indexOf("Wurmple"));
assert.doesNotMatch(tracker.choices.html, /Mudkip/);
tracker.event("picker_next", "route-101");
assert.equal(tracker.choices.active, 0);
tracker.event("picker_next", "route-101");
assert.equal(tracker.choices.active, 1);
tracker.event("picker_choose", "route-101");
assert.deepEqual(tracker.selection, ["route-101", "Wurmple"]);
assert.equal(tracker.choices.html, "");
tracker.event("picker_filter", "route-101", {query: "mud"});
assert.match(tracker.choices.html, /Other Pokémon/);
assert.match(tracker.choices.html, /Mudkip/);
tracker.event("picker_close", "route-101");
assert.equal(tracker.choices.html, "");

assert.match(tracker.html, /<details class="milestone-plan" id="inline-woods" data-area-lock>\s*<summary>/);
assert.match(tracker.html, /class="lock-path"><strong title="Petalburg">Petalburg<\/strong>[\s\S]*?class="lock-path-via"[^>]*>[\s\S]*?Woods<\/span>[\s\S]*?<strong class="lock-path-name" title="Rustboro">Rustboro<\/strong>/);
assert.match(tracker.html, /class="lock-waypoint">Woods<\/span><ol class="trainer-route">/);
assert.doesNotMatch(tracker.html, /Old lock title|Old lock notes|From Petalburg/);
assert.match(tracker.html, /class="inline-plan"/);
assert.doesNotMatch(tracker.html, />Hide plan<|>Plan</);
assert.ok(tracker.html.indexOf("Lyle") < tracker.html.indexOf("Aqua Grunt"));
assert.ok(tracker.html.indexOf("Aqua Grunt") < tracker.html.indexOf("James"));
assert.match(tracker.html, /<summary>1 optional trainer<\/summary>/);
assert.match(tracker.html, /<summary>2 optional trainers<\/summary>/);
assert.match(tracker.html, /<details id="trainer-woods-1">\s*<summary class="trainer-name">[\s\S]*?<strong>Aqua Grunt<\/strong>.*<\/summary>\s*<dl class="battle-bag">.*\/items\/x-sp-atk\.png[^>]*>X Sp\. Atk ×1/);
assert.match(tracker.html, /<strong>Poochyena<\/strong><span>Lv 9<\/span><span class="type" data-type="dark">Dark<\/span><span class="item-label">.*\/items\/oran-berry\.png/);
assert.match(tracker.html, /<strong>Howl<\/strong>/);
assert.match(tracker.html, /<strong>Sand Attack<\/strong>/);
assert.match(tracker.html, /src="\/category-status\.png" alt="Status"[^>]*><\/span><span>Power <b>—/);
assert.match(tracker.html, /trainer-sprite.+aqua-grunt\.png/);
assert.match(tracker.html, /class="trainer-portrait"[^>]*><span class="trainer-portrait-fallback">.*?<\/span><\/span><span>\s*<strong>Lyle<\/strong>/);
tracker.event("mode", "planner");
assert.match(tracker.html, /<dl class="run-stats"/);
assert.match(tracker.html, /id="plan-roxanne"[\s\S]*?class="badge-icon pending" role="img" aria-label="Stone Badge, Pending"/);
assert.match(tracker.html, /id="plan-woods"[\s\S]*?class="lock-path"/);
assert.match(tracker.html, /id="plan-roxanne-lock" data-area-lock>\s*<summary>.*<strong>Rustboro Gym<\/strong><small>Area Lock · 0 required trainers · Lv 10<\/small>/);
assert.match(tracker.html, /id="plan-museum" data-area-lock>\s*<summary>.*Oceanic Museum.*<small>Area Lock<\/small>/);
assert.match(tracker.html, /class="battle-bag"><dt>Bag items<\/dt><dd>.*\/items\/potion\.png[^>]*>Potion ×2/);
assert.ok(tracker.html.indexOf('id="plan-woods"') < tracker.html.indexOf('id="plan-roxanne"'));
assert.match(tracker.html, /item-sprite.+oran-berry\.png/);
assert.match(tracker.html, /Rock Tomb/);
assert.match(tracker.html, /src="\/category-physical\.png" alt="Physical"[^>]*><\/span><span>Power <b>50/);

tracker.event("mode", "tracker");
const currentHtml = tracker.html;
tracker.event("edit_encounter", "starter", {species: "Mud", method: "starter", state: "alive", version: "1"});
const pokemon = {species: "Mudkip", nickname: "Reef"};
tracker.event("edit_encounter", "starter", {...pokemon, method: "starter", state: "alive", version: "2", advance: "true"});
run.revision = 1;
run.encounters.starter = {status: "caught", caught: {original: {species: "Mud", nickname: ""}, method: "starter"}};
summary.captured = summary.living = 1;
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "edit_encounter", revision: 0, id: "starter", method: "starter", state: "alive", pokemon: {species: "Mud", nickname: ""},
});
assert.equal(tracker.encounter.version, "1");
assert.equal(tracker.html, currentHtml);
run.revision = 2;
run.encounters.starter.caught.original = pokemon;
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "edit_encounter", revision: 1, id: "starter", method: "starter", state: "alive", pokemon,
});
assert.equal(tracker.encounter.version, "2");
assert.equal(tracker.encounter.fields.species, "Mudkip");
assert.match(tracker.encounter.icon, /local-sprite/);
assert.match(tracker.encounter.actions, /data-encounter-state="fainted"[^\n]*>Faint<\/button>/);
assert.equal(tracker.focus, "encounter-route-101");
tracker.event("picker_filter", "route-101", {query: "swamp"});
assert.match(tracker.choices.html, /picker-option is-duplicate[\s\S]*?Swampert<small class="picker-duplicate">Duplicate<\/small>/);
tracker.event("picker_filter", "starter", {query: "mud"});
assert.doesNotMatch(tracker.choices.html, /<small class="picker-duplicate">Duplicate<\/small>/);
tracker.event("picker_close", "starter");
tracker.event("mode", "box");
assert.equal(tracker.url, "/?run=1#box");
assert.match(tracker.html, /<dl class="run-stats"[\s\S]*?<dt>Caught<\/dt><dd>1<\/dd>/);
assert.match(tracker.html, /Living Pokémon/);
assert.match(tracker.html, /<ol class="box-grid">/);
assert.match(tracker.html, /class="local-sprite" style="--sprite-x: 234px;/);
assert.match(tracker.html, /Reef \(Mudkip\)/);
assert.match(tracker.html, /data-command="edit_box" data-value="starter">Edit<\/button>/);
assert.doesNotMatch(tracker.html, /data-command="(?:death|trade|evolve)"/);

tracker.event("edit_box", "starter");
assert.equal(tracker.url, "/?run=1");
assert.equal(tracker.focus, "encounter-starter");
assert.match(tracker.html, /value="Mudkip"/);
tracker.event("edit_encounter", "starter", {species: "", method: "starter", state: "open", version: "3"});
run.revision = 3;
delete run.encounters.starter;
summary.captured = summary.living = 0;
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "edit_encounter", revision: 2, id: "starter", method: "starter", state: "open", pokemon: null,
});
assert.equal(tracker.encounter.fields.species, "");
assert.equal(tracker.encounter.fields.state, "open");
tracker.event("record_win", "roxanne");
run.revision = 4;
run.defeated = ["roxanne"];
summary.badges = 1;
tracker.reply("/api/runs/1", {id: 1, run, summary}, {action: "defeat", id: "roxanne", revision: 3});
assert.match(tracker.html, /Undo win/);
assert.match(tracker.html, /class="badge-icon earned" role="img" aria-label="Stone Badge, Earned"/);
assert.match(tracker.html, /class="status finished">Defeated/);
tracker.event("reopen_battle", "roxanne");
run.revision = 5;
run.defeated = [];
summary.badges = 0;
tracker.reply("/api/runs/1", {id: 1, run, summary}, {action: "reopen_battle", id: "roxanne", revision: 4});
assert.doesNotMatch(tracker.html, /Undo win/);
assert.match(tracker.html, /class="badge-icon pending"/);

assert.doesNotMatch(tracker.html, /lock-status/);
assert.match(tracker.html, /class="status pending">Pending/);
tracker.event("lock_start", "woods");
run.revision = 6;
run.locks.woods = "active";
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "set_lock", id: "woods", status: "active", revision: 5,
});
assert.match(tracker.html, /class="status lock-status locked"><svg[^>]*class="control-icon lucide lucide-lock-keyhole"[^>]*>.*<\/svg>Locked/);
tracker.event("mode", "planner");
assert.match(tracker.html, /class="status lock-status locked".*<\/svg>Locked/);

tracker.event("mode", "tracker");
tracker.event("lock_clear", "woods");
run.revision = 7;
run.locks.woods = "cleared";
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "set_lock", id: "woods", status: "cleared", revision: 6,
});
assert.doesNotMatch(tracker.html, /lock-status locked/);
assert.match(tracker.html, /class="status lock-status unlocked"><svg[^>]*class="control-icon lucide lucide-lock-keyhole-open"[^>]*>.*<\/svg>Unlocked/);
tracker.event("mode", "planner");
assert.match(tracker.html, /class="status lock-status unlocked".*<\/svg>Unlocked/);

tracker.event("mode", "tracker");
tracker.event("edit_encounter", "route-101", {species: "", method: "wild", state: "missed", version: "4"});
run.revision = 8;
run.encounters["route-101"] = {status: "missed"};
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "edit_encounter", revision: 7, id: "route-101", method: "wild", state: "missed", pokemon: null,
});
assert.match(tracker.encounter.actions, /data-encounter-state="open"[^\n]*>Undo<\/button>/);

tracker.event("edit_encounter", "starter", {...pokemon, method: "starter", state: "fainted", version: "5"});
run.revision = 9;
run.encounters.starter = {status: "dead", caught: {original: pokemon, method: "starter"}, cause: "", sequence: 9};
summary.captured = summary.death_count = 1;
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "edit_encounter", revision: 8, id: "starter", method: "starter", state: "fainted", pokemon,
});
assert.equal(tracker.encounter.fields.state, "fainted");
assert.match(tracker.encounter.actions, /data-encounter-state="alive"[^\n]*>Undo faint<\/button>/);
tracker.event("mode", "box");
assert.match(tracker.html, /<li class="box-card is-fainted">/);

tracker.event("mode", "tracker");
tracker.event("toggle_view_option", "area_locks");
run.revision = 10;
run.view_options.show_area_locks = false;
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "toggle_view_option", option: "area_locks", revision: 9,
});
assert.match(tracker.html, /aria-pressed="false"><span>Show area locks<\/span><span class="setting-state">Off<\/span>/);
assert.doesNotMatch(tracker.html, /id="inline-woods"/);
assert.match(tracker.html, /id="milestone-aqua-grunt"/);
assert.doesNotMatch(tracker.html, /data-command="record_win" data-value="aqua-grunt"/);
tracker.event("toggle_view_option", "team_caps");
run.revision = 11;
run.view_options.show_team_caps = true;
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "toggle_view_option", option: "team_caps", revision: 10,
});
assert.match(tracker.html, /Team Size Limit 1/);
tracker.event("mode", "planner");
assert.match(tracker.html, /Team Size Limit 1/);
assert.doesNotMatch(tracker.html, /id="plan-woods"/);
tracker.event("toggle_view_option", "area_locks");
run.revision = 12;
run.view_options.show_area_locks = true;
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "toggle_view_option", option: "area_locks", revision: 11,
});
assert.match(tracker.html, /id="plan-woods"/);
assert.match(tracker.html, /lock-status unlocked/);
assert.doesNotMatch(tracker.html, /id="plan-aqua-grunt"/);
tracker.event("toggle_view_option", "trainer_teams");
run.revision = 13;
run.view_options.show_trainer_teams = true;
tracker.reply("/api/runs/1", {id: 1, run, summary}, {
  action: "toggle_view_option", option: "trainer_teams", revision: 12,
});
assert.match(tracker.html, /aria-pressed="true"><span>Show trainer teams<\/span><span class="setting-state"><span aria-hidden="true">✓<\/span> On<\/span>/);
assert.match(tracker.html, /id="trainer-woods-1">[\s\S]*?trainer-team-preview[^>]*>[\s\S]*?local-sprite[^<]*<\/span>[\s\S]*?Required<\/span>/);
const forcedWildPreview = /<strong>Wild Poochyena<\/strong><\/span><span class="trainer-summary-end"><span class="roster-preview trainer-team-preview"[^>]*>.*local-sprite.*>Forced wild<\/span>.*<\/summary>/;
assert.match(tracker.html, forcedWildPreview);
tracker.event("mode", "tracker");
assert.match(tracker.html, forcedWildPreview);

const unova = boot("/");
const white = {id: "white", name: "Pokémon White", region: "Unova", generation: 5, starter_families: {
  Snivy: ["Servine", "Serperior"], Tepig: ["Pignite", "Emboar"], Oshawott: ["Dewott", "Samurott"],
}, stages: [{name: "Trio Badge", entries: [
  {type: "encounter", id: "starter", name: "Starter", area: "Nuvema Town", starter: true,
    suggestions: ["Snivy", "Tepig", "Oshawott"]},
  {type: "battle", id: "striaton-gym", name: "Striaton Gym", kind: "gym", location: "Striaton City",
    specialty: "", team: [{species: "Pansear", level: 14}],
    starter_teams: {Oshawott: {name: "Cilan", specialty: "Grass", team: [{species: "Pansage", level: 14, ability: "Gluttony"}]}}},
  {type: "area_lock", id: "striaton-dreamyard", start: "Striaton City Pokémon Center", end: "Striaton City Pokémon Center",
    steps: [
      {name: "Dreamyard entrance"},
      {name: "Dreamyard ruins", trainers: [{name: "Team Plasma Grunt", location: "Dreamyard",
        required: true, team: [{species: "Patrat", level: 10}]}]},
    ]},
  {type: "area_lock", id: "nimbasa-to-driftveil", start: "Nimbasa City Pokémon Center", end: "Driftveil City Pokémon Center",
    steps: [
      {name: "Route 5", forced_heal: "Cheren heals your party before the tag battle.",
        trainers: [{name: "Cheren", location: "Route 5", required: true, sprite: "/trainer-portraits.png#78", team: [{species: "Liepard", level: 24, ability: "Limber"}]}]},
      {name: "Route 5", trainers: [{name: "Sarah & Billy", location: "Route 5", required: true,
        team: [{species: "Herdier", level: 26, ability: "Sand Rush"}]}]},
    ]},
]}]};
const whiteRun = {...run, game_id: "white", encounters: {}, defeated: [],
  locks: {"striaton-dreamyard": "waiting_for_story"}, revision: 0};
const whiteSummary = {...summary, level_cap: 14, cap_source: "Striaton Gym", next_battle: "striaton-gym"};
unova.reply("/api/runs", [{id: 1, game_id: whiteRun.game_id}]);
unova.reply("/api/games", [{id: white.id, name: white.name}]);
unova.reply("/api/runs/1", {id: 1, run: whiteRun, summary: whiteSummary});
unova.reply("/api/games/white", white);
assert.match(unova.html, /class="trainer-portrait trainer-portrait-local"[^>]*background-size: 960px auto; background-position: -240px -120px[^>]*><\/span><span>\s*<strong>Cheren<\/strong>/);
assert.match(unova.html, /<summary>Credits<\/summary><p>Showdown trainer sprites: [^<]*Beliot419[^<]*kyledove/);
assert.match(unova.html, /This project would not be possible without the great work on <a href="https:\/\/github\.com\/smogon\/pokemon-showdown"[^>]*>Pokémon Showdown<\/a>\./);
assert.match(unova.html, /class="footer-github" href="https:\/\/github\.com\/mattthenub\/waypoint"/);
assert.doesNotMatch(unova.html, /source\.tar\.gz/);
assert.doesNotMatch(unova.html, /nuzlocke\.app/);
assert.match(unova.html, /Record your starter to see its matchup/);
assert.doesNotMatch(unova.html, /Wait for story|Waiting for story|Story ready/);
assert.match(unova.html, /class="status pending">Pending<\/span><span class="entry-actions"><button[^>]*data-command="lock_start" data-value="striaton-dreamyard">Start<\/button>/);
assert.match(unova.html, /class="lock-waypoint">Dreamyard entrance<\/span><\/li>/);
assert.equal([...unova.html.matchAll(/class="lock-waypoint">Route 5<\/span>/g)].length, 1);
assert.doesNotMatch(unova.html, /Cheren heals your party/);
assert.match(unova.html, /id="inline-nimbasa-to-driftveil"[^>]*>\s*<summary>.*?<small>Area Lock · 2 required trainers · Lv 24–26<\/small>/);
assert.doesNotMatch(unova.html.match(/id="inline-nimbasa-to-driftveil"[^>]*>\s*<summary>.*?<\/summary>/)[0], /Forced heal/);
assert.match(unova.html, /<strong>Cheren<\/strong>[\s\S]*?Ability · Limber[\s\S]*?<li class="route-heal"><span class="heal-icon"><svg[^>]*class="control-icon lucide lucide-plus"[^>]*>.*?<\/svg><\/span><span>Forced heal<\/span><\/li>[\s\S]*?<strong>Sarah &amp; Billy<\/strong>/);
unova.event("edit_encounter", "starter", {species: "Oshawott", method: "starter", state: "alive", version: "1"});
whiteRun.revision = 1;
const otter = {species: "Oshawott", nickname: ""};
whiteRun.encounters.starter = {status: "caught", caught: {original: otter, method: "starter"}};
whiteSummary.cap_source = "Cilan";
unova.reply("/api/runs/1", {id: 1, run: whiteRun, summary: whiteSummary}, {
  action: "edit_encounter", revision: 0, id: "starter", method: "starter", state: "alive", pokemon: otter,
});
assert.equal(unova.encounter.milestones[0][0], "striaton-gym");
assert.match(unova.encounter.milestones[0][1], /<strong>Cilan<\/strong>/);
assert.match(unova.encounter.milestones[0][1], /<strong>Pansage<\/strong>/);
assert.match(unova.encounter.milestones[0][1], /Ability · Gluttony/);
assert.doesNotMatch(unova.encounter.milestones[0][1], /calc\.pokemonshowdown\.com/);
unova.event("mode", "planner");
assert.match(unova.html, /<strong>Cilan<\/strong>/);
assert.doesNotMatch(unova.html, /Pansear/);
unova.event("mode", "tracker");
unova.event("lock_start", "striaton-dreamyard");
whiteRun.revision = 2;
whiteRun.locks = {"striaton-dreamyard": "active"};
unova.reply("/api/runs/1", {id: 1, run: whiteRun, summary: whiteSummary}, {
  action: "set_lock", revision: 1, id: "striaton-dreamyard", status: "active",
});
assert.match(unova.html, /class="status lock-status locked"/);
unova.event("jump_next");
assert.equal(unova.focus, "inline-striaton-dreamyard");
unova.event("mode", "planner");
unova.event("jump_next");
assert.equal(unova.focus, "plan-striaton-dreamyard");
unova.event("mode", "tracker");
unova.event("submit_new", "", {game_id: "white", show_area_locks: "on", show_optional_areas: "on", show_trainer_teams: "on"});
unova.reply("/api/runs", {id: 2, run: {...whiteRun, revision: 0, encounters: {}, defeated: [], locks: {}}, summary: whiteSummary}, {
  game_id: "white", view_options: {show_area_locks: true, show_optional_areas: true, show_team_caps: false, show_trainer_teams: true},
});
unova.event("mode", "tracker");
assert.match(unova.html, /data-value="1" aria-current="false">Pokémon White · Run 1<\/button>/);
assert.match(unova.html, /data-value="2" aria-current="true">Pokémon White · Run 2<\/button>/);
unova.event("delete_run");
assert.match(unova.modal, /Permanently delete Pokémon White · Run 2/);
assert.match(unova.modal, /data-command="close" autofocus/);
unova.event("close");
assert.equal(unova.modal, "");
unova.event("delete_run");
unova.event("submit_delete_run", "2", {revision: "0"});
unova.reply("/api/runs/2/delete", [{id: 1, game_id: "white"}], {revision: 0});
unova.reply("/api/runs/1", {id: 1, run: whiteRun, summary: whiteSummary});
assert.equal(unova.url, "/?run=1");
assert.doesNotMatch(unova.html, /Run 2/);
unova.event("delete_run");
unova.event("submit_delete_run", "1", {revision: "2"});
unova.reply("/api/runs/1/delete", [], {revision: 2});
assert.equal(unova.url, "/");
assert.match(unova.html, /No runs yet\./);
unova.event("new");
assert.match(unova.modal, /<select name="game_id"/);
unova.event("submit_new", "", {game_id: "white", show_area_locks: "on"});
unova.reply("/api/runs", {id: 3, run: {...whiteRun, revision: 0, encounters: {}, defeated: [], locks: {}}, summary: whiteSummary}, {
  game_id: "white", view_options: {show_area_locks: true, show_optional_areas: false, show_team_caps: false, show_trainer_teams: false},
});
assert.match(unova.html, /data-value="3" aria-current="true">Pokémon White<\/button>/);

const evolutionTracker = boot("/");
const evolutionGame = {
  ...game,
  pokedex: {
    ...game.pokedex,
    Marshtomp: {id: 259, types: ["Water", "Ground"], icon: [254, 138, 20, 18]},
    Wurmple: {id: 265, types: ["Bug"], icon: [5, 5, 20, 18]},
    Silcoon: {id: 266, types: ["Bug"], icon: [25, 5, 20, 18]},
    Cascoon: {id: 268, types: ["Bug"], icon: [45, 5, 20, 18]},
  },
  evolutions: {Mudkip: ["Marshtomp"], Marshtomp: ["Swampert"], Wurmple: ["Silcoon", "Cascoon"]},
};
const evolutionRun = {...run, revision: 2, encounters: {
  starter: {status: "caught", caught: {original: {species: "Mudkip", nickname: "Marsh"}, method: "starter"}},
  "route-101": {status: "caught", caught: {original: {species: "Wurmple", nickname: "Fern"}, method: "hatched"}},
}};
evolutionTracker.reply("/api/runs", [{id: 1, game_id: run.game_id}]);
evolutionTracker.reply("/api/games", [{id: game.id, name: game.name}]);
evolutionTracker.reply("/api/runs/1", {id: 1, run: evolutionRun, summary});
evolutionTracker.reply("/api/games/emerald", evolutionGame);
assert.match(evolutionTracker.html, /<option value="hatched" selected>Hatched<\/option>/);
assert.match(evolutionTracker.html, /data-command="evolve" data-value="starter">Evolve/);
evolutionTracker.event("evolve", "starter");
evolutionTracker.event("evolve", "starter");
evolutionRun.encounters.starter.caught.evolutions = [{species: "Marshtomp", nickname: "Marsh"}];
evolutionRun.revision++;
evolutionTracker.reply("/api/runs/1", {id: 1, run: evolutionRun, summary}, {
  action: "evolve", id: "starter", species: "Marshtomp", revision: 2,
});
assert.match(evolutionTracker.html, /value="Marshtomp"/);
assert.match(evolutionTracker.html, /data-command="undo_evolution" data-value="starter"/);
evolutionTracker.event("mode", "box");
assert.match(evolutionTracker.html, /Hatched/);
assert.match(evolutionTracker.html, /Marsh \(Marshtomp\)/);
evolutionTracker.event("evolve", "route-101");
assert.match(evolutionTracker.modal, /Evolve Fern \(Wurmple\)/);
assert.match(evolutionTracker.modal, /<button type="submit" name="species" value="Silcoon"[\s\S]*?pokemon-sprite/);
assert.match(evolutionTracker.modal, /<button type="submit" name="species" value="Cascoon"[\s\S]*?pokemon-sprite/);
evolutionTracker.event("submit_evolution", "route-101", {species: "Cascoon"});
evolutionRun.encounters["route-101"].caught.evolutions = [{species: "Cascoon", nickname: "Fern"}];
evolutionRun.revision++;
evolutionTracker.reply("/api/runs/1", {id: 1, run: evolutionRun, summary}, {
  action: "evolve", id: "route-101", species: "Cascoon", revision: 3,
});
assert.match(evolutionTracker.html, /Fern \(Cascoon\)/);
assert.equal(evolutionTracker.modal, "");
evolutionTracker.event("undo_evolution", "route-101");
delete evolutionRun.encounters["route-101"].caught.evolutions;
evolutionRun.revision++;
evolutionTracker.reply("/api/runs/1", {id: 1, run: evolutionRun, summary}, {
  action: "undo_evolution", id: "route-101", revision: 4,
});
assert.match(evolutionTracker.html, /Fern \(Wurmple\)/);


function emeraldBattery(species = 258, nickname = "MOSS", badgeBits = 1, metLevel = 5, originalTrainer = 0x3497) {
  const save = new Uint8Array(0x20000);
  const mon = new Uint8Array(100), view = new DataView(mon.buffer);
  view.setUint32(4, originalTrainer, true);
  mon.fill(0xff, 8, 18);
  [...nickname].forEach((ch, i) => { mon[8 + i] = ch.charCodeAt(0) - 65 + 0xbb; });
  mon[0x13] = 2;
  const payload = new Uint8Array(48), pv = new DataView(payload.buffer);
  pv.setUint16(0, species, true); pv.setUint32(4, 2035, true);
  payload[37] = 16;
  pv.setUint16(38, metLevel, true);
  let sum = 0;
  for (let i = 0; i < 48; i += 2) sum = (sum + pv.getUint16(i, true)) & 0xffff;
  view.setUint16(28, sum, true);
  for (let i = 0; i < 48; i += 4) pv.setUint32(i, pv.getUint32(i, true) ^ originalTrainer, true);
  mon.set(payload, 32); mon[84] = 15;
  [30, 42, 21, 19, 24, 30, 29].forEach((n, i) => view.setUint16(86 + i * 2, n, true));
  const sizes = [0xf2c, 0xf80, 0xf80, 0xf80, 0xf08, 0xf80, 0xf80, 0xf80, 0xf80, 0xf80, 0xf80, 0xf80, 0xf80, 0x7d0];
  sizes.forEach((size, id) => {
    const sector = save.subarray(id * 0x1000, (id + 1) * 0x1000), sv = new DataView(sector.buffer, sector.byteOffset);
    if (id === 0) sv.setUint32(0x0a, 0x3497, true);
    if (id === 1) { sv.setUint32(0x234, 1, true); sector.set(mon, 0x238); }
    if (id === 2) for (let i = 0; i < 8; i++) if (badgeBits & (1 << i)) {
      const flag = 0x867 + i;
      sector[0x1270 + Math.floor(flag / 8) - 0xf80] |= 1 << (flag % 8);
    }
    let sum = 0;
    for (let i = 0; i < size; i += 4) sum = (sum + sv.getUint32(i, true)) >>> 0;
    sv.setUint16(0xff4, id, true); sv.setUint16(0xff6, (sum + (sum >>> 16)) & 0xffff, true);
    sv.setUint32(0xff8, 0x08012025, true); sv.setUint32(0xffc, 1, true);
  });
  return save;
}

const saveTracker = boot("/");
const saveGame = {...evolutionGame, calc: {...game.calc, species: {...game.calc.species,
  Marshtomp: {...game.calc.species.Mudkip, id: 259},
}}};
let saveRun = {...run, revision: 0, encounters: {"route-101": {status: "missed"}}, defeated: [], locks: {}, save_import: null};
saveTracker.reply("/api/runs", [{id: 1, game_id: "emerald"}]);
saveTracker.reply("/api/games", [{id: "emerald", name: "Pokémon Emerald"}]);
saveTracker.reply("/api/runs/1", {id: 1, run: saveRun, summary});
saveTracker.reply("/api/games/emerald", saveGame);
saveTracker.event("save_review_open");
assert.match(saveTracker.modal, /Choose save/);
saveTracker.importSave(new Uint8Array(10));
assert.equal(saveTracker.calcOutput.error, 1);
assert.match(saveTracker.calcOutput.html, /Choose a battery save/);
assert.match(saveTracker.modal, /Choose save/);
const emeraldWithFooter = new Uint8Array(0x20010);
emeraldWithFooter.set(emeraldBattery(258, "MOSS", 1, 0));
saveTracker.importSave(emeraldWithFooter);
assert.match(saveTracker.modal, /Route 101 · Hatched/);
assert.match(saveTracker.modal, /<option value="route-101" selected>Replace missed · Route 101<\/option>/);
assert.doesNotMatch(saveTracker.modal, /New catch · Starter/);
saveTracker.event("close");
saveTracker.importSave(emeraldBattery());
assert.match(saveTracker.modal, /Review save changes/);
assert.match(saveTracker.modal, /MOSS \(Mudkip\)/);
assert.match(saveTracker.modal, /New catch · Starter/);
assert.doesNotMatch(saveTracker.modal, /<option value="route-101"/);
assert.match(saveTracker.modal, /Badge earned/);
assert.equal(saveTracker.nextRequest(), undefined);
saveTracker.event("close");
assert.equal(saveTracker.nextRequest(), undefined);
saveTracker.importSave(emeraldBattery());
saveTracker.event("submit_save_import", "", {"save:capture:00000000-00003497": "on", "entry:capture:00000000-00003497": "starter", "save:badge:roxanne": "on"});
let saveBody = saveTracker.nextRequest().body;
assert.equal(saveBody.action, "review_save"); assert.equal(saveBody.sync_tracker, true);
let saveReply = saveTracker.reduce(saveGame, saveRun, saveBody);
saveRun = saveReply.run;
saveTracker.reply("/api/runs/1", saveReply, saveBody);
assert.match(saveTracker.html, /Stop save sync/);
assert.doesNotMatch(saveTracker.html, /data-command="resume_save_sync"/);
assert.equal(saveTracker.modal, "");
saveTracker.event("mode", "dex");
saveTracker.event("dex_species", "Mudkip");
assert.match(saveTracker.html, /class="dex-current-fields"[\s\S]*<dt>Ability<\/dt>[\s\S]*<dt>Held item<\/dt>[\s\S]*<dt>Nature<\/dt>/);
assert.match(saveTracker.html, /class="dex-current-stats"[\s\S]*<dt>HP<\/dt>[\s\S]*<small>IV \d+ · EV \d+<\/small>/);
saveTracker.event("mode", "tracker");
saveTracker.importSave(emeraldBattery());
assert.equal(saveTracker.modal, "");
saveBody = saveTracker.nextRequest().body;
assert.equal(saveBody.action, "review_save");
assert.deepEqual(saveBody.choices, []);
saveReply = saveTracker.reduce(saveGame, saveRun, saveBody);
saveRun = saveReply.run;
saveTracker.reply("/api/runs/1", saveReply, saveBody);
saveTracker.importSave(emeraldBattery(259, "MOSS"));
assert.match(saveTracker.modal, /Mudkip → Marshtomp/);
saveTracker.event("submit_save_import", "", {"save:species:00000000-00003497": "on"});
saveBody = saveTracker.nextRequest().body;
saveReply = saveTracker.reduce(saveGame, saveRun, saveBody);
saveRun = saveReply.run;
saveTracker.reply("/api/runs/1", saveReply, saveBody);
assert.equal(saveRun.encounters.starter.caught.evolutions[0].species, "Marshtomp");
// Deaths remain deaths even when the source save has healed the Pokémon.
const deathAction = {action: "death", id: "starter", cause: "Trainer"};
saveReply = saveTracker.reduce(saveGame, saveRun, deathAction);
saveRun = saveReply.run;
saveTracker.event("submit_death", "starter", {cause: "Trainer"});
saveTracker.reply("/api/runs/1", saveReply, saveTracker.nextRequest().body);
saveTracker.event("calc");
assert.match(saveTracker.modal, /class="calc-combatant is-fainted"/);
assert.match(saveTracker.modal, /Fainted/);
saveTracker.event("picker_filter", "calc:player", {query: ""});
assert.match(saveTracker.choices.html, /Fainted Pokémon[\s\S]*class="picker-option is-fainted"/);

const protectedRun = saveTracker.reduce(saveGame, saveRun, {
  action: "edit_encounter", id: "starter", pokemon: {species: "Marshtomp", nickname: "Manual"},
  method: "starter", state: "alive",
}).run;
const protectedTracker = boot("/");
protectedTracker.reply("/api/runs", [{id: 1, game_id: "emerald"}]);
protectedTracker.reply("/api/games", [{id: "emerald", name: "Pokémon Emerald"}]);
protectedTracker.reply("/api/runs/1", {id: 1, run: protectedRun, summary});
protectedTracker.reply("/api/games/emerald", saveGame);
assert.match(protectedTracker.html, /class="sync-control-slot"><button[^>]*data-command="resume_save_sync" data-value="starter"/);
protectedTracker.event("resume_save_sync", "starter");
const resumeBody = protectedTracker.nextRequest().body;
assert.equal(resumeBody.action, "resume_save_sync");
const resumedReply = protectedTracker.reduce(saveGame, protectedRun, resumeBody);
protectedTracker.reply("/api/runs/1", resumedReply, resumeBody);
assert.doesNotMatch(protectedTracker.html, /data-command="resume_save_sync"/);
protectedTracker.importSave(emeraldBattery(258, "TRADE", 1, 5, 0x12345678));
assert.match(protectedTracker.modal, /Different OT/);
assert.match(protectedTracker.modal, /<option value="trade:starter">Trade for Manual \(Marshtomp\) · Starter<\/option>/);
protectedTracker.event("submit_save_import", "", {"save:capture:00000000-12345678": "on", "entry:capture:00000000-12345678": "trade:starter"});
const tradeBody = protectedTracker.nextRequest().body;
const tradeReply = protectedTracker.reduce(saveGame, resumedReply.run, tradeBody);
assert.equal(tradeReply.run.encounters.starter.caught.original.species, "Mudkip");
assert.equal(tradeReply.run.encounters.starter.caught.trades[0].nickname, "TRADE");
assert.equal(tradeReply.run.save_import.tracked["00000000-12345678"].entry, "starter");
protectedTracker.reply("/api/runs/1", tradeReply, tradeBody);

// Elite Four battles stay in the normal battle sequence, with the challenge
// control on the first battle instead of an area lock.
const leagueTracker = boot("/");
const leagueGame = {...game, stages: [{name: "Pokémon League", entries: [
  {type: "battle", id: "will", name: "Will", location: "Indigo Plateau", kind: "elite_four", specialty: "Psychic", team: [{species: "Mudkip", level: 40}]},
  {type: "battle", id: "lance", name: "Lance", location: "Indigo Plateau", kind: "champion", specialty: "Dragon", team: [{species: "Nosepass", level: 50}]},
]}]};
const leagueRun = {...run, revision: 0, encounters: {}, defeated: [], locks: {}, league_started: false, view_options: {show_area_locks: true}};
leagueTracker.reply("/api/runs", [{id: 1, game_id: "emerald"}]);
leagueTracker.reply("/api/games", [{id: "emerald", name: "Pokémon Emerald"}]);
leagueTracker.reply("/api/runs/1", {id: 1, run: leagueRun, summary});
leagueTracker.reply("/api/games/emerald", leagueGame);
assert.match(leagueTracker.html, /id="milestone-will"/);
assert.match(leagueTracker.html, /id="milestone-lance"/);
assert.equal((leagueTracker.html.match(/Challenge Elite Four/g) ?? []).length, 1);

const artistTracker = boot("/");
const artistGame = {...game, stages: [{name: "Battle", entries: [
  {type: "battle", id: "acerola", name: "Acerola", location: "Test location", kind: "story", specialty: "Ghost",
    sprite: "/trainer-portraits.png#176", team: [{species: "Mudkip", level: 5}]},
]}]};
const artistRun = {...leagueRun, game_id: artistGame.id};
artistTracker.reply("/api/runs", [{id: 1, game_id: artistGame.id}]);
artistTracker.reply("/api/games", [{id: artistGame.id, name: artistGame.name}]);
artistTracker.reply("/api/runs/1", {id: 1, run: artistRun, summary});
artistTracker.reply(`/api/games/${artistGame.id}`, artistGame);
const creditedHeading = /data-source-sprite="acerola\.png"><\/span><span><strong>Acerola<\/strong>.*<small class="sprite-credit">Sprite by Beliot419<\/small><\/span><\/span>/;
assert.match(artistTracker.html, creditedHeading);
artistTracker.event("mode", "planner");
assert.match(artistTracker.html, creditedHeading);

const ultraTracker = boot("/?run=1#planner");
const ultraGame = {...game, id: "ultra-moon", name: "Pokémon Ultra Moon", generation: 7,
  calc: {...game.calc, species: {...game.calc.species,
    Poochyena: {id: 261, stats: [35, 55, 35, 30, 30, 35], growth: "medium_fast", abilities: ["Run Away"]},
  }},
  stages: [{name: "Trial", entries: [
    {type: "area_lock", id: "trial", location: "Woods", steps: [
      {name: "Entrance"},
      {name: "Woods", forced_wild: [{name: "Wild Poochyena", team: [
        {species: "Poochyena", level: 10, moves: ["Tackle"], aura: {defense: 2}},
        {species: "Mudkip", level: 10, moves: ["Tackle"]},
      ]}]},
    ]},
    {type: "battle", id: "practice", name: "Practice battle", location: "Woods", kind: "participation",
      specialty: "", team: [{species: "Mudkip", level: 10, moves: ["Tackle"]}]},
  ]}],
};
const ultraRun = {...run, game_id: ultraGame.id};
ultraTracker.reply("/api/runs", [{id: 1, game_id: ultraGame.id}]);
ultraTracker.reply("/api/games", [{id: ultraGame.id, name: ultraGame.name}]);
ultraTracker.reply("/api/runs/1", {id: 1, run: ultraRun, summary});
ultraTracker.reply(`/api/games/${ultraGame.id}`, ultraGame);
assert.match(ultraTracker.html, /Woods · Story battle/);
assert.doesNotMatch(ultraTracker.html, /Story event/);
ultraTracker.event("mode", "tracker");
assert.match(ultraTracker.html, /data-command="record_win" data-value="practice"[^>]*>Complete/);
const wildCalc = ultraTracker.html.match(/data-command="calc" data-value="([^"]+:wild:[^"]+)"/)?.[1];
assert.ok(wildCalc);
assert.ok(ultraTracker.html.includes("Wild Poochyena</strong><small>Aura · Defense +2</small>"));
function enemyDefense(html) {
  const options = html.split('name="enemy_stage2"')[1]?.split("</select>")[0];
  return Number(options?.match(/<option value="([^"]+)" selected>/)?.[1]);
}
ultraTracker.event("calc", wildCalc);
assert.match(ultraTracker.modal, /Wild Poochyena/);
assert.match(ultraTracker.modal, /name="enemy_move0"[^>]*value="Tackle"/);
assert.equal(enemyDefense(ultraTracker.modal), 2);
assert.match(ultraTracker.modal, /name="terrain"/);
assert.match(ultraTracker.modal, /name="enemy_aurora_veil"/);
assert.match(ultraTracker.modal, /name="enemy_z_move0"/);
ultraTracker.event("calc_update", "enemy", {player: "dex:Mudkip", enemy: "team:1"});
assert.equal(enemyDefense(ultraTracker.modal), 0);
ultraTracker.event("calc_update", "enemy", {player: "dex:Mudkip", enemy: "team:0"});
assert.equal(enemyDefense(ultraTracker.modal), 2);

function showdownMon(species, ability, type, stats) {
  return {
    set: {species, ability, item: "", level: 50, ivs: Array(6).fill(31), evs: Array(6).fill(0),
      stats, types: [type], current_hp: stats[0], friendship: 255},
    baseStats: stats, nature: "Hardy", stages: Array(6).fill(0), options: {},
  };
}
const machamp = showdownMon("Machamp", "No Guard", "Fighting", [160, 120, 100, 89, 100, 120]);
const kangaskhan = showdownMon("Mega Kangaskhan", "Parental Bond", "Normal", [180, 170, 120, 120, 120, 120]);
const hitmontop = showdownMon("Hitmontop", "Technician", "Fighting", [180, 170, 120, 120, 120, 120]);
for (const [generation, power] of [[3, 35], [4, 35], [5, 50]]) {
  const result = showdownDamage({generation, field: {}, slot: {name: "Tackle"},
    attacker: machamp, defender: hitmontop});
  assert.equal(result.power, power);
  assert.ok(result.low > 0 && result.high >= result.low);
  assert.match(result.description, /Tackle vs\./);
}
const bondedReturn = showdownDamage({generation: 7, field: {}, slot: {name: "Return"}, attacker: kangaskhan, defender: machamp});
assert.deepEqual([bondedReturn.low, bondedReturn.high], [123, 145]);
assert.equal(bondedReturn.rolls.length, 2);
assert.ok(bondedReturn.rolls[0][0] > bondedReturn.rolls[1].at(-1));
const tripleKick = showdownDamage({generation: 7, field: {}, slot: {name: "Triple Kick"}, attacker: hitmontop, defender: machamp});
assert.deepEqual([tripleKick.low, tripleKick.high], [89, 107]);
assert.deepEqual(tripleKick.rolls.map(rolls => rolls[0]), [16, 30, 43]);
const oneKick = showdownDamage({generation: 7, field: {}, slot: {name: "Triple Kick", hits: 1}, attacker: hitmontop, defender: machamp});
assert.deepEqual([oneKick.low, oneKick.high], [16, 19]);
const golem = showdownMon("Golem", "Sturdy", "Rock", [155, 140, 150, 75, 85, 65]);
golem.set.types.push("Ground");
const dragonite = showdownMon("Dragonite", "Multiscale", "Dragon", [166, 154, 115, 120, 120, 100]);
dragonite.set.types.push("Flying");
const rockBlast = showdownDamage({generation: 7, field: {}, slot: {name: "Rock Blast", hits: 5}, attacker: golem, defender: dragonite});
assert.deepEqual(rockBlast.rolls.map(rolls => rolls[0]), [18, 36, 36, 36, 36]);
