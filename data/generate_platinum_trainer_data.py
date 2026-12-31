"""Regenerate Platinum trainer teams from the Platinum ROM.

The source-ID mapping in trainer_sources/platinum.json identifies the
game's trainer records for each catalog battle. An unmodified pret/pokeplatinum
checkout cross-checks the ROM records and supplies the trainer-class gender
table used by the game's deterministic personality algorithm. Required flags,
battle grouping, and lock endpoints come from field scripts and route review;
the trainer archive does not contain them.

Install data/requirements.txt, then pass --rom and --decomp. Without --write,
this script checks the catalog and exits nonzero on any mismatch. ROM backups
and the decomp checkout remain local.
"""

from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path
import re
import struct
import sys
import tomllib

from ndspy.narc import NARC
from ndspy.rom import NintendoDSRom

from audit_emerald_rival import inline


ROOT = Path(__file__).resolve().parent.parent
PARSER = argparse.ArgumentParser(description=__doc__)
PARSER.add_argument('--rom', required=True, type=Path, help='Unmodified Platinum .nds backup')
PARSER.add_argument('--decomp', required=True, type=Path, help='pret/pokeplatinum checkout')
PARSER.add_argument('--write', action='store_true', help='Update data/games/platinum.toml (default: check only)')
ARGS = PARSER.parse_args()
ROM = NintendoDSRom.fromFile(str(ARGS.rom))
if bytes(ROM.idCode) not in (b'CPUE', b'CPUJ', b'CPUP'):
    PARSER.error('Expected an unmodified Pokémon Platinum ROM')
TRDATA = NARC(ROM.getFileByName('poketool/trainer/trdata.narc'))
TRPOKE = NARC(ROM.getFileByName('poketool/trainer/trpoke.narc'))
PERSONAL = NARC(ROM.getFileByName('poketool/personal/pl_personal.narc'))
LEARNSETS = NARC(ROM.getFileByName('poketool/personal/wotbl.narc'))
CALC = tomllib.loads((ROOT / 'data/calc/hgss.toml').read_text())
SPECIES = CALC['species']
BY_ID = {value['id']: name for name, value in SPECIES.items() if not value.get('form')}
FORM_BY_ID = {(value['id'], value.get('form', 0)): name
              for name, value in SPECIES.items()}
IDS = (ARGS.decomp / 'generated/trainers.txt').read_text().splitlines()
CLASSES = (ARGS.decomp / 'generated/trainer_classes.txt').read_text().splitlines()
GENDER_SOURCE = (ARGS.decomp / 'include/data/trainer_class_genders.h').read_text()
FEMALE_CLASSES = set(re.findall(r'\[(TRAINER_CLASS_[A-Z0-9_]+)\]\s*= GENDER_FEMALE', GENDER_SOURCE))
SOURCE_MAP = json.loads((ROOT / 'data/trainer_sources/platinum.json').read_text())
MAPPING = SOURCE_MAP['entries']
CATALOG_PATH = ROOT / 'data/games/platinum.toml'


def key(value: str) -> str:
    normalized = re.sub(r'[^A-Z0-9]', '', value.upper().replace('FAINT', 'FEINT'))
    return {'XSPATK': 'XSPECIAL', 'XDEFENSE': 'XDEFEND'}.get(normalized, normalized)


def rng(seed: int) -> int:
    return (seed * 0x41C64E6D + 0x6073) & 0xFFFFFFFF


def draw(seed: int) -> tuple[int, int]:
    seed = rng(seed)
    return seed, seed >> 16


def level_moves(species_id: int, level: int) -> list[str]:
    moves: list[str] = []
    entries = LEARNSETS.files[species_id]
    for offset in range(0, len(entries), 2):
        value = struct.unpack_from('<H', entries, offset)[0]
        if value == 0xFFFF or value >> 9 > level:
            break
        name = CALC['move_names'][value & 0x1FF]
        if name not in moves:
            if len(moves) == 4:
                moves.pop(0)
            moves.append(name)
    if not moves:
        raise ValueError(f'No level-up moves for species ID {species_id} at level {level}')
    return moves


