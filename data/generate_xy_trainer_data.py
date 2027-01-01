"""Audit or regenerate trainer teams from a matching game backup.

Requires pyctr and a local plaintext X or Y backup. The common trainer ID
mapping is in trainer_sources/x.json. The Gen 6 trainer record layout
follows pk3DS TrainerData6.cs. The trainer personality routines were verified
against the original X and Y executables. With an X backup, --y-reference checks the Y export's
exposed fields but cannot verify Y natures or default ability slots.
Use --compare-rom with backups of both editions to compare source records.
"""

import argparse
from collections import Counter
from itertools import zip_longest
import json
import re
import struct
import tomllib
from pathlib import Path

from pyctr.fileio import SubsectionIO
from pyctr.type.exefs import ExeFSReader
from pyctr.type.romfs import RomFSReader

ROOT = Path(__file__).resolve().parent
PARSER = argparse.ArgumentParser(description=__doc__)
PARSER.add_argument('--rom', required=True, type=Path, help='Plaintext Pokémon X or Y .cxi backup')
PARSER.add_argument('--game', choices=('x', 'y'), default='x')
PARSER.add_argument('--y-reference', type=Path, help='Compare against a PokéFeur Pokémon Y trainer export')
PARSER.add_argument('--compare-rom', type=Path, help='Compare the two versions’ original game data')
PARSER.add_argument('--write', action='store_true', help='Update the catalog (default: audit only)')
ARGS = PARSER.parse_args()
if ARGS.y_reference and ARGS.game != 'y':
    PARSER.error('--y-reference requires --game y')
if ARGS.compare_rom and (ARGS.y_reference or ARGS.write):
    PARSER.error('--compare-rom is a read-only comparison of backups')
GAME_PATH = ROOT / f'games/{ARGS.game}.toml'
GAME = tomllib.loads(GAME_PATH.read_text())
CALC = tomllib.loads((ROOT / 'calc/usum.toml').read_text())
OVERRIDES = tomllib.loads((ROOT / 'calc/xy-overrides.toml').read_text())
SOURCES = json.loads((ROOT / 'trainer_sources/x.json').read_text())
assert SOURCES['game'] == 'x' and GAME['id'] == ARGS.game
for species, fields in OVERRIDES['species'].items():
    CALC['species'][species].update(fields)
CALC['species'].update(OVERRIDES.get('forms', {}))
TYPE_NAMES = ('Normal', 'Fighting', 'Flying', 'Poison', 'Ground', 'Rock', 'Bug', 'Ghost',
              'Steel', 'Fire', 'Water', 'Grass', 'Electric', 'Psychic', 'Ice', 'Dragon',
              'Dark', 'Fairy')


def garc_entries(blob):
    fato = struct.unpack_from('<I', blob, 4)[0]
    count = struct.unpack_from('<H', blob, fato + 8)[0]
    fatb = fato + struct.unpack_from('<I', blob, fato + 4)[0]
    data = struct.unpack_from('<I', blob, 0x10)[0]
    for index in range(count):
        offset = struct.unpack_from('<I', blob, fato + 12 + index * 4)[0]
        bits, start, end, length = struct.unpack_from('<IIII', blob, fatb + 12 + offset)
        assert bits == 1 and end - start >= length
        yield blob[data + start:data + start + length]


def decompress_lz11(blob):
    if blob[0] != 0x11:
        return blob
    size = int.from_bytes(blob[1:4], 'little')
    cursor = 4
    if size == 0:
        size, = struct.unpack_from('<I', blob, cursor)
        cursor += 4
    output = bytearray()
    while len(output) < size:
        flags = blob[cursor]
        cursor += 1
        for bit in range(7, -1, -1):
            first = blob[cursor]
            cursor += 1
            if not flags & (1 << bit):
                output.append(first)
            else:
                length = first >> 4
                if length < 2:
                    extra = blob[cursor]
                    cursor += 1
                    if length == 0:
                        length = ((first & 15) << 4 | extra >> 4) + 17
                    else:
                        middle = blob[cursor]
                        cursor += 1
                        length = ((first & 15) << 12 | extra << 4 | middle >> 4) + 273
                        extra = middle
                    first = extra
                else:
                    length += 1
                distance = ((first & 15) << 8 | blob[cursor]) + 1
                cursor += 1
                for _ in range(length):
                    output.append(output[-distance])
            if len(output) >= size:
                break
    assert len(output) == size, 'Invalid LZ11 output size'
    return bytes(output)


