"""Regenerate the Emerald tracker encounter tables from pret/pokeemerald.

Source revision: d2e25d26edb99e4341377c8c42af1c41e452a635
https://github.com/pret/pokeemerald/tree/d2e25d26edb99e4341377c8c42af1c41e452a635
Run with the path to a checkout of that revision. Wild slots and their weights
come from src/data/wild_encounters.json; met locations come from data/maps.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent
GAME = ROOT / "games/emerald.toml"
REVISION = "d2e25d26edb99e4341377c8c42af1c41e452a635"
UNTRACKED_POSTGAME = {"MAPSEC_DESERT_UNDERPASS", "MAPSEC_ARTISAN_CAVE", "MAPSEC_ALTERING_CAVE"}
NO_ENCOUNTERS = {"Mauville City", "Verdanturf Town", "Fallarbor Town"}
RODS = {"old_rod": "Old Rod", "good_rod": "Good Rod", "super_rod": "Super Rod"}


def symbol(name: str) -> str:
    return re.sub(r"[^A-Z0-9]", "", name.upper())


def location_name(area: str, name: str) -> str:
    if area == "Underwater":
        return f"Underwater (Route {name.removeprefix('Underwater_Route')})"
    prefix = re.sub(r"[^A-Za-z0-9]", "", area)
    assert name.lower().startswith(prefix.lower()), (area, name)
    suffix = name[len(prefix):].removeprefix("_")
    if not suffix:
        return area
    suffix = suffix.removeprefix("LowTide")
    suffix = re.sub(r"(?<=\w)([A-Z][a-z])", r" \1", suffix)
    suffix = re.sub(r"(\d+)R\b", r"Room \1", suffix)
    suffix = re.sub(r"Room(\d+)", r"Room \1", suffix)
    suffix = suffix.replace("_", ", ")
    suffix = {"Stevens Room": "Steven's Room", "Stevens Cave": "Steven's Cave", "Rooms, B1F": "B1F Rooms"}.get(suffix, suffix)
    return f"{area} ({suffix.strip()})"


def add(table: dict, location: str, method: str, pokemon: str, **fields: object) -> None:
    table.setdefault(location, {}).setdefault(method, []).append({"pokemon": pokemon, **fields})


def wild_tables(source: Path, areas: set[str], species: dict[str, str]) -> dict:
    sections = {symbol(area): area for area in areas}
    maps = {}
    for path in (source / "data/maps").glob("*/map.json"):
        data = json.loads(path.read_text())
        maps[data["id"]] = data
    groups = json.loads((source / "src/data/wild_encounters.json").read_text())["wild_encounter_groups"]
    group = next(group for group in groups if group["label"] == "gWildMonHeaders")
    fields = {field["type"]: field for field in group["fields"]}
    table = {}
    for encounter in group["encounters"]:
        game_map = maps[encounter["map"]]
        name = game_map["name"]
        section = game_map["region_map_section"]
        if "UnusedRubySapphireMap" in name or section in UNTRACKED_POSTGAME:
            continue
        area = "Underwater" if section.startswith("MAPSEC_UNDERWATER_") else sections[symbol(section.removeprefix("MAPSEC_"))]
        location = location_name(area, name)
        condition = None
        if name in ("SafariZone_Southeast", "SafariZone_Northeast", "MeteorFalls_StevensCave"):
            condition = "After Hall of Fame"
        elif name in ("ShoalCave_LowTideStairsRoom", "ShoalCave_LowTideLowerRoom", "ShoalCave_LowTideIceRoom"):
            condition = "Low tide"
        for field, definition in fields.items():
            if field not in encounter:
                continue
            mons = encounter[field]["mons"]
            rates = definition["encounter_rates"]
            assert len(mons) == len(rates), (name, field)
            groups = definition.get("groups")
            if groups:
                methods = {RODS[rod]: indices for rod, indices in groups.items()}
            else:
                method = {"land_mons": "Walk", "water_mons": "Surf", "rock_smash_mons": "Rock Smash"}[field]
                if area == "Underwater":
                    method = "Seaweed"
                elif field == "land_mons" and game_map["map_type"] in ("MAP_TYPE_UNDERGROUND", "MAP_TYPE_INDOOR"):
                    method = "Walking"
                elif field == "land_mons" and name == "Route111":
                    method = "Sand"
                methods = {method: range(len(mons))}
            for method, indices in methods.items():
                assert sum(rates[index] for index in indices) == 100, (name, method)
                for index in indices:
                    mon = mons[index]
                    slot = {"min_level": mon["min_level"], "max_level": mon["max_level"], "chance": rates[index]}
                    if condition:
                        slot["condition"] = condition
                    if name == "Route130" and field == "land_mons":
                        slot["condition"] = "Mirage Island present"
                    add(table, location, method, species[mon["species"]], **slot)
    return table


def special_encounters(table: dict, source: Path, species: dict[str, str]) -> None:
    # Starter selection, map scripts, and data/scripts/kecleon.inc.
    for pokemon in ("Treecko", "Torchic", "Mudkip"):
        add(table, "Route 101", "Starter", pokemon, min_level=5, max_level=5)
    for location, method, pokemon, level, condition in (
        ("Lavaridge Town", "Gift Egg", "Wynaut", 5, None),
        ("Route 119 (Weather Institute)", "Gift", "Castform", 25, "After defeating Team Aqua"),
        ("Rustboro City", "Fossil", "Lileep", 20, "Root Fossil"),
        ("Rustboro City", "Fossil", "Anorith", 20, "Claw Fossil"),
        ("Mossdeep City (Steven's House)", "Gift", "Beldum", 5, "After Hall of Fame"),
        ("Route 119", "Static", "Kecleon", 30, "Devon Scope"),
        ("Route 120", "Static", "Kecleon", 30, "Devon Scope"),
        ("New Mauville (Inside)", "Static", "Voltorb", 25, None),
        ("Aqua Hideout (B1F)", "Static", "Electrode", 30, None),
        ("Sky Pillar (Apex)", "Static", "Rayquaza", 70, "After the Sootopolis crisis"),
    ):
        fields = {"min_level": level, "max_level": level}
        if condition:
            fields["condition"] = condition
        add(table, location, method, pokemon, **fields)
    # src/data/trade.h; the received Pokémon has the offered Pokémon's level.
    trade_data = (source / "src/data/trade.h").read_text()
    for location, trade in (("Rustboro City", "SEEDOT"), ("Fortree City", "PLUSLE"), ("Pacifidlog Town", "HORSEA")):
        match = re.search(rf"\[INGAME_TRADE_{trade}\] =\s*\{{(.*?)\.requestedSpecies = (SPECIES_\w+)", trade_data, re.S)
        assert match, trade
        received = re.search(r"\.species = (SPECIES_\w+)", match[1])[1]
        add(table, location, "NPC Trade", species[received], trade_for=species[match[2]], condition="Level of offered Pokémon")
    # src/wild_encounter.c: any rod, six special tiles, 50% of hooked encounters.
    add(table, "Route 119", "Fishing (special tiles)", "Feebas", min_level=20, max_level=25, chance=50, condition="One of six Feebas tiles")
    # src/tv.c: post-Hall-of-Fame television outbreaks override ordinary slots.
    tv = (source / "src/tv.c").read_text().split("sPokeOutbreakSpeciesList[] = {", 1)[1].split("\n};", 1)[0]
    for mon, level, route in re.findall(r"\.species = (SPECIES_\w+),.*?\.level = (\d+),.*?\.location = MAP_NUM\(MAP_ROUTE(\d+)\)", tv, re.S):
        add(table, f"Route {route}", "Outbreak", species[mon], min_level=int(level), max_level=int(level), chance=50, condition="After Hall of Fame, active TV outbreak")
    # src/roamer.c: the TV colour choice determines the roaming Pokémon.
    roamer = (source / "src/roamer.c").read_text().split("sRoamerLocations[][6] =", 1)[1].split("\n};", 1)[0]
    for route in sorted(set(re.findall(r"MAP_NUM\(MAP_ROUTE(\d+)\)", roamer)), key=int):
        for pokemon, colour in (("Latias", "red"), ("Latios", "blue")):
            add(table, f"Route {route}", "Roaming", pokemon, min_level=40, max_level=40, condition=f"After Hall of Fame, chose {colour} on TV")


def sync_suggestions(contents: str, table: dict) -> str:
    blocks = contents.split("[[stages.entries]]")
    for index, block in enumerate(blocks):
        if not re.search(r'^type = "encounter"$', block, re.M):
            continue
        area = re.search(r'^area = "([^"]+)"$', block, re.M)[1]
        starter = bool(re.search(r"^starter = true$", block, re.M))
        available = {slot["pokemon"] for location, methods in table.items()
                     if location == area or location.startswith(area + " (")
                     for method, slots in methods.items() if (method == "Starter") == starter
                     for slot in slots}
        old = re.search(r"^suggestions = (\[.*\])$", block, re.M)
        assert bool(available) == (area not in NO_ENCOUNTERS), ("Unexpected encounter coverage", area)
        if not available and not old:
            continue
        existing = json.loads(old[1]) if old else []
        ordered = [pokemon for pokemon in existing if pokemon in available]
        ordered.extend(sorted(available - set(ordered)))
        suggestions = json.dumps(ordered, ensure_ascii=False)
        if old:
            blocks[index] = block[:old.start(1)] + suggestions + block[old.end(1):]
        else:
            blocks[index] = re.sub(r'(^area = "[^"]+"$)', rf"\1\nsuggestions = {suggestions}", block, count=1, flags=re.M)
    return "[[stages.entries]]".join(blocks)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Path to the pinned pokeemerald checkout")
    source = parser.parse_args().source
    revision = subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD"], text=True).strip()
    if revision != REVISION:
        parser.error(f"Expected pokeemerald revision {REVISION}, found {revision}")
    contents = GAME.read_text()
    game = tomllib.loads(contents)
    areas = {entry["area"] for stage in game["stages"] for entry in stage["entries"] if entry["type"] == "encounter"}
    species = {"SPECIES_" + symbol(name): name for name in game["pokedex"] if name not in ("Nidoran♀", "Nidoran♂")}
    species.update(SPECIES_NIDORAN_F="Nidoran♀", SPECIES_NIDORAN_M="Nidoran♂")
    table = wild_tables(source, areas, species)
    special_encounters(table, source, species)
    updated = sync_suggestions(contents, table)
    (ROOT / "encounters/emerald.json").write_text(json.dumps(table, ensure_ascii=False, separators=(",", ":"), sort_keys=True) + "\n")
    GAME.write_text(updated)


if __name__ == "__main__":
    main()
