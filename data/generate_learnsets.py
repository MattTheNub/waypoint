"""Regenerate the compact, game-specific learnset catalogs from Pokémon Showdown.

Source: https://github.com/smogon/pokemon-showdown/tree/117316117a3180aaf8c5819c896fc8c5d83ad625/data
Pokémon Showdown is MIT licensed. The generated files retain only moves present in
Waypoint's game catalogs and the learning sources for that game's generation.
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


def key(name: str) -> str:
    return "".join(
        {"♀": "f", "♂": "m"}.get(char, char.lower())
        for char in name
        if char.isalnum() or char in "♀♂"
    )


def read_source(path: str) -> str:
    with urllib.request.urlopen(f"{BASE}/{path}") as response:
        return response.read().decode()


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


def main() -> None:
    games = {path.stem: tomllib.loads(path.read_text()) for path in (ROOT / "games").glob("*.toml")}
    base = parse(read_source("learnsets.ts"))
    variants: dict[str, dict[str, tuple[bool, dict[str, list[str]]]]] = {}
    for variant in set(VARIANTS.values()) - {"gen1", "main4", "main5", "main6", "main7", "main9"}:
        variants[variant] = parse(read_source(f"mods/{variant}/learnsets.ts"))
    # Showdown keeps the Gen 1 move sources in its Gen 2 learnset table.
    variants["gen1"] = variants["gen2"]
    output = ROOT / "learnsets"
    output.mkdir(exist_ok=True)
    for variant in sorted(set(VARIANTS.values())):
        relevant = [game for name, game in games.items() if VARIANTS[name] == variant]
        generation = relevant[0]["generation"]
        species = {key(name): name for game in relevant for name in game.get("pokedex", {})}
        moves = {key(name): name for game in relevant for name in game.get("moves", {})}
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