class TinyMT:
    """Gen 6 trainer personality generator, translated from TingleyWJ/pk3DS."""

    MASK = 0xFFFFFFFF
    MAT1 = 0x8F7011EE
    MAT2 = 0xFC78FF1F
    TMAT = 0x3793FDFF

    def __init__(self, seed):
        self.state = [seed, self.MAT1, self.MAT2, self.TMAT]
        for index in range(1, 8):
            value = self.state[(index - 1) & 3]
            self.state[index & 3] ^= (1812433253 * (value ^ (value >> 30)) + index) & self.MASK
        if self.state == [0x7FFFFFFF, 0, 0, 0]:
            self.state = [0x7FFFFFFF] * 4
        for _ in range(8):
            self.next_state()

    def next_state(self):
        state = self.state
        x = (state[0] & 0x7FFFFFFF) ^ state[1] ^ state[2]
        x ^= (x << 1) & self.MASK
        y = state[3] ^ ((state[3] >> 1) ^ x)
        self.state = [state[1], state[2], (x ^ (y << 10)) & self.MASK, y & self.MASK]
        if y & 1:
            self.state[1] ^= self.MAT1
            self.state[2] ^= self.MAT2

    def next(self):
        self.next_state()
        t0 = self.state[3]
        t1 = (self.state[0] + (self.state[2] >> 8)) & self.MASK
        return (t0 ^ t1 ^ (self.TMAT if t1 & 1 else 0)) & self.MASK


def personality(species, level, raw_iv, trainer_class):
    # Verified against the matching party constructor at 0x4289F8 in the
    # X and Y executables. It seeds TinyMT with species + level + the raw
    # IV byte, skips trainer-class draws, then uses the next value for
    # both the nature (value >> 8) % 25 and default ability slot (bit 16).
    rng = TinyMT(species + level + raw_iv)
    for _ in range(trainer_class):
        rng.next()
    return rng.next()


PRODUCT_CODES = {'x': b'CTR-P-EKJA', 'y': b'CTR-P-EK2A'}


def read_backup(path, expected_game, *, allow_x_reference=False, include_code=False):
    with path.open('rb') as backup:
        header = backup.read(0x200)
        if len(header) != 0x200 or header[0x100:0x104] != b'NCCH' or not header[0x18F] & 4:
            PARSER.error(f'{path.name}: expected a plaintext NCCH backup')
        product_code = header[0x150:0x160].rstrip(b'\0')
        x_reference = product_code == PRODUCT_CODES['x'] and allow_x_reference
        if product_code != PRODUCT_CODES[expected_game] and not x_reference:
            PARSER.error(f'{path.name}: expected a Pokémon {expected_game.upper()} backup '
                         f'({PRODUCT_CODES[expected_game].decode()})')

        def section(offset, name):
            start, length = struct.unpack_from('<II', header, offset)
            if not start or not length or (start + length) * 0x200 > path.stat().st_size:
                PARSER.error(f'{path.name}: {name} is missing or extends past the backup')
            return SubsectionIO(backup, start * 0x200, length * 0x200)

        with RomFSReader(section(0x1B0, 'RomFS')) as romfs:
            archives = {}
            for kind, name in SOURCES['archives'].items():
                with romfs.open(name) as source:
                    archives[kind] = list(garc_entries(source.read()))
        code = None
        if include_code:
            with ExeFSReader(section(0x1A0, 'ExeFS')) as exefs, exefs.open('.code') as source:
                code = source.read()
        return product_code, archives, code


product_code, archives, executable = read_backup(
    ARGS.rom, ARGS.game, allow_x_reference=ARGS.y_reference is not None,
    include_code=ARGS.compare_rom is not None)
comparison_only = ARGS.game == 'y' and product_code == PRODUCT_CODES['x']
if comparison_only and ARGS.write:
    PARSER.error('Updating Pokémon Y requires a Pokémon Y backup with the full trainer bytes')

