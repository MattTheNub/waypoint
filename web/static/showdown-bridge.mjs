import calc from "./showdown-calc.mjs";

const stats = ["hp", "atk", "def", "spa", "spd", "spe"];
const statTable = values => Object.fromEntries(stats.map((name, index) => [name, values[index]]));

function speciesName(name) {
  const specialForms = {
    Aegislash: "Aegislash-Shield",
    Minior: "Minior-Meteor",
    "Minior (Core)": "Minior",
    "Necrozma (Dawn)": "Necrozma-Dawn-Wings",
    "Necrozma (Dusk)": "Necrozma-Dusk-Mane",
    "Meowstic (Female)": "Meowstic-F",
    "Nidoran♀": "Nidoran-F",
    "Nidoran♂": "Nidoran-M",
  };
  if (Object.hasOwn(specialForms, name)) return specialForms[name];
  return name
    .replace(/^Alolan (.+)$/, "$1-Alola")
    .replace(/^Primal (.+)$/, "$1-Primal")
    .replace(/^Mega (.+?) ([XY])$/, "$1-Mega-$2")
    .replace(/^Mega (.+)$/, "$1-Mega")
    .replace(/ \(([^)]+)\)$/, "-$1");
}

function preserveStats(mon, rawStats, hp) {
  mon.rawStats = {...rawStats};
  mon.stats = {...rawStats};
  mon.originalCurHP = hp;
  const clone = mon.clone.bind(mon);
  mon.clone = () => preserveStats(clone(), mon.rawStats, mon.originalCurHP);
  return mon;
}

function pokemon(gen, input) {
  const {set, options, baseStats, nature, stages} = input;
  const name = speciesName(set.species);
  const species = gen.species.get(calc.toID(name));
  const ability = gen.abilities.get(calc.toID(set.ability))?.name || set.ability || "No Ability";
  const item = gen.items.get(calc.toID(set.item))?.name || set.item || undefined;
  const overrides = {
    baseStats: statTable(baseStats),
    types: set.types,
    weightkg: set.weight_hg == null ? species?.weightkg : set.weight_hg / 10,
  };
  const mon = new calc.Pokemon(gen, species?.name || name, {
    ...options, level: set.level, nature, ability, item, moves: input.moves,
    ivs: statTable(set.ivs), evs: statTable(set.evs), boosts: statTable(stages),
    curHP: set.current_hp, overrides,
  });
  // Keep trainer preset stats when the engine clones a combatant, including for a second hit.
  return preserveStats(mon, statTable(set.stats), set.current_hp);
}

export function showdownDamage(request) {
  const {generation, field, slot, spread, detailed = true} = request;
  const gen = calc.Generations.get(generation);
  const attacker = pokemon(gen, request.attacker);
  const defender = pokemon(gen, request.defender);
  let name = slot.name;
  if (calc.toID(name) === "hiddenpower" && !slot.z_move) {
    const type = calc.Stats.getHiddenPower(gen, attacker.ivs).type;
    name = `Hidden Power ${type}`;
  }
  const moveData = gen.moves.get(calc.toID(name));
  if (!moveData) return {error: "Move data unavailable"};
  const hits = Array.isArray(moveData.multihit) && slot.hits
    ? Math.min(moveData.multihit[1], Math.max(moveData.multihit[0], slot.hits))
    : slot.hits;
  const overrides = {};
  if (!spread && ["allAdjacent", "allAdjacentFoes"].includes(moveData.target)) overrides.target = "normal";
  if (slot.move_type) overrides.type = slot.move_type;
  if (slot.category) overrides.category = slot.category;
  if (slot.power != null && !slot.z_move) overrides.basePower = slot.power;
  if (slot.power == null && !slot.z_move) {
    if (moveData.id === "return") overrides.basePower = Math.max(1, Math.floor(request.attacker.set.friendship * 2 / 5));
    if (moveData.id === "frustration") overrides.basePower = Math.max(1, Math.floor((255 - request.attacker.set.friendship) * 2 / 5));
  }
  const move = new calc.Move(gen, name, {
    ability: attacker.ability, item: attacker.item, species: attacker.name,
    isCrit: slot.critical, useZ: slot.z_move, hits,
    timesUsed: slot.times_used ?? 1, timesUsedWithMetronome: slot.metronome || undefined,
    overrides,
  });
  if (slot.power != null && slot.z_move) {
    // Pin the power across the clone created by the engine.
    const clone = move.clone.bind(move);
    move.clone = () => {
      const copy = clone();
      copy.bp = slot.power;
      return copy;
    };
  }
  const result = calc.calculate(gen, attacker, defender, move, new calc.Field(field));
  const [low, high] = result.range();
  return {
    low, high, max_hp: result.defender.maxHP(), move: result.move.name,
    power: result.rawDesc.moveBP || result.move.bp || 0,
    rolls: detailed ? result.damage : 0,
    description: detailed ? result.fullDesc("%", false) : "",
    recovery: detailed ? result.recovery().text : "",
    recoil: detailed ? result.recoil().text : "",
  };
}

export function writeShowdownResult(memory, read, input, length, output, capacity) {
  let result;
  try {
    result = showdownDamage(JSON.parse(read(input, length)));
  } catch {
    result = {error: "Could not calculate this damage scenario"};
  }
  const data = new TextEncoder().encode(JSON.stringify(result));
  if (data.length > capacity) return data.length;
  new Uint8Array(memory.buffer, output, data.length).set(data);
  return data.length;
}