def generated_stats(base: list[int], level: int, ivs: list[int], nature: int) -> list[int]:
    stats = [(2 * base[i] + ivs[i]) * level // 100 + (level + 10 if i == 0 else 5) for i in range(6)]
    up, down = divmod(nature, 5)
    for stat, modifier in ((1, 0), (2, 1), (3, 3), (4, 4), (5, 2)):
        stats[stat] = stats[stat] * (100 + 10 * (modifier == up) - 10 * (modifier == down)) // 100
    return stats


def generated_ivs(seed: int, pid: int, scale: int) -> list[int]:
    value = (scale * 31 // 255) & 0xFF
    if value < 32:
        return [value] * 6
    while True:
        seed, low = draw(seed)
        seed, high = draw(seed)
        otid = low | (high << 16)
        if (low ^ high ^ (pid & 0xFFFF) ^ (pid >> 16)) >= 8:
            break
    seed, a = draw(seed)
    seed, b = draw(seed)
    return [a & 31, (a >> 5) & 31, (a >> 10) & 31,
            (b >> 5) & 31, (b >> 10) & 31, b & 31]


def source_json(source_name: str) -> dict:
    return json.loads((ARGS.decomp / 'res/trainers/data' / f'{source_name}.json').read_text())


def exact_trainer(source_ref: dict) -> tuple[list[dict], list[dict]]:
    trainer_id = source_ref['id']
    source_name = source_ref['source']
    if IDS[trainer_id] != 'TRAINER_' + source_name.upper():
        raise ValueError(f'Trainer ID changed for {source_name}: {trainer_id}')
    source = source_json(source_name)
    header = TRDATA.files[trainer_id]
    assert len(header) >= 20
    record_type, class_id, _, party_size = struct.unpack_from('<BBBB', header)
    assert CLASSES[class_id] == source['class'] and party_size == len(source['party'])
    item_ids = [item for item in struct.unpack_from('<4H', header, 4) if item]
    item_labels = {'X Defense': 'X Defend', 'X Sp. Atk': 'X Special'}
    items = [item_labels.get(CALC['item_names'][item], CALC['item_names'][item])
             for item in item_ids]
    assert [key(name) for name in items] == [key(name.removeprefix('ITEM_')) for name in source['items']], (
        source_name, items, source['items'])
    bag = [{'name': name, 'count': count} for name, count in Counter(items).items()]
    stride = (8, 16, 10, 18)[record_type]
    party = TRPOKE.files[trainer_id]
    party_bytes = stride * party_size
    assert len(party) - party_bytes in range(4) and not any(party[party_bytes:]), (
        source_name, record_type, party_size, len(party), stride)
    gender_mod = 120 if source['class'] in FEMALE_CLASSES else 136
    result = []
    for index, raw_source in enumerate(source['party']):
        offset = index * stride
        scale, level, species_form = struct.unpack_from('<HHH', party, offset)
        species_id = species_form & 0x3FF
        form = species_form >> 10
        assert raw_source['iv_scale'] == scale and raw_source['level'] == level and raw_source['form'] == form
        species = FORM_BY_ID.get((species_id, form), BY_ID[species_id])
        assert key(raw_source['species'].removeprefix('SPECIES_')) == key(species.split(' (')[0])
        item_id = struct.unpack_from('<H', party, offset + 6)[0] if record_type in (2, 3) else 0
        item = CALC['item_names'][item_id] if item_id else None
        source_item = raw_source['item'] or 'ITEM_NONE'
        assert key(item or 'NONE') == key(source_item.removeprefix('ITEM_')), (
            source_name, index, item, source_item)
        if record_type in (1, 3):
            moves_offset = offset + (8 if record_type == 3 else 6)
            move_ids = struct.unpack_from('<4H', party, moves_offset)
            moves = [CALC['move_names'][move_id] for move_id in move_ids if move_id]
            assert [key(move) for move in moves] == [key(move.removeprefix('MOVE_'))
                                                    for move in raw_source['moves'] if move != 'MOVE_NONE']
        else:
            moves = level_moves(species_id, level)
            assert raw_source['moves'] is None
        # Pokemon_GetFormNarcIndex in pret/pokeplatinum/src/pokemon.c maps
        # Wormadam form 1/2 to personal records 499/500.
        personal_index = (498 + form if species_id == 413 and form else species_id)
        personal = PERSONAL.files[personal_index]
        raw_stats = list(personal[:6])
        base = [raw_stats[i] for i in (0, 1, 2, 4, 5, 3)]
        assert base == SPECIES[species]['stats']
        seed = scale + level + species_id + trainer_id
        value = seed
        for _ in range(class_id):
            seed, value = draw(seed)
        pid = (value << 8) + gender_mod
        ability_id = personal[23] if pid & 1 and personal[23] else personal[22]
        ability = CALC['ability_names'][ability_id]
        nature = pid % 25
        ivs = generated_ivs(seed, pid, scale)
        mon = {'species': species, 'level': level, 'ability': ability,
               'moves': moves, 'stats': generated_stats(base, level, ivs, nature),
               'nature': nature, 'ivs': ivs, 'evs': [0] * 6}
        if item:
            mon['item'] = item
        result.append(mon)
    return result, bag


def combined_team(refs: list[dict], participants: list[dict]) -> tuple[list[dict], list[dict]]:
    sources = [exact_trainer(ref) for ref in refs]
    if len(sources) == 1:
        return sources[0]
    if len(sources) != len(participants):
        raise ValueError('Grouped source count does not match participants')
    size = sum(len(team) for team, _ in sources)
    assembled = [None] * size
    for (team, _), participant in zip(sources, participants):
        if len(team) != len(participant['slots']):
            raise ValueError('Participant slots do not match source team')
        for mon, slot in zip(team, participant['slots']):
            if assembled[slot] is not None:
                raise ValueError('Duplicate participant slot')
            assembled[slot] = mon
    if any(mon is None for mon in assembled):
        raise ValueError('Missing participant slot')
    # Each trainer in a paired battle owns their own bag. Their items belong
    # on the participant records rather than a shared battle-level bag.
    return assembled, []


def verify_format(refs: list[dict], catalog: dict) -> None:
    if len(refs) != 1:
        return  # Paired trainers use the map event's battle command, not a trainer header.
    source = source_json(refs[0]['source'])
    expected = 'double' if source['double_battle'] else 'single'
    actual = catalog.get('format', 'single')
    if actual != expected:
        raise ValueError(f'{catalog["name"]}: battle format {actual!r} differs from ROM {expected!r}')


def inline_team(team: list[dict]) -> str:
    def inline_mon(mon: dict) -> str:
        parts = ['species = ' + json.dumps(mon['species'], ensure_ascii=False),
                 f'level = {mon["level"]}',
                 'ability = ' + json.dumps(mon['ability'], ensure_ascii=False),
                 'moves = ' + json.dumps(mon['moves'], ensure_ascii=False),
                 'stats = ' + json.dumps(mon['stats']),
                 f'nature = {mon["nature"]}',
                 'ivs = ' + json.dumps(mon['ivs']),
                 'evs = ' + json.dumps(mon['evs'])]
        if mon.get('item'):
            parts.insert(3, 'item = ' + json.dumps(mon['item'], ensure_ascii=False))
        return '{ ' + ', '.join(parts) + ' }'
    return '[' + ', '.join(inline_mon(mon) for mon in team) + ']'


def inline_bag(bag: list[dict]) -> str:
    return '[' + ', '.join('{ name = ' + json.dumps(item['name']) + f', count = {item["count"]} }}'
                          for item in bag) + ']'


def bracket_end(text: str, start: int) -> int:
    pairs = {'[': ']', '{': '}'}
    stack = []
    quoted = False
    escaped = False
    for index in range(start, len(text)):
        char = text[index]
        if quoted:
            if escaped:
                escaped = False
            elif char == '\\':
                escaped = True
            elif char == '"':
                quoted = False
        elif char == '"':
            quoted = True
        elif char in pairs:
            stack.append(pairs[char])
        elif stack and char == stack[-1]:
            stack.pop()
            if not stack:
                return index + 1
    raise ValueError('Unbalanced catalog value')


def replace_inline_value(text: str, field: str, replacement: str) -> str:
    marker = field + ' = '
    start = text.find(marker)
    if start < 0:
        raise ValueError(f'Missing inline {field}')
    value_start = start + len(marker)
    value_end = bracket_end(text, value_start)
    return text[:value_start] + replacement + text[value_end:]


def entry_sections(text: str) -> list[str]:
    parts = text.split('[[stages.entries]]')
    return [parts[0]] + ['[[stages.entries]]' + part for part in parts[1:]]


def entry_id(section: str) -> str | None:
    match = re.search(r'^id = "([^"]+)"$', section, re.M)
    return match.group(1) if match else None


def update_battle(section: str, mapping: dict, catalog: dict) -> tuple[str, list[str]]:
    issues = []
    assert catalog['name'] == mapping['name'] and catalog['location'] == mapping['location']
    verify_format(mapping['trainers'], catalog)
    if set(catalog.get('starter_teams', {})) != set(mapping.get('starter_trainers', {})):
        raise ValueError(f'{mapping["entry"]}: missing starter variant source mapping')
    team, bag = combined_team(mapping['trainers'], catalog.get('participants', []))
    if catalog['team'] != team:
        issues.append(f'{mapping["entry"]}: team differs from ROM')
        section = replace_inline_value(section, 'team', inline_team(team))
    if catalog.get('bag_items', []) != bag:
        issues.append(f'{mapping["entry"]}: battle items differ from ROM')
        bag_line = 'bag_items = ' + inline_bag(bag)
        if re.search(r'^bag_items = ', section, re.M):
            section = re.sub(r'^bag_items = .*$', bag_line if bag else '', section, count=1, flags=re.M)
        elif bag:
            section = section.replace('sprite = ', bag_line + '\nsprite = ', 1)
    for starter, refs in mapping.get('starter_trainers', {}).items():
        variant = catalog['starter_teams'][starter]
        generated, variant_bag = combined_team(refs, [])
        if variant_bag != bag:
            raise ValueError(f'{mapping["entry"]} ({starter}) has different battle items')
        if variant['team'] != generated:
            issues.append(f'{mapping["entry"]} ({starter}): team differs from ROM')
            pattern = r'(\[stages\.entries\.starter_teams\."' + re.escape(starter) + r'"\]\n)team = \[.*$'
            section, count = re.subn(pattern, r'\1team = ' + inline_team(generated), section, count=1, flags=re.M)
            assert count == 1
    return section, issues


def top_level_objects(array: str) -> list[tuple[int, int]]:
    result = []
    depth = 0
    quoted = False
    escaped = False
    start = None
    for index, char in enumerate(array):
        if quoted:
            if escaped:
                escaped = False
            elif char == '\\':
                escaped = True
            elif char == '"':
                quoted = False
            continue
        if char == '"':
            quoted = True
        elif char == '{':
            if depth == 0:
                start = index
            depth += 1
        elif char == '}':
            depth -= 1
            if depth == 0:
                result.append((start, index + 1))
    if depth:
        raise ValueError('Unbalanced trainer array')
    return result


def update_area_lock(section: str, mappings: list[dict], catalog: dict) -> tuple[str, list[str]]:
    issues = []
    parts = section.split('[[stages.entries.steps]]')
    step_sections = [parts[0]] + ['[[stages.entries.steps]]' + part for part in parts[1:]]
    by_step = {}
    for mapping in mappings:
        by_step.setdefault(mapping['step'], []).append(mapping)
    for step_index, step_mappings in by_step.items():
        step = catalog['steps'][step_index]
        text = step_sections[step_index + 1]
        match = re.search(r'\btrainers = \[', text)
        if not match:
            raise ValueError(f'Missing trainers in {catalog["id"]} step {step_index}')
        start = match.end() - 1
        end = bracket_end(text, start)
        array = text[start:end]
        spans = top_level_objects(array)
        if len(spans) != len(step['trainers']):
            raise ValueError(f'Trainer count mismatch in {catalog["id"]} step {step_index}')
        for mapping in sorted(step_mappings, key=lambda row: row['index'], reverse=True):
            index = mapping['index']
            original = step['trainers'][index]
            assert original['name'] == mapping['name'] and original['location'] == mapping['location']
            verify_format(mapping['trainers'], original)
            if set(original.get('starter_teams', {})) != set(mapping.get('starter_trainers', {})):
                raise ValueError(f'{catalog["id"]} / {mapping["name"]}: missing starter variant source mapping')
            generated, bag = combined_team(mapping['trainers'], original.get('participants', []))
            participants = list(original.get('participants', []))
            if len(mapping['trainers']) > 1:
                participants = []
                for participant, ref in zip(original['participants'], mapping['trainers']):
                    _, participant_bag = exact_trainer(ref)
                    updated = dict(participant)
                    if participant_bag:
                        updated['bag_items'] = participant_bag
                    else:
                        updated.pop('bag_items', None)
                    participants.append(updated)
            variants = dict(original.get('starter_teams', {}))
            for starter, refs in mapping.get('starter_trainers', {}).items():
                previous = variants[starter]
                team, variant_bag = combined_team(refs, [])
                if variant_bag != bag:
                    raise ValueError(f'{catalog["id"]} / {mapping["name"]} ({starter}): battle items differ')
                if (previous['team'] if isinstance(previous, dict) else previous) != team:
                    issues.append(f'{catalog["id"]} / {mapping["name"]} ({starter}): team differs from ROM')
                    variants[starter] = (dict(previous, team=team) if isinstance(previous, dict) else team)
            if (original['team'] == generated and original.get('bag_items', []) == bag
                    and original.get('participants', []) == participants
                    and variants == original.get('starter_teams', {})):
                continue
            left, right = spans[index]
            trainer = array[left:right]
            if original['team'] != generated:
                issues.append(f'{catalog["id"]} / {mapping["name"]}: team differs from ROM')
                trainer = replace_inline_value(trainer, 'team', inline_team(generated))
            if original.get('bag_items', []) != bag:
                issues.append(f'{catalog["id"]} / {mapping["name"]}: battle items differ from ROM')
                if 'bag_items = [' in trainer:
                    trainer = replace_inline_value(trainer, 'bag_items', inline_bag(bag))
                elif bag:
                    trainer = trainer[:-1] + ', bag_items = ' + inline_bag(bag) + ' }'
            if original.get('participants', []) != participants:
                issues.append(f'{catalog["id"]} / {mapping["name"]}: participant battle items differ from ROM')
                trainer = replace_inline_value(trainer, 'participants', inline(participants))
            if variants != original.get('starter_teams', {}):
                trainer = replace_inline_value(trainer, 'starter_teams', inline(variants))
            array = array[:left] + trainer + array[right:]
        step_sections[step_index + 1] = text[:start] + array + text[end:]
    return '[[stages.entries.steps]]'.join(part.removeprefix('[[stages.entries.steps]]')
                                                  for part in step_sections), issues


def main() -> int:
    original = CATALOG_PATH.read_text()
    catalog = tomllib.loads(original)
    entries = {entry['id']: entry for stage in catalog['stages'] for entry in stage['entries']}
    mapped = [(row['entry'], row.get('step'), row.get('index')) for row in MAPPING]
    if len(mapped) != len(set(mapped)):
        raise ValueError('Duplicate trainer source mapping')
    for stage in catalog['stages']:
        for entry in stage['entries']:
            if entry['type'] == 'battle':
                expected = (entry['id'], None, None)
                if expected not in mapped:
                    raise ValueError(f'Missing trainer source mapping: {expected}')
            elif entry['type'] in ('area_lock', 'side_area'):
                for step_index, step in enumerate(entry.get('steps', [])):
                    for trainer_index, _ in enumerate(step.get('trainers', [])):
                        expected = (entry['id'], step_index, trainer_index)
                        if expected not in mapped:
                            raise ValueError(f'Missing trainer source mapping: {expected}')
    mapped_ids = {'TRAINER_' + ref['source'].upper()
                  for row in MAPPING
                  for ref in row['trainers']}
    for map_name in SOURCE_MAP['complete_maps']:
        event_path = ARGS.decomp / 'res/field/maps' / map_name / 'events.json'
        events = json.loads(event_path.read_text())
        map_ids = {obj['trainer']['id'] for obj in events['object_events']
                   if 'trainer' in obj}
        missing_ids = sorted(map_ids - mapped_ids)
        if missing_ids:
            raise ValueError(f'Unmapped trainers in {map_name}: {missing_ids}')
    sections = entry_sections(original)
    indexed = {entry_id(section): index for index, section in enumerate(sections) if entry_id(section)}
    by_entry = {}
    for mapping in MAPPING:
        by_entry.setdefault(mapping['entry'], []).append(mapping)
    issues = []
    for name, mappings in by_entry.items():
        section = sections[indexed[name]]
        entry = entries[name]
        if entry['type'] == 'battle':
            assert len(mappings) == 1 and mappings[0]['kind'] == 'battle'
            section, found = update_battle(section, mappings[0], entry)
        else:
            assert all(mapping['kind'] == 'trainer' for mapping in mappings)
            section, found = update_area_lock(section, mappings, entry)
        issues.extend(found)
        sections[indexed[name]] = section
    result = ''.join(sections)
    tomllib.loads(result)
    print(f'Checked {len(MAPPING)} Platinum catalog trainer records across '
          f'{len(SOURCE_MAP["complete_maps"])} field maps; mismatches: {len(issues)}')
    for issue in issues[:30]:
        print(issue)
    if ARGS.write and result != original:
        CATALOG_PATH.write_text(result)
    return 1 if issues and not ARGS.write else 0


if __name__ == '__main__':
    sys.exit(main())