HEADERS = archives['trainer_headers']
PARTIES = archives['trainer_parties']
PERSONAL = archives['personal']
LEARNSETS = archives['learnsets']
assert len(HEADERS) == len(PARTIES)

if ARGS.y_reference:
    text = ARGS.y_reference.read_text()
    if not text.lstrip().startswith('{'):
        text = text.split(' = ', 2)[2].rstrip(' ;\n')
    Y_REFERENCE = json.loads(text)
    assert Y_REFERENCE['meta']['game'] == 'y'
    assert Y_REFERENCE['meta']['productCode'] == 'CTR-P-EK2A'
    Y_TRAINERS = {row['trainerId']: row for row in Y_REFERENCE['trainers']}
else:
    Y_TRAINERS = None


def source_ids(value):
    return value if isinstance(value, list) else [value]


def mapped_trainer_ids():
    ids = set()
    for row in SOURCES['entries']:
        if 'source' in row:
            ids.update(source_ids(row['source']))
        ids.update(row.get('starter_sources', {}).values())
        for starters in row.get('opponent_sources', {}).values():
            ids.update(starters.values())
    return ids


def verify_overworld_trainers():
    # Encdata includes the packed zone files followed by the master zone table.
    # The zone entity layout is documented in pk3DS OWSEStructs.cs.
    *zones, master = archives['zones']
    assert len(decompress_lz11(master)) == 0x38 * len(zones), 'Invalid master zone table'
    trainer_zones = {}
    for zone_id, packed in enumerate(zones):
        zone = decompress_lz11(packed)
        assert zone[:2] == b'ZO', (zone_id, 'Invalid zone header')
        entities_start, entities_end = struct.unpack_from('<2I', zone, 8)
        entities = zone[entities_start:entities_end]
        furniture_count, npc_count = entities[4:6]
        npc_start = 12 + furniture_count * 0x14
        assert npc_start + npc_count * 0x30 <= len(entities), zone_id
        for index in range(npc_count):
            script, = struct.unpack_from('<H', entities, npc_start + index * 0x30 + 0x0A)
            # Ordinary field-trainer NPCs dispatch through 3000 + trainer ID.
            # Custom story scripts need separate walkthrough verification.
            if 3000 <= script < 3000 + len(HEADERS):
                trainer_zones.setdefault(script - 3000, set()).add(zone_id)
    exclusions = {int(key) for key in SOURCES['postgame_field_trainers']}
    unmapped = trainer_zones.keys() - mapped_trainer_ids()
    assert unmapped == exclusions, (
        'Unmapped overworld trainers', {key: trainer_zones[key] for key in unmapped - exclusions},
        'Stale postgame exclusions', exclusions - unmapped)
    print(f'Backup field-event coverage: {len(trainer_zones) - len(exclusions)} mapped trainer IDs')


def source_team(value):
    team = []
    for trainer_id in source_ids(value):
        header, party = HEADERS[trainer_id], PARTIES[trainer_id]
        assert len(header) == 20 and header[3] > 0, trainer_id
        flags, trainer_class, count = header[0], header[1], header[3]
        assert flags & ~3 == 0 and len(party) % count == 0, trainer_id
        record_size = 8 + (2 if flags & 2 else 0) + (8 if flags & 1 else 0)
        assert len(party) == record_size * count, (trainer_id, len(party), record_size, count)
        for slot in range(count):
            record = party[record_size * slot:record_size * (slot + 1)]
            raw_iv, ability_slot = record[0], record[1] >> 4
            level, species_id, form = struct.unpack_from('<HHH', record, 2)
            assert 0 <= ability_slot <= 3 and 1 <= level <= 100
            item_id = struct.unpack_from('<H', record, 8)[0] if flags & 2 else 0
            if flags & 1:
                move_offset = 8 + (2 if flags & 2 else 0)
                move_ids = struct.unpack_from('<4H', record, move_offset)
                moves = [CALC['move_names'][move_id] for move_id in move_ids if move_id]
            else:
                if form:
                    first = struct.unpack_from('<H', PERSONAL[species_id], 0x1C)[0]
                    learnset_index = first + form - 1 if first else species_id
                else:
                    learnset_index = species_id
                move_ids = []
                learnset = LEARNSETS[learnset_index]
                for offset in range(0, len(learnset), 4):
                    move_id, learned_at = struct.unpack_from('<HH', learnset, offset)
                    if move_id == 0xFFFF:
                        break
                    if learned_at <= level:
                        if move_id not in move_ids:
                            move_ids.append(move_id)
                            move_ids = move_ids[-4:]
                moves = [CALC['move_names'][move_id] for move_id in move_ids]
            personal_rand = personality(species_id, level, raw_iv, trainer_class)
            team.append(dict(source_id=trainer_id, slot=slot, species_id=species_id,
                             level=level, form=form, raw_iv=raw_iv,
                             nature=(personal_rand >> 8) % 25,
                             ability_slot=ability_slot,
                             resolved_ability_slot=ability_slot or (1 + ((personal_rand >> 16) & 1)),
                             item_id=item_id, moves=moves,
                             move_ids=[move_id for move_id in move_ids if move_id]))
    return team


