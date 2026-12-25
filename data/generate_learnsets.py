"""Regenerate the compact, game-specific learnset catalogs from Pokémon Showdown.

Source: https://github.com/smogon/pokemon-showdown/tree/117316117a3180aaf8c5819c896fc8c5d83ad625/data
Pokémon Showdown is MIT licensed. The generated files retain the moves and
learning sources for each game's generation.
"""

from __future__ import annotations

import json
import re
import tomllib
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REVISION = "117316117a3180aaf8c5819c896fc8c5d83ad625"
BASE = f"https://raw.githubusercontent.com/smogon/pokemon-showdown/{REVISION}/data"
SCOTT_REVISION = "96107bb60fc031b699602483ce67fe201443af1d"
SCOTT_MOVES = f"https://raw.githubusercontent.com/Scotts-Thoughts/pokemon-data/{SCOTT_REVISION}/moves/moves.js"
VARIANTS = {
    "red": "gen1", "blue": "gen1", "yellow": "gen1",
    "gold": "gen2", "silver": "gen2", "crystal": "gen2",
    "ruby": "gen3rs", "sapphire": "gen3rs", "emerald": "gen3rs",
    "firered": "gen3frlg", "leafgreen": "gen3frlg",
    "diamond": "main4", "pearl": "main4", "platinum": "gen4pt",
    "heartgold": "main4", "soulsilver": "main4",
    "black": "gen5bw1", "white": "gen5bw1",
    "black-2": "main5", "white-2": "main5",
    "x": "gen6xy", "y": "gen6xy", "omega-ruby": "main6", "alpha-sapphire": "main6",
    "sun": "gen7sm", "moon": "gen7sm", "ultra-sun": "main7", "ultra-moon": "main7",
    "lets-go-pikachu": "gen7letsgo", "lets-go-eevee": "gen7letsgo",
    "sword": "gen8", "shield": "gen8",
    "brilliant-diamond": "gen8bdsp", "shining-pearl": "gen8bdsp",
    "scarlet": "main9", "violet": "main9",
}
SPECIES = re.compile(r"^\t([a-z0-9]+): \{$")
MOVE = re.compile(r"^\t\t\t([a-z0-9]+): \[(.*?)\],?$")
MOVE_ENTRY = re.compile(r'^\t"?([a-z0-9]+)"?: \{$')
MOVE_FIELD = re.compile(r'^\t\t([a-zA-Z]+): (.*?),$')
LAST_MOVE = {1: 165, 2: 251, 3: 354, 4: 467, 5: 559,
             6: 621, 7: 742, 8: 826, 9: 920}


def key(name: str) -> str:
    return "".join(
        {"♀": "f", "♂": "m"}.get(char, char.lower())
        for char in name
        if char.isalnum() or char in "♀♂"
    )


def read_source(path: str) -> str:
    with urllib.request.urlopen(f"{BASE}/{path}") as response:
        return response.read().decode()


def read_scott_moves() -> dict[str, dict]:
    with urllib.request.urlopen(SCOTT_MOVES) as response:
        source = response.read().decode()
    return json.loads(source.removeprefix("export const moves = ").removesuffix(";"))


def parse(source: str) -> dict[str, tuple[bool, dict[str, list[str]]]]:
    result: dict[str, tuple[bool, dict[str, list[str]]]] = {}
    species = None
    moves: dict[str, list[str]] = {}
    inherit = False
    in_learnset = False
    for line in source.splitlines():
        if match := SPECIES.match(line):
            if species is not None:
                result[species] = inherit, moves
            species = match[1]
            moves = {}
            inherit = False
            in_learnset = False
        elif species is not None and line == "\t\tinherit: true,":
            inherit = True
        elif species is not None and line == "\t\tlearnset: {":
            in_learnset = True
        elif in_learnset and line == "\t\t},":
            in_learnset = False
        elif in_learnset and (match := MOVE.match(line)):
            moves[match[1]] = re.findall(r'"([^"]+)"', match[2])
    if species is not None:
        result[species] = inherit, moves
    return result


def parse_moves(source: str) -> dict[str, dict[str, str]]:
    result: dict[str, dict[str, str]] = {}
    move_id = None
    for line in source.splitlines():
        if match := MOVE_ENTRY.match(line):
            move_id = match[1]
            result[move_id] = {}
        elif move_id is not None and (match := MOVE_FIELD.match(line)):
            result[move_id][match[1]] = match[2]
    return result


