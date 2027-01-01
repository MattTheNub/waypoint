"""Regenerate X/Y, HG/SS, B/W, and B2/W2 encounters from game-specific sources.

Wild slots and most scripted encounters are pinned to
https://github.com/Scotts-Thoughts/pokemon-data/tree/96107bb60fc031b699602483ce67fe201443af1d/encounters/by_location
The HG/SS Safari Zone's habitat and block tables are from
https://altissimo1.github.io/Main-Series/Johto-Locations/safari-zone.html?hgss=
Additional special encounters are documented beside their entries below.
Set WAYPOINT_ENCOUNTER_SOURCE_DIR to a directory containing the pinned JS files
and safari.html to regenerate without network access.
"""

from __future__ import annotations

import html
import json
import os
import re
import subprocess
import tomllib
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REVISION = "96107bb60fc031b699602483ce67fe201443af1d"
RAW = f"https://raw.githubusercontent.com/Scotts-Thoughts/pokemon-data/{REVISION}/encounters/by_location"
SAFARI = "https://altissimo1.github.io/Main-Series/Johto-Locations/safari-zone.html?hgss="
FAMILIES = {
    "x_y": {"x": "X", "y": "Y"},
    "heartgold_soulsilver": {"heartgold": "HeartGold", "soulsilver": "SoulSilver"},
    "black_white": {"black": "Black", "white": "White"},
    "black2_white2": {"black-2": "Black 2", "white-2": "White 2"},
}
ALIASES = {"Tower of Mystery": "Tower of Mastery", "Rocket Hideout": "Team Rocket HQ"}


def source_text(name: str, url: str) -> str:
    directory = os.environ.get("WAYPOINT_ENCOUNTER_SOURCE_DIR")
    if directory:
        return (Path(directory) / name).read_text()
    with urllib.request.urlopen(url) as response:
        return response.read().decode()


def source_encounters(family: str) -> dict:
    source = source_text(f"{family}.js", f"{RAW}/{family}.js")
    result = subprocess.run(
        ["node", "--input-type=module"], input=source + "\nconsole.log(JSON.stringify(encounters));\n",
        text=True, capture_output=True, check=True,
    )
    return json.loads(result.stdout)


def add(table: dict, location: str, method: str, pokemon: str, **fields: object) -> None:
    if pokemon == "Farfetch'd":
        pokemon = "Farfetch’d"
    table.setdefault(location, {}).setdefault(method, []).append({"pokemon": pokemon, **fields})


def safari_encounters(table: dict) -> None:
    """Read the twelve HG/SS habitats, retaining block requirements and time."""
    page = source_text("safari.html", SAFARI)
    pattern = r"<table[^>]*>\s*<caption>(.*?)</caption>(.*?)</table>"
    for caption_html, body in re.findall(pattern, page, re.S):
        caption = html.unescape(re.sub(r"<[^>]+>", "", caption_html)).strip()
        match = re.fullmatch(r"(Walking|Surfing|Fishing), (Default|Secondary) Set \(([^)]+)\)", caption)
        if not match:
            continue
        activity, tier, habitat = match.groups()
        location = f"Safari Zone ({habitat})"
        header = re.search(r"<thead>(.*?)</thead>", body, re.S)
        assert header, caption
        headings = [html.unescape(re.sub(r"<[^>]+>", "", cell)).strip()
                    for cell in re.findall(r"<th[^>]*>(.*?)</th>", header[1], re.S)]
        for row in re.findall(r"<tr[^>]*>(.*?)</tr>", body, re.S):
            cells = [html.unescape(re.sub(r"<[^>]+>", "", cell)).strip()
                     for cell in re.findall(r"<td[^>]*>(.*?)</td>", row, re.S)]
            if not cells:
                continue
            values = [cell for cell in cells[1:] if cell]
            if activity == "Walking":
                if tier == "Secondary":
                    condition = values.pop(0)
                else:
                    condition = None
                times = [heading.split(", ") for heading in headings
                         if heading not in {"Slot", "Block Points", "Pokémon"}]
                if "Pokémon" in headings:
                    pokemon = values.pop(0)
                    assert len(values) == len(times), (caption, values)
                    for level, period in zip(values, times):
                        add_safari(table, location, "Walk", [pokemon, level], condition, period)
                else:
                    assert len(values) == 2 * len(times), (caption, values)
                    for index, period in enumerate(times):
                        add_safari(table, location, "Walk", values[index * 2:index * 2 + 2], condition, period)
            elif activity == "Surfing":
                condition = values.pop(0) if tier == "Secondary" else None
                if len(values) == 2:
                    add_safari(table, location, "Surf", values, condition)
                else:
                    times = [heading.split(", ") for heading in headings
                             if heading not in {"Slot", "Block Points", "Pokémon"}]
                    assert len(values) == len(times) + 1, (caption, values)
                    for level, period in zip(values[1:], times):
                        add_safari(table, location, "Surf", [values[0], level], condition, period)
            else:
                for method in ("Old Rod", "Good Rod", "Super Rod"):
                    condition = values.pop(0) if tier == "Secondary" else None
                    pokemon = values.pop(0)
                    levels = []
                    while values and values[0].startswith("lv."):
                        levels.append(values.pop(0))
                    assert levels, (caption, method, values)
                    for level in levels:
                        add_safari(table, location, method, [pokemon, level], condition)
                assert not values, (caption, values)


