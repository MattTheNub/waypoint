"""Regenerate Black 2/White 2 trainer calculator fields from matching backups.

The trainer, personal, learnset, and PWT archives match between the two
English backups. Their battle placement and version-specific story paths
use separate source-ID maps and matching backups. Requires ndspy, the
generated symbol tables, and event maps from fuddlesworth/pokebw2. Without
--write, audit the catalog and the listed maps' trainer actors.
"""

import argparse
from collections import Counter
import json
from pathlib import Path
import re
import struct
import tomllib

from ndspy.narc import NARC
from ndspy.rom import NintendoDSRom


PARSER = argparse.ArgumentParser(description=__doc__)
PARSER.add_argument('--rom', required=True, type=Path, help='Matching English Pokémon Black 2 or White 2 .nds backup')
PARSER.add_argument('--symbols', required=True, type=Path,
                    help='pokebw2 generated/ directory containing trainers, moves, items and abilities')
PARSER.add_argument('--events', required=True, type=Path, help='pokebw2 res/field/events directory')
PARSER.add_argument('--game', choices=('black-2', 'white-2'), required=True)
PARSER.add_argument('--write', action='store_true', help='Write ROM-backed fields after validating coverage')
ARGS = PARSER.parse_args()
ROOT = Path(__file__).resolve().parent
GAME_PATH = ROOT / f'games/{ARGS.game}.toml'
GAME = tomllib.loads(GAME_PATH.read_text())
MAP = json.loads((ROOT / f'trainer_sources/{ARGS.game}.json').read_text())
assert MAP['game'] == MAP['source_rom'] == ARGS.game
ROM = NintendoDSRom.fromFile(str(ARGS.rom))
expected_code = {'black-2': b'IREO', 'white-2': b'IRDO'}[ARGS.game]
if bytes(ROM.idCode) != expected_code:
    PARSER.error(f'Expected {expected_code.decode()} for {ARGS.game}, got {bytes(ROM.idCode)!r}')
HEADERS = NARC(ROM.getFileByName('a/0/9/1')).files
PARTIES = NARC(ROM.getFileByName('a/0/9/2')).files
PERSONAL = NARC(ROM.getFileByName('a/0/1/6')).files
LEARNSETS = NARC(ROM.getFileByName('a/0/1/8')).files
PWT_TRAINERS = NARC(ROM.getFileByName('a/2/4/9')).files
PWT_SINGLE_SETS = NARC(ROM.getFileByName('a/2/4/8')).files
PWT_SETS = NARC(ROM.getFileByName('a/2/5/0')).files
PWT_TABLE = NARC(ROM.getFileByName('a/2/4/7')).files[0]


def symbols(name, prefix):
    lines = (ARGS.symbols / (name + '.txt')).read_text().splitlines()[1:]
    result = [line.split(' = ')[0] for line in lines if line.strip() and not line.startswith('#')]
    assert all(value.startswith(prefix) for value in result)
    return result


TRAINERS = symbols('trainers', 'TRAINER_')
MOVES = symbols('moves', 'MOVE_')
ITEMS = symbols('items', 'ITEM_')
ABILITIES = symbols('abilities', 'ABILITY_')
assert len(TRAINERS) == len(HEADERS) == len(PARTIES)
assert len(PERSONAL) > 649 and len(LEARNSETS) > 649


def key(value):
    normalized = re.sub('[^A-Z0-9]', '', value.upper().replace('FAINT', 'FEINT'))
    return normalized.replace('VICEGRIP', 'VISEGRIP').replace('HIJUMP', 'HIGHJUMP')


def label(symbol, prefix):
    name = symbol.removeprefix(prefix).replace('_', ' ').title()
    return {'X Sp Atk': 'X Special', 'X Defense': 'X Defend',
            'Will O Wisp': 'Will-O-Wisp', 'U Turn': 'U-turn',
            'Lightningrod': 'Lightning Rod', 'Compoundeyes': 'Compound Eyes'}.get(name, name)


MOVE_NAMES = {key(name): name for name in GAME['moves']}


def move_name(move_id):
    raw = label(MOVES[move_id], 'MOVE_')
    assert key(raw) in MOVE_NAMES, (move_id, raw)
    return MOVE_NAMES[key(raw)]