def move_catalog(generation: int, base: dict[str, dict[str, str]],
                 mods: dict[int, dict[str, dict[str, str]]],
                 scott: dict[str, dict]) -> tuple[dict[str, str], list[str]]:
    moves = {name: dict(fields) for name, fields in base.items()}
    for gen in range(8, generation - 1, -1):
        for move_id, fields in mods[gen].items():
            moves[move_id] = {**moves.get(move_id, {}), **fields}
    names: dict[str, str] = {}
    lines = ["# Move list from Pokémon Showdown; game-specific values from Scotts-Thoughts/pokemon-data.",
             "# Regenerate with data/generate_learnsets.py.", "[moves]"]
    verified = {key(name): data for name, data in scott[str(generation)].items()}
    for move_id, fields in sorted(moves.items(), key=lambda pair: pair[1].get("name", "")):
        if move_id.startswith("hiddenpower") and move_id != "hiddenpower":
            continue
        if not fields.get("num", "").isdigit() or not 1 <= int(fields["num"]) <= LAST_MOVE[generation]:
            continue
        if fields.get("isNonstandard") in {'"CAP"', '"Custom"', '"Future"'}:
            continue
        name = json.loads(fields["name"])
        names[move_id] = name
        if key(name) not in verified:
            raise ValueError(f"Missing game-specific move data: generation {generation} {name}")
        source = verified[key(name)]
        details = [f'type = {json.dumps(source["type"])}',
                   f'category = {json.dumps(source["category"].lower())}']
        for field in ("power", "accuracy", "pp"):
            value = source[field]
            if value is not None and (field != "power" or value > 0):
                details.append(f"{field} = {value}")
        lines.append(f'{json.dumps(name, ensure_ascii=False)} = {{ {", ".join(details)} }}')
    return names, lines


def main() -> None:
    games = {path.stem: tomllib.loads(path.read_text()) for path in (ROOT / "games").glob("*.toml")}
    base = parse(read_source("learnsets.ts"))
    variants: dict[str, dict[str, tuple[bool, dict[str, list[str]]]]] = {}
    for variant in set(VARIANTS.values()) - {"gen1", "main4", "main5", "main6", "main7", "main9"}:
        variants[variant] = parse(read_source(f"mods/{variant}/learnsets.ts"))
    # Showdown keeps the Gen 1 move sources in its Gen 2 learnset table.
    variants["gen1"] = variants["gen2"]
    move_base = parse_moves(read_source("moves.ts"))
    move_mods = {gen: parse_moves(read_source(f"mods/gen{gen}/moves.ts")) for gen in range(1, 9)}
    scott = read_scott_moves()
    move_catalogs = {gen: move_catalog(gen, move_base, move_mods, scott) for gen in LAST_MOVE}
    output = ROOT / "learnsets"
    output.mkdir(exist_ok=True)
    move_output = ROOT / "moves"
    move_output.mkdir(exist_ok=True)
    for generation, (_, lines) in move_catalogs.items():
        (move_output / f"gen{generation}.toml").write_text("\n".join(lines) + "\n")
    for variant in sorted(set(VARIANTS.values())):
        relevant = [game for name, game in games.items() if VARIANTS[name] == variant]
        generation = relevant[0]["generation"]
        species = {key(name): name for game in relevant for name in game.get("pokedex", {})}
        moves = move_catalogs[generation][0]
        lines = ["# Generated from Pokémon Showdown learnsets. Regenerate with data/generate_learnsets.py.", "[learnsets]"]
        for species_id, name in sorted(species.items(), key=lambda pair: pair[1]):
            source = dict(base.get(species_id, (False, {}))[1])
            if species_id in variants.get(variant, {}):
                inherit, override = variants[variant][species_id]
                source = {**source, **override} if inherit else override
            available = {}
            for move_id, methods in source.items():
                if move_id not in moves:
                    continue
                found = sorted({method for method in methods if method.startswith(str(generation))})
                if found:
                    available[moves[move_id]] = found
            if not available:
                continue
            fields = ", ".join(f'{json.dumps(move, ensure_ascii=False)} = {json.dumps(methods)}' for move, methods in sorted(available.items()))
            lines.append(f'{json.dumps(name, ensure_ascii=False)} = {{ {fields} }}')
        (output / f"{variant}.toml").write_text("\n".join(lines) + "\n")
        print(f"{variant}: {len(lines) - 2} species")


if __name__ == "__main__":
    main()