def add_safari(table: dict, location: str, method: str, pair: list[str],
               condition: str | None = None, times: list[str] | None = None) -> None:
    pokemon, level = pair
    match = re.fullmatch(r"lv\.(\d+)", level)
    assert match, (location, method, pair)
    fields = {"min_level": int(match[1]), "max_level": int(match[1])}
    if condition:
        blocks = re.findall(r"([A-Za-z]+) \((\d+)x\)", condition)
        assert blocks, (location, condition)
        fields["condition"] = " + ".join(f"{kind} {points} points" for kind, points in blocks)
    if times:
        fields["time"] = times
    add(table, location, method, pokemon, **fields)


def add_xy(table: dict, game_id: str) -> None:
    # https://www.serebii.net/xy/ingametrade.shtml
    add(table, "Lumiose City", "NPC Trade", "Ralts", min_level=5, max_level=5,
        condition="After Hall of Fame")
    for location in ("Ambrette Town", "Cyllage City", "Couriway Town"):
        add(table, location, "NPC Trade", "Magikarp", trade_for="Gyarados",
            min_level=5, max_level=5, condition="Hotel guest")
        add(table, location, "NPC Trade", "Eevee", min_level=5, max_level=5,
            condition="Hotel guest")
    add(table, "Cyllage City", "NPC Trade", "Steelix", trade_for="Luvdisc", min_level=20, max_level=20)
    # https://bulbapedia.bulbagarden.net/wiki/Ambush_encounter
    for pokemon in ("Audino", "Venipede"):
        add(table, "Route 6", "Rustling bush", pokemon)
    for location, species in {
        "Glittering Cave (Area 2)": ("Woobat", "Ferroseed"),
        "Reflection Cave": ("Woobat", "Ferroseed"),
        "Terminus Cave": ("Ariados", "Noibat"),
        "Victory Road": ("Fearow", "Ariados", "Skarmory", "Hydreigon", "Noibat"),
    }.items():
        for pokemon in species:
            add(table, location, "Ambush", pokemon)
    # https://www.serebii.net/xy/berryfields.shtml
    for pokemon in ("Ledyba", "Burmy", "Combee", "Spewpa", "Volbeat", "Illumise"):
        add(table, "Route 7", "Berry Fields", pokemon)
    # https://www.serebii.net/xy/rocktrash.shtml
    for pokemon in ("Trubbish", "Garbodor"):
        add(table, "Lost Hotel", "Shaking trash can", pokemon)
    add(table, "Pokémon Village", "Shaking trash can", "Garbodor")
    add(table, "Lost Hotel", "Shaking trash can", "Rotom", condition="Tuesday")
    add(table, "Pokémon Village", "Shaking trash can", "Banette", condition="Thursday")
    # https://bulbapedia.bulbagarden.net/wiki/Fossil
    fossils = ["Aerodactyl", "Cranidos", "Shieldon", "Tirtouga", "Archen", "Tyrunt", "Amaura"]
    fossils += ["Lileep", "Anorith"] if game_id == "x" else ["Omanyte", "Kabuto"]
    for pokemon in fossils:
        condition = "After Hall of Fame" if pokemon not in {"Aerodactyl", "Tyrunt", "Amaura"} else None
        fields = {"min_level": 20, "max_level": 20}
        if condition:
            fields["condition"] = condition
        add(table, "Ambrette Town", "Fossil", pokemon, **fields)