def bag_items(value):
    items = Counter()
    for trainer_id in source_ids(value):
        for item_id in struct.unpack_from('<4H', HEADERS[trainer_id], 4):
            if item_id:
                items[CALC['item_names'][item_id]] += 1
    return [dict(name=name, count=count) for name, count in items.items()]


def verify_mega_evolutions():
    for trainer, forms in SOURCES['mega_evolutions'].items():
        trainer_id = int(trainer)
        for stone, name in forms.items():
            matches = [mon for mon in source_team(trainer_id)
                       if CALC['item_names'][mon['item_id']] == stone]
            assert len(matches) == 1, (trainer_id, stone)
            mon = matches[0]
            form = OVERRIDES['forms'][name]
            assert form['form'] and mon['species_id'] == form['id'], (trainer_id, name)
            assert name in GAME['pokedex'], (trainer_id, name, 'missing Pokédex form')


def verify_y_source():
    if Y_TRAINERS is None:
        return
    used = mapped_trainer_ids()
    for trainer_id in used:
        reference = Y_TRAINERS[trainer_id]
        header = HEADERS[trainer_id]
        assert reference['trainerClassId'] == header[1], trainer_id
        source = source_team(trainer_id)
        assert len(source) == len(reference['party']), trainer_id
        for mon, exported in zip(source, reference['party'], strict=True):
            actual = (mon['species_id'], mon['form'], mon['level'], mon['raw_iv'] % 32,
                      mon['ability_slot'], mon['item_id'], mon['move_ids'])
            expected = (exported['speciesId'], exported['formId'], exported['level'],
                        exported['difficulty'], exported['abilityChoice'],
                        exported['heldItemId'], exported['movesetIds'])
            assert actual == expected, (trainer_id, actual, expected)
    print(f'Pokémon Y reference agrees on exposed fields for {len(used)} source trainer IDs')


