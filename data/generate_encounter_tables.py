"""Regenerate Platinum location encounters from pinned, game-specific source data.

Wild slots: https://github.com/Scotts-Thoughts/pokemon-data/tree/96107bb60fc031b699602483ce67fe201443af1d/encounters/by_location
Honey Trees: https://www.serebii.net/platinum/honeytrees.shtml
In-game trades: https://bulbapedia.bulbagarden.net/wiki/List_of_in-game_trade_Pok%C3%A9mon_in_Pok%C3%A9mon_Diamond,_Pearl,_and_Platinum
Giratina: https://bulbapedia.bulbagarden.net/wiki/List_of_in-game_event_Pok%C3%A9mon_in_Pok%C3%A9mon_Platinum
Lake guardians: https://bulbapedia.bulbagarden.net/wiki/List_of_in-game_event_Pok%C3%A9mon_in_Pok%C3%A9mon_Platinum
Mt. Coronet Feebas: https://bulbapedia.bulbagarden.net/wiki/Mt._Coronet
Oreburgh fossils: https://guidestrats.com/pokemon-platinum-fossils/
Great Marsh daily encounters: https://www.serebii.net/platinum/greatmarsh.shtml
"""

from __future__ import annotations

import json
import subprocess
import tomllib
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REVISION = "96107bb60fc031b699602483ce67fe201443af1d"
SOURCE = f"https://raw.githubusercontent.com/Scotts-Thoughts/pokemon-data/{REVISION}/encounters/by_location/platinum.js"
HONEY_LOCATIONS = [
    "Route 205", "Route 206", "Route 207", "Route 208", "Route 209",
    "Route 210", "Route 211", "Route 212", "Route 213", "Route 214",
    "Route 215", "Route 218", "Route 221", "Route 222",
    "Eterna Forest", "Floaroma Meadow", "Fuego Ironworks", "Valley Windworks",
]
HONEY_SPECIES = ["Wurmple", "Combee", "Aipom", "Burmy", "Cherubi", "Heracross", "Munchlax"]


def add(table: dict, location: str, method: str, pokemon: str, **fields: object) -> None:
    table.setdefault(location, {}).setdefault(method, []).append({"pokemon": pokemon, **fields})


def main() -> None:
    with urllib.request.urlopen(SOURCE) as response:
        source = response.read().decode()
    result = subprocess.run(
        ["node", "--input-type=module"], input=source + "\nconsole.log(JSON.stringify(encounters));\n",
        text=True, capture_output=True, check=True,
    )
    table = json.loads(result.stdout)
    # The main-story tracker stops at the Hall of Fame. These methods unlock afterward.
    for methods in table.values():
        for method in list(methods):
            if method == "Super Rod" or method.startswith("Walk (Dual-Slot") or method in {"Walk (Poké Radar)", "Walk (Swarm)"}:
                del methods[method]
    for location in HONEY_LOCATIONS:
        for species in HONEY_SPECIES:
            add(table, location, "Honey Tree", species)
    for species in ["Turtwig", "Chimchar", "Piplup"]:
        add(table, "Route 201", "Starter", species, min_level=5, max_level=5)
    for location, pokemon, requested in [
        ("Oreburgh City", "Abra", "Machop"),
        ("Eterna City", "Chatot", "Buizel"),
        ("Snowpoint City", "Haunter", "Medicham"),
    ]:
        add(table, location, "NPC Trade", pokemon, trade_for=requested)
    add(table, "Oreburgh City", "Fossil (Trainer ID odd)", "Cranidos", min_level=20, max_level=20)
    add(table, "Oreburgh City", "Fossil (Trainer ID even)", "Shieldon", min_level=20, max_level=20)
    add(table, "Distortion World", "Static", "Giratina (Origin)", min_level=47, max_level=47)
    add(table, "Lake Acuity", "Static", "Uxie", min_level=50, max_level=50)
    add(table, "Lake Valor", "Static", "Azelf", min_level=50, max_level=50)
    add(table, "Mt. Coronet (B1F)", "Fishing (four special tiles)", "Feebas")
    for area in range(1, 7):
        for species in ["Roselia", "Staravia", "Skorupi", "Croagunk", "Carnivine"]:
            add(table, f"Great Marsh (Area {area})", "Daily encounter", species)
    game = tomllib.loads((ROOT / "games/platinum.toml").read_text())
    areas = {entry["area"] for stage in game["stages"] for entry in stage["entries"]
             if entry["type"] == "encounter"}
    aliases = {area.replace("The ", "").replace("Ruin Maniac's Cave", "Ruin Maniac Cave")
               .replace("Ruin Maniac's Tunnel", "Maniac Tunnel")
               for area in areas}
    table = {location: methods for location, methods in table.items()
             if any(location == area or location.startswith(area + " (") for area in aliases)}
    output = ROOT / "encounters"
    output.mkdir(exist_ok=True)
    (output / "platinum.json").write_text(json.dumps(table, ensure_ascii=False, separators=(",", ":")) + "\n")


if __name__ == "__main__":
    main()