def add_bw(table: dict, game_id: str) -> None:
    # https://bulbapedia.bulbagarden.net/wiki/Nacrene_City
    for pokemon in ("Tirtouga", "Archen", "Omanyte", "Kabuto", "Aerodactyl",
                    "Lileep", "Anorith", "Cranidos", "Shieldon"):
        add(table, "Nacrene City", "Fossil", pokemon, min_level=25, max_level=25)
    if game_id == "white":
        # https://bulbapedia.bulbagarden.net/wiki/White_Forest
        game = tomllib.loads((ROOT / "games/white.toml").read_text())
        entry = next(entry for stage in game["stages"] for entry in stage["entries"]
                     if entry["type"] == "encounter" and entry["area"] == "White Forest")
        water = {"Wooper", "Lotad", "Surskit", "Corphish"}
        for pokemon in entry["suggestions"]:
            method = "Surf" if pokemon in water else "Grass"
            add(table, "White Forest", method, pokemon, min_level=5, max_level=5,
                condition="Resident-dependent")


def add_b2w2(table: dict, game_id: str, source: dict, version: str) -> None:
    # https://www.serebii.net/black2white2/ingametrade.shtml
    trades = [
        ("Route 4", "Petilil", "Cottonee", 20) if game_id == "black-2"
        else ("Route 4", "Cottonee", "Petilil", 20),
        ("Route 7", "Gigalith", "Emolga", 35),
        ("Humilau City", "Tangrowth", "Mantine", 45),
        ("Route 15", "Rotom", "Ditto", 60),
        ("Accumula Town", "Ambipom", "Excadrill", 40),
        ("Accumula Town", "Alakazam", "Hippowdon", 40),
    ]
    for location, pokemon, requested, level in trades:
        add(table, location, "NPC Trade", pokemon, trade_for=requested,
            min_level=level, max_level=level)
    # https://www.serebii.net/black2white2/gift.shtml
    for pokemon in ("Tirtouga", "Archen", "Omanyte", "Kabuto", "Aerodactyl",
                    "Lileep", "Anorith", "Cranidos", "Shieldon"):
        add(table, "Nacrene City", "Fossil", pokemon, min_level=25, max_level=25)
    # The source names these chambers separately from their parent met locations.
    for location, parent in {"Guidance Chamber": "Mistralton Cave",
                             "Iceberg Chamber": "Underground Ruins",
                             "Iron Chamber": "Underground Ruins",
                             "Rock Peak Chamber": "Underground Ruins"}.items():
        target = f"{parent} ({location})"
        for method, slots in source[location].items():
            for slot in slots:
                if slot.get("version") not in (None, version):
                    continue
                slot = {key: value for key, value in slot.items() if key != "version"}
                add(table, target, method, **slot)