def personal(species_id, form):
    info = PERSONAL[species_id]
    if form:
        first = struct.unpack_from('<H', info, 28)[0]
        if first:
            info = PERSONAL[first + form - 1]
    return info


def level_moves(species_id, form, level):
    info = PERSONAL[species_id]
    first = struct.unpack_from('<H', info, 28)[0]
    learnset_id = first + form - 1 if form and first else species_id
    moves = []
    source = LEARNSETS[learnset_id]
    for offset in range(0, len(source), 4):
        move_id, learned_at = struct.unpack_from('<HH', source, offset)
        if move_id == 0xFFFF:
            break
        if learned_at <= level:
            move = move_name(move_id)
            if move not in moves:
                moves.append(move)
                moves = moves[-4:]
    assert moves, (species_id, form, level)
    return moves


def stats(base, level, nature, iv):
    up, down = [1, 2, 5, 3, 4][nature // 5], [1, 2, 5, 3, 4][nature % 5]
    result = []
    for index, value in enumerate(base):
        raw = (2 * value + iv) * level // 100
        if index == 0:
            result.append(raw + level + 10)
        else:
            modifier = 100 + 10 * (index == up) - 10 * (index == down)
            result.append((raw + 5) * modifier // 100)
    return result


def trainer(source_id):
    header, party = HEADERS[source_id], PARTIES[source_id]
    kind, trainer_class, _, count = struct.unpack_from('<4B', header)
    assert kind <= 3 and len(header) == 20
    stride = (8, 16, 10, 18)[kind]
    assert len(party) == count * stride, (source_id, len(party), count, stride)
    low_pid_byte = 0  # Male and female trainer bases 0x88/0x78 are both even.
    result = []
    for slot in range(count):
        offset = slot * stride
        difficulty, gender_ability, level, species_id, form = struct.unpack_from('<BBHHH', party, offset)
        info = personal(species_id, form)
        base = [info[i] for i in (0, 1, 2, 4, 5, 3)]
        gender, ability_slot = gender_ability & 15, gender_ability >> 4
        assert gender <= 2 and ability_slot <= 3, (source_id, slot, gender_ability)
        if gender_ability:
            if gender:
                low_pid_byte = (info[18] + (2 if gender == 1 else -2)) & 0xFF
            if ability_slot == 1:
                low_pid_byte &= ~1
            elif ability_slot == 2:
                low_pid_byte |= 1
        chosen_slot = ability_slot or (2 if low_pid_byte & 1 else 1)
        ability_id = info[23 + chosen_slot] or info[24]
        assert ability_id > 0, (source_id, slot, species_id, form)
        ability = label(ABILITIES[ability_id], 'ABILITY_')
        seed = difficulty + level + species_id + source_id
        number = seed
        for _ in range(trainer_class):
            seed = (0x5D588B656C078965 * seed + 0x269EC3) & 0xFFFFFFFFFFFFFFFF
            number = seed >> 48
        nature = number % 25
        iv = difficulty * 31 // 255
        item_id = struct.unpack_from('<H', party, offset + 8)[0] if kind & 2 else 0
        if kind & 1:
            move_offset = offset + (10 if kind & 2 else 8)
            moves = [move_name(move_id) for move_id in struct.unpack_from('<4H', party, move_offset) if move_id]
        else:
            moves = level_moves(species_id, form, level)
        result.append(dict(species_id=species_id, form=form, level=level,
                           base=base, ability=ability, nature=nature, ivs=[iv] * 6,
                           stats=stats(base, level, nature, iv),
                           item=label(ITEMS[item_id], 'ITEM_') if item_id else None,
                           moves=moves))
    items = Counter(label(ITEMS[item], 'ITEM_') for item in struct.unpack_from('<4H', header, 4) if item)
    bag = [dict(name=name, count=count) for name, count in items.items()]
    return result, bag


def catalog_team(previous, source, level_cap=None):
    assert len(previous) == len(source), (previous, source)
    old_signature = Counter((GAME['pokedex'][mon['species']]['id'], mon['level']) for mon in previous)
    new_signature = Counter((mon['species_id'], min(mon['level'], level_cap) if level_cap else mon['level'])
                            for mon in source)
    assert old_signature == new_signature, (previous, source)
    result = []
    unused = list(previous)
    for mon in source:
        level = min(mon['level'], level_cap) if level_cap else mon['level']
        matches = [old for old in unused if GAME['pokedex'][old['species']]['id'] == mon['species_id']
                   and old['level'] == level]
        assert matches, mon
        old = matches[0]
        unused.remove(old)
        species = old['species']
        if mon['species_id'] == 550:
            species = 'Basculin (Blue Striped)' if mon['form'] == 1 else 'Basculin'
        base = GAME['calc']['species'][species]['stats']
        assert base == mon['base'], (species, mon['form'], base, mon['base'])
        if mon['species_id'] == 550:
            assert mon['form'] == (species == 'Basculin (Blue Striped)')
        new = dict(species=species, level=level, ability=mon['ability'])
        if mon['item']:
            new['item'] = mon['item']
        new['moves'] = mon['moves']
        new['stats'] = stats(base, level, mon['nature'], mon['ivs'][0])
        new['nature'] = mon['nature']
        new['ivs'] = mon['ivs']
        new['evs'] = [0] * 6
        for field in ('aura', 'weight_hg'):
            if field in old:
                new[field] = old[field]
        result.append(new)
    return result


def source_team(source_ids):
    ids = source_ids if isinstance(source_ids, list) else [source_ids]
    teams, bags = zip(*(trainer(source_id) for source_id in ids))
    bag = Counter()
    for rows in bags:
        for item in rows:
            bag[item['name']] += item['count']
    return [mon for team in teams for mon in team], [dict(name=name, count=count) for name, count in bag.items()]


def pwt_team(previous, trainer_id, level):
    """Read the compulsory first Driftveil tournament from its facility archives.

    BattleInst_LoadTrainerData adds one to the entrant's trainer ID. The lead
    comes from the single-set archive; the other two sets are drawn from the
    remaining pool. All three pool members are used in this tournament.
    """
    assert trainer_id in (56, 57)
    _, _, _, _, _, _, _, iv_and_rank, _, _, _, special = struct.unpack_from(
        '<BBHBBBBBBHHH', PWT_TABLE, 16 * trainer_id)
    iv = iv_and_rank >> 3
    assert iv == 12 and special == 1, (trainer_id, iv, special)
    source_id = trainer_id + 1
    pool = list(struct.unpack(f'<{len(PWT_TRAINERS[source_id]) // 2}H', PWT_TRAINERS[source_id]))
    single = struct.unpack('<3H', PWT_SINGLE_SETS[source_id])
    assert pool[1] == 3 and single[1] == 1 and single[2] in pool[2:]
    file_ids = [single[2], *(file_id for file_id in pool[2:] if file_id != single[2])]
    assert len(file_ids) == len(previous) == 3
    records = []
    for file_id in file_ids:
        species_id, *rest = struct.unpack('<5HBBHH', PWT_SETS[file_id])
        move_ids, ev_flags, nature, item_id, form = rest[:4], rest[4], rest[5], rest[6], rest[7]
        assert ev_flags == 0 and nature <= 24
        info = personal(species_id, form)
        base = [info[i] for i in (0, 1, 2, 4, 5, 3)]
        choices = [label(ABILITIES[ability_id], 'ABILITY_') for ability_id in dict.fromkeys(
            (info[24], info[25])) if ability_id]
        assert choices
        records.append(dict(species_id=species_id, form=form, level=level, base=base,
                            moves=[move_name(move_id) for move_id in move_ids if move_id],
                            nature=nature, ivs=[iv] * 6, evs=[0] * 6,
                            stats=stats(base, level, nature, iv),
                            item=label(ITEMS[item_id], 'ITEM_') if item_id else None,
                            abilities=choices))
    assert GAME['pokedex'][previous[0]['species']]['id'] == records[0]['species_id']
    records[1:] = sorted(records[1:], key=lambda mon: next(
        i for i, old in enumerate(previous) if GAME['pokedex'][old['species']]['id'] == mon['species_id']))
    assert Counter((GAME['pokedex'][mon['species']]['id'], mon['level']) for mon in previous) == Counter(
        (mon['species_id'], mon['level']) for mon in records)
    result = []
    for old, mon in zip(previous, records):
        new = dict(species=old['species'], level=level)
        if len(mon['abilities']) == 1:
            new['ability'] = mon['abilities'][0]
        else:
            new['ability_choices'] = mon['abilities']
        if mon['item']:
            new['item'] = mon['item']
        for field in ('moves', 'stats', 'nature', 'ivs', 'evs'):
            new[field] = mon[field]
        result.append(new)
    return result


def inline(value):
    if isinstance(value, str):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, bool):
        return str(value).lower()
    if isinstance(value, int):
        return str(value)
    if isinstance(value, list):
        return '[' + ', '.join(inline(item) for item in value) + ']'
    if isinstance(value, dict):
        return '{ ' + ', '.join((name if re.fullmatch('[A-Za-z0-9_-]+', name) else inline(name))
                                + ' = ' + inline(item) for name, item in value.items()) + ' }'
    raise TypeError((type(value), value))


def entry_span(lines, entry_id):
    ids = [i for i, line in enumerate(lines) if line == f'id = "{entry_id}"\n']
    assert len(ids) == 1, (entry_id, ids)
    start = next(i for i in range(ids[0], -1, -1) if lines[i] == '[[stages.entries]]\n')
    end = next((i for i in range(start + 1, len(lines)) if lines[i] == '[[stages.entries]]\n'), len(lines))
    return start, end


def replace_team(lines, index, team):
    if lines[index] == 'team = [\n':
        end = next(i for i in range(index + 1, len(lines)) if lines[i] == ']\n')
        lines[index:end + 1] = ['team = ' + inline(team) + '\n']
    else:
        lines[index] = 'team = ' + inline(team) + '\n'


def update_standalone(lines, row, record, variants):
    start, end = entry_span(lines, row['entry'])
    format_line = next((i for i in range(start, end) if lines[i].startswith('format = ')), None)
    if 'format' in record:
        value = 'format = ' + inline(record['format']) + '\n'
        if format_line is None:
            type_line = next(i for i in range(start, end) if lines[i].startswith('type = '))
            lines.insert(type_line + 1, value)
        else:
            lines[format_line] = value
    elif format_line is not None:
        lines.pop(format_line)
    start, end = entry_span(lines, row['entry'])
    inline_variants = next((i for i in range(start, end) if lines[i].startswith('starter_teams = ')), None)
    if inline_variants is not None and variants:
        updated = dict(record['starter_teams'])
        for starter, team in variants.items():
            value = updated[starter]
            updated[starter] = dict(value, team=team) if isinstance(value, dict) else team
        lines[inline_variants] = 'starter_teams = ' + inline(updated) + '\n'
    else:
        for starter, team in variants.items():
            start, end = entry_span(lines, row['entry'])
            heading = f'[stages.entries.starter_teams.{inline(starter)}]\n'
            begin = next((i for i in range(start, end) if lines[i] == heading), None)
            assert begin is not None, (row, heading)
            index = next(i for i in range(begin + 1, end) if lines[i].startswith('team = '))
            replace_team(lines, index, team)
    if 'team' not in record:
        return
    start, end = entry_span(lines, row['entry'])
    index = next(i for i in range(start, end) if lines[i].startswith('team = '))
    replace_team(lines, index, record['team'])
    start, end = entry_span(lines, row['entry'])
    positions = [i for i in range(start, end) if lines[i].startswith('bag_items = ')]
    assert len(positions) <= 1
    if record.get('bag_items'):
        value = 'bag_items = ' + inline(record['bag_items']) + '\n'
        if positions:
            lines[positions[0]] = value
        else:
            lines.insert(index + 1, value)
    elif positions:
        lines.pop(positions[0])


def update_route_trainer(lines, row, record):
    start, end = entry_span(lines, row['entry'])
    steps = [i for i in range(start, end) if lines[i] == '[[stages.entries.steps]]\n']
    begin = steps[row['step']]
    stop = steps[row['step'] + 1] if row['step'] + 1 < len(steps) else end
    trainers = next(i for i in range(begin, stop) if lines[i] == 'trainers = [\n')
    trainer_lines = []
    for index in range(trainers + 1, stop):
        if lines[index] == ']\n':
            break
        if lines[index].lstrip().startswith('{ '):
            trainer_lines.append(index)
    assert len(trainer_lines) > row['index'], row
    lines[trainer_lines[row['index']]] = '  ' + inline(record) + ',\n'


def catalog_entry(row):
    entry = next(e for stage in GAME['stages'] for e in stage['entries'] if e['id'] == row['entry'])
    return entry if row['step'] is None else entry['steps'][row['step']]['trainers'][row['index']]


def check_field_trainers():
    source_ids = set()
    for row in MAP['entries']:
        for source in [row.get('source'), *row.get('starter_sources', {}).values()]:
            if isinstance(source, list):
                source_ids.update(source)
            elif source is not None:
                source_ids.add(source)
    mapped_symbols = {TRAINERS[source_id] for source_id in source_ids}
    missing = []
    for map_name in MAP['trainer_event_maps']:
        path = ARGS.events / f'{map_name}.json'
        for npc in json.loads(path.read_text())['npcs']:
            script = npc['script']
            if isinstance(script, dict) and 'trainer' in script:
                symbol = script['trainer']
                if symbol not in mapped_symbols:
                    missing.append(f'{map_name} / {symbol}')
    if missing:
        raise SystemExit('Unmapped field trainers:\n' + '\n'.join(missing))


def main():
    all_battles = set()
    for stage in GAME['stages']:
        for entry in stage['entries']:
            if entry['type'] == 'battle':
                all_battles.add((entry['id'], None, None))
            elif entry['type'] in ('area_lock', 'side_area'):
                for step_index, step in enumerate(entry['steps']):
                    for index, _ in enumerate(step.get('trainers', [])):
                        all_battles.add((entry['id'], step_index, index))
    mapped = {(row['entry'], row['step'], row['index']) for row in MAP['entries']}
    assert len(mapped) == len(MAP['entries']), 'Duplicate mapped catalog battles'
    if mapped != all_battles:
        raise SystemExit(f'Unmapped battles: {sorted(all_battles - mapped, key=str)}; '
                         f'obsolete mappings: {sorted(mapped - all_battles, key=str)}')
    check_field_trainers()
    lines = GAME_PATH.read_text().splitlines(keepends=True)
    changed = 0
    for row in MAP['entries']:
        old = catalog_entry(row)
        record = dict(old)
        variants = {}
        if 'source' in row:
            source, bag = source_team(row['source'])
            record['team'] = catalog_team(old['team'], source, row.get('level_cap'))
            record['bag_items'] = bag
            if isinstance(row['source'], list):
                participants = old['participants']
                assert len(participants) == len(row['source']) == 2
                start = 0
                for participant, source_id in zip(participants, row['source'], strict=True):
                    party, items = trainer(source_id)
                    end = start + len(party)
                    assert participant['slots'] == list(range(start, end)), (row, participant)
                    assert participant.get('bag_items', []) == items, (row, participant)
                    start = end
            else:
                battle_format = (None, 'double', 'triple', 'rotation')[HEADERS[row['source']][2]]
                if battle_format:
                    record['format'] = battle_format
                else:
                    record.pop('format', None)
        elif 'pwt_source' in row:
            record['team'] = pwt_team(old['team'], row['pwt_source'], row['level_cap'])
        for starter, source_ids in row.get('starter_sources', {}).items():
            previous = old['starter_teams'][starter]
            previous = previous['team'] if isinstance(previous, dict) else previous
            source, _ = source_team(source_ids)
            variants[starter] = catalog_team(previous, source, row.get('level_cap'))
        if row['step'] is None:
            update_standalone(lines, row, record, variants)
        else:
            if variants:
                record['starter_teams'] = variants
            if not record.get('bag_items'):
                record.pop('bag_items', None)
            update_route_trainer(lines, row, record)
        changed += old['team'] != record['team'] or old.get('format') != record.get('format') or any(
            (old['starter_teams'][starter]['team'] if isinstance(old['starter_teams'][starter], dict)
             else old['starter_teams'][starter]) != team for starter, team in variants.items())
    result = ''.join(lines)
    if ARGS.write:
        GAME_PATH.write_text(result)
    elif result != GAME_PATH.read_text():
        raise SystemExit(f'{ARGS.game} differs from ROM in {changed} mapped battles; rerun with --write')
    print(f'{ARGS.game}: {len(mapped)} mapped battles, {changed} changed, 0 unmapped')


if __name__ == '__main__':
    main()