def stats(base, level, nature_id, iv):
    up, down = [1, 2, 5, 3, 4][nature_id // 5], [1, 2, 5, 3, 4][nature_id % 5]
    values = []
    for index, stat in enumerate(base):
        value = (2 * stat + iv) * level // 100
        if index == 0:
            values.append(value + level + 10)
        else:
            modifier = 100 + (10 if index == up else 0) - (10 if index == down else 0)
            values.append((value + 5) * modifier // 100)
    return values


def catalog_team(previous, source, allow_level_correction=False):
    assert len(previous) == len(source), (previous, source)
    old_ids = Counter(GAME['pokedex'][mon['species']]['id'] for mon in previous)
    new_ids = Counter(mon['species_id'] for mon in source)
    assert old_ids == new_ids, (previous, source)
    if not allow_level_correction:
        assert Counter((GAME['pokedex'][mon['species']]['id'], mon['level']) for mon in previous) == (
            Counter((mon['species_id'], mon['level']) for mon in source)), (previous, source)
    result = []
    for mon in source:
        matches = [old for old in previous if GAME['pokedex'][old['species']]['id'] == mon['species_id']]
        assert matches, mon
        old = next((candidate for candidate in matches if candidate['level'] == mon['level']), matches[0])
        species = old['species']
        form_names = [name for name, data in CALC['species'].items()
                      if data['id'] == mon['species_id'] and data.get('form', 0) == mon['form']
                      and name in GAME['pokedex']]
        item = CALC['item_names'][mon['item_id']]
        mega = SOURCES['mega_evolutions'].get(str(mon['source_id']), {}).get(item)
        form = mon['form']
        if mega:
            species = mega
            form = CALC['species'][species]['form']
        elif len(form_names) == 1:
            species = form_names[0]
        elif form_names and species not in form_names:
            raise AssertionError((mon, species, form_names))
        info = CALC['species'][species]
        if form:
            first = struct.unpack_from('<H', PERSONAL[mon['species_id']], 0x1C)[0]
            if mega:
                assert first != 0, (mon['source_id'], species, 'missing ROM form')
            personal_index = first + form - 1 if first else mon['species_id']
        else:
            personal_index = mon['species_id']
        personal = PERSONAL[personal_index]
        assert [personal[i] for i in (0, 1, 2, 4, 5, 3)] == info['stats'], (
            mon['source_id'], species, 'base stats')
        if mega:
            types = [TYPE_NAMES[index] for index in dict.fromkeys(personal[6:8])]
            assert types == info['types'] == GAME['pokedex'][species]['types'], (species, types)
            assert struct.unpack_from('<H', personal, 0x26)[0] == info['weight_hg'], species
        ability_ids = personal[0x18:0x1B]
        standard = list(dict.fromkeys(CALC['ability_names'][id] for id in ability_ids[:2] if id))
        assert info['abilities'][:len(standard)] == standard, (
            mon['source_id'], species, mon['form'], standard, info['abilities'])
        ability_id = ability_ids[mon['resolved_ability_slot'] - 1]
        assert ability_id, (mon['source_id'], species, mon['resolved_ability_slot'])
        ability = CALC['ability_names'][ability_id]
        # The XY constructor passes the raw byte to each IV setter. The
        # setters store the low five bits (e.g. HP at 0x168090).
        iv = mon['raw_iv'] & 31
        new = dict(species=species, level=mon['level'])
        new['ability'] = ability
        if mon['item_id']:
            new['item'] = item
        new['moves'] = mon['moves']
        new['stats'] = stats(info['stats'], mon['level'], mon['nature'], iv)
        new['nature'] = mon['nature']
        new['ivs'] = [iv] * 6
        # Gen 6 trainer party records have no EV fields (TrainerData6.Pokemon).
        # Fresh trainer Pokémon therefore have zero EVs in every stat.
        new['evs'] = [0] * 6
        for field in ('aura', 'weight_hg'):
            if field in old:
                new[field] = old[field]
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
        return '{ ' + ', '.join((key if re.fullmatch(r'[A-Za-z0-9_-]+', key) else inline(key))
                                + ' = ' + inline(item) for key, item in value.items()) + ' }'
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
    for starter, team in variants.items():
        start, end = entry_span(lines, row['entry'])
        heading = f'[stages.entries.starter_teams.{inline(starter)}]\n'
        begin = next(i for i in range(start, end) if lines[i] == heading)
        index = next(i for i in range(begin + 1, end) if lines[i].startswith('team = '))
        replace_team(lines, index, team)
    start, end = entry_span(lines, row['entry'])
    index = next(i for i in range(start, end) if lines[i].startswith('team = '))
    replace_team(lines, index, record['team'])
    start, end = entry_span(lines, row['entry'])
    positions = [i for i in range(start, end) if lines[i].startswith('bag_items = ')]
    assert len(positions) <= 1
    if record['bag_items']:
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


def main():
    if ARGS.compare_rom:
        other_game = 'y' if ARGS.game == 'x' else 'x'
        _, other_archives, other_executable = read_backup(
            ARGS.compare_rom, other_game, include_code=True)
        for name, records in archives.items():
            differences = [i for i, (left, right) in enumerate(
                zip_longest(records, other_archives[name])) if left != right]
            used = sorted(set(differences) & mapped_trainer_ids()) if name in (
                'trainer_headers', 'trainer_parties') else []
            print(f'{name}: {len(differences)} differing records')
            if used:
                print(f'  Affected trainer IDs: {", ".join(map(str, used))}')
        print('Executable image:', 'identical' if executable == other_executable else 'different')
        return
    verify_overworld_trainers()
    verify_y_source()
    if comparison_only:
        raise SystemExit('Pokémon Y verification incomplete: the export omits the full trainer '
                         'byte used for nature and default ability and lacks reliable bag items; '
                         'supply a Pokémon Y backup')
    verify_mega_evolutions()
    lines = GAME_PATH.read_text().splitlines(keepends=True)
    all_battles = set()
    for stage in GAME['stages']:
        for entry in stage['entries']:
            if entry['type'] == 'battle':
                all_battles.add((entry['id'], None, None))
            elif entry['type'] in ('area_lock', 'side_area'):
                for step_index, step in enumerate(entry['steps']):
                    for index, _ in enumerate(step.get('trainers', [])):
                        all_battles.add((entry['id'], step_index, index))
    mapped = {(row['entry'], row['step'], row['index']) for row in SOURCES['entries']}
    assert all_battles == mapped and len(mapped) == len(SOURCES['entries']), (
        'unmapped or obsolete battle records', all_battles - mapped, mapped - all_battles)
    changed = []
    for row in SOURCES['entries']:
        old = catalog_entry(row)
        if 'opponent_sources' in row:
            opponents = old['opponent_teams']
            assert opponents.keys() == row['opponent_sources'].keys(), row
            teams = {}
            for name, starters in row['opponent_sources'].items():
                assert opponents[name].keys() == starters.keys(), (row, name)
                teams[name] = {}
                for starter, source_id in starters.items():
                    assert not bag_items(source_id), (row, name, starter)
                    teams[name][starter] = catalog_team(opponents[name][starter], source_team(source_id))
            if row['step'] is None:
                start, end = entry_span(lines, row['entry'])
                index = next(i for i in range(start, end) if lines[i].startswith('opponent_teams = '))
                lines[index] = 'opponent_teams = ' + inline(teams) + '\n'
            else:
                update_route_trainer(lines, row, dict(old, opponent_teams=teams))
            if teams != opponents:
                changed.append((row['entry'], row['step'], row['index']))
            continue
        record = dict(old)
        record['team'] = catalog_team(old['team'], source_team(row['source']),
                                      row.get('level_correction', False))
        if isinstance(row['source'], list):
            participants = old.get('participants', [])
            assert len(participants) == len(row['source']) == 2, row
            start = 0
            for participant, source_id in zip(participants, row['source'], strict=True):
                end = start + len(source_team(source_id))
                assert participant['slots'] == list(range(start, end)), (row, participant)
                assert participant.get('bag_items', []) == bag_items(source_id), (row, participant)
                start = end
            assert start == len(record['team']), row
        record['bag_items'] = bag_items(row['source'])
        variants = {}
        for starter, source_id in row.get('starter_sources', {}).items():
            previous = old['starter_teams'][starter]
            previous = previous['team'] if isinstance(previous, dict) else previous
            variants[starter] = catalog_team(previous, source_team(source_id))
        assert set(old.get('starter_teams', {})) == set(variants), row
        if row['step'] is None:
            update_standalone(lines, row, record, variants)
        else:
            if variants:
                record['starter_teams'] = variants
            if not record['bag_items']:
                record.pop('bag_items')
            update_route_trainer(lines, row, record)
        if old['team'] != record['team'] or old.get('bag_items', []) != record.get('bag_items', []):
            changed.append((row['entry'], row['step'], row['index']))
    result = ''.join(lines)
    if ARGS.write:
        GAME_PATH.write_text(result)
    elif result != GAME_PATH.read_text():
        raise SystemExit(f'Pokémon {ARGS.game.upper()} catalog differs from sources in {len(changed)} mapped records; rerun with --write')
    print(f'Pokémon {ARGS.game.upper()} trainer records mapped: {len(mapped)}; corrected records: {len(changed)}')


if __name__ == '__main__':
    main()