def add_hgss(table: dict, game_id: str) -> None:
    safari_encounters(table)
    # https://www.serebii.net/heartgoldsoulsilver/trade.shtml
    trades = [
        ("Violet City", "Onix", "Bellsprout"),
        ("Goldenrod City", "Machop", "Drowzee"),
        ("Olivine City", "Voltorb", "Krabby"),
        ("Blackthorn City", "Dodrio", "Dragonair"),
        ("Power Plant", "Magneton", "Dugtrio"),
        ("Pewter City", "Xatu", "Haunter"),
        ("Saffron City", "Pikachu", "Pikachu"),
        ("Saffron City", "Beldum", "Forretress"),
        ("Diglett's Cave", "Rhyhorn", "Bonsly"),
    ]
    for location, pokemon, requested in trades:
        add(table, location, "NPC Trade", pokemon, trade_for=requested)
    add(table, "Olivine City", "NPC Trade", "Steelix")
    # https://bulbapedia.bulbagarden.net/wiki/Union_Cave
    if game_id == "soulsilver":
        add(table, "Union Cave", "Static", "Lapras", min_level=20, max_level=20,
            condition="Friday")
    # https://www.serebii.net/heartgoldsoulsilver/gamecorner.shtml
    for pokemon in ("Abra", "Dratini"):
        add(table, "Goldenrod City", "Game Corner", pokemon)
    add(table, "Goldenrod City", "Game Corner", "Ekans" if game_id == "heartgold" else "Sandshrew")
    # https://bulbapedia.bulbagarden.net/wiki/Ilex_Forest
    add(table, "Ilex Forest", "Event", "Pichu", condition="Pikachu-colored Pichu event")
    if game_id == "soulsilver":
        # The pinned source mislabels these shared HQ encounters as HeartGold-only.
        # https://bulbapedia.bulbagarden.net/wiki/Team_Rocket_HQ
        for pokemon, level in (("Electrode", 23), ("Geodude", 21),
                               ("Koffing", 21), ("Voltorb", 23)):
            add(table, "Rocket Hideout", "Static", pokemon,
                min_level=level, max_level=level)


def main() -> None:
    output = ROOT / "encounters"
    output.mkdir(exist_ok=True)
    for family, versions in FAMILIES.items():
        source = source_encounters(family)
        for game_id, version in versions.items():
            game = tomllib.loads((ROOT / f"games/{game_id}.toml").read_text())
            areas = {entry["area"] for stage in game["stages"] for entry in stage["entries"]
                     if entry["type"] == "encounter"}
            table = {}
            for area in sorted(areas):
                source_area = ALIASES.get(area, area)
                for location, methods in source.items():
                    if location != source_area and not location.startswith((source_area + " (", source_area + " —")):
                        continue
                    target = area + location[len(source_area):]
                    for method, slots in methods.items():
                        for slot in slots:
                            if slot.get("version") not in (None, version):
                                continue
                            slot = {key: value for key, value in slot.items() if key != "version"}
                            if slot["pokemon"] == "Farfetch'd":
                                slot["pokemon"] = "Farfetch’d"
                            table.setdefault(target, {}).setdefault(method, []).append(slot)
            if family == "x_y":
                add_xy(table, game_id)
            elif family == "heartgold_soulsilver":
                add_hgss(table, game_id)
            elif family == "black2_white2":
                add_b2w2(table, game_id, source, version)
            else:
                add_bw(table, game_id)
            (output / f"{game_id}.json").write_text(json.dumps(table, ensure_ascii=False, separators=(",", ":")) + "\n")
            sync_suggestions(game_id, table)


def sync_suggestions(game_id: str, table: dict) -> None:
    """Keep the encounter picker aligned with verified, version-specific tables."""
    path = ROOT / f"games/{game_id}.toml"
    contents = path.read_text()
    blocks = contents.split("[[stages.entries]]")
    for index in range(1, len(blocks)):
        block = blocks[index]
        if not re.search(r'(?m)^type = "encounter"$', block):
            continue
        match = re.search(r'(?m)^area = "([^"]+)"$', block)
        assert match, (game_id, index)
        area = match[1]
        available = {slot["pokemon"] for location, methods in table.items()
                     if location == area or location.startswith((area + " (", area + " —"))
                     for slots in methods.values() for slot in slots}
        old = re.search(r'(?m)^suggestions = (\[.*\])$', block)
        assert old, (game_id, area)
        existing = json.loads(old[1])
        if re.search(r'(?m)^starter = true$', block):
            continue
        ordered = [pokemon for pokemon in existing if pokemon in available]
        ordered.extend(sorted(available - set(ordered)))
        block = block[:old.start(1)] + json.dumps(ordered, ensure_ascii=False) + block[old.end(1):]
        blocks[index] = block
    path.write_text("[[stages.entries]]".join(blocks))


if __name__ == "__main__":
    main()
