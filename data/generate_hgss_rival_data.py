"""Generate HGSS rival presets from an unmodified HGSS ROM.

Requires ndspy 4.2.0 and pret/pokeheartgold's
``files/poketool/trainer/trainers.json`` as a cross-check. The ROM supplies
levels, species, moves, IV difficulty, ability, base stats, and trainer class.
The catalog mapping below identifies which immutable trainer ID each story
battle and starter choice uses. No ROM or downloaded source is committed.
"""

import argparse
import json
import pathlib
import re
import struct
import sys
import tomllib

from ndspy.narc import NARC
from ndspy.rom import NintendoDSRom

PARSER = argparse.ArgumentParser(description=__doc__)
PARSER.add_argument('--rom', required=True, type=pathlib.Path, help='Unmodified HeartGold or SoulSilver .nds backup')
PARSER.add_argument('--source-trainers', required=True, type=pathlib.Path,
                    help='pret/pokeheartgold files/poketool/trainer/trainers.json')
PARSER.add_argument('--write', action='store_true', help='Update both bundled HGSS catalogs (default: check only)')
ARGS = PARSER.parse_args()
ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCE = json.loads(ARGS.source_trainers.read_text())['trainers']
CALC = tomllib.loads((ROOT / 'data/calc/hgss.toml').read_text())
SPECIES = CALC['species']
BY_ID = {value['id']: name for name, value in SPECIES.items() if not value.get('form')}
ROM = NintendoDSRom.fromFile(str(ARGS.rom))
if bytes(ROM.idCode) not in (b'IPKE', b'IPGE'):
    PARSER.error('Expected an unmodified HeartGold or SoulSilver ROM')
TRDATA = NARC(ROM.getFileByName('a/0/5/5'))
TRPOKE = NARC(ROM.getFileByName('a/0/5/6'))
PERSONAL = NARC(ROM.getFileByName('a/0/0/2'))

IDENTITIES = {
    'burned-tower-lock': ('silver-3', {'base': 267, 'Cyndaquil': 270, 'Totodile': 263, 'Chikorita': 267}),
    'goldenrod-underground-rescue-lock': ('silver-4', {'base': 289, 'Cyndaquil': 271, 'Totodile': 288, 'Chikorita': 289}),
    'new-bark-town-indigo-plateau-lock': ('silver-5', {'base': 268, 'Cyndaquil': 272, 'Totodile': 264, 'Chikorita': 268}),
}


def key(value):
    return re.sub(r'[^A-Z0-9]', '', value.upper().replace('FAINT', 'FEINT'))


def rng(seed):
    return (seed * 0x41C64E6D + 0x6073) & 0xFFFFFFFF


def exact_team(trainer_id):
    source = SOURCE[trainer_id]
    header = TRDATA.files[trainer_id]
    party = TRPOKE.files[trainer_id]
    assert source['class'] == 'TRAINERCLASS_RIVAL'
    assert header[0] == 1 and header[1] == 23 and header[3] == len(source['party'])
    assert len(party) == 16 * len(source['party'])
    team = []
    for index, source_mon in enumerate(source['party']):
        difficulty, override, level, species_id, *rest = struct.unpack_from('<BBHH4HH', party, index * 16)
        moves = [CALC['move_names'][move_id] for move_id in rest[:4] if move_id]
        species = BY_ID[species_id & 0x3FF]
        assert source_mon['difficulty'] == difficulty
        assert source_mon['level'] == level
        assert key(source_mon['species'].removeprefix('SPECIES_')) == key(species)
        assert source_mon['genderOverride'] == 'TRPOKE_GENDER_OVERRIDE_OFF'
        assert source_mon['abilityOverride'] == 'TRPOKE_ABILITY_OVERRIDE_OFF'
        assert override == 0
        assert [key(move.removeprefix('MOVE_')) for move in source_mon['moves']] == [key(move) for move in moves]
        base = PERSONAL.files[species_id]
        assert len(base) >= 24
        raw_stats = list(base[:6])
        base_stats = [raw_stats[i] for i in (0, 1, 2, 4, 5, 3)]
        assert base_stats == SPECIES[species]['stats']
        ability_id = base[22]
        ability = CALC['ability_names'][ability_id]
        assert ability == SPECIES[species]['abilities'][0]
        seed = difficulty + level + species_id + trainer_id
        value = seed
        for _ in range(header[1]):
            seed = rng(seed)
            value = seed >> 16
        pid = (value << 8) + 136
        assert pid & 1 == 0
        nature = pid % 25
        iv = difficulty * 31 // 255
        ivs = [iv] * 6
        stats = [(2 * base_stats[i] + iv) * level // 100 + (level + 10 if i == 0 else 5) for i in range(6)]
        up, down = divmod(nature, 5)
        for stat_index, nature_index in ((1, 0), (2, 1), (3, 3), (4, 4), (5, 2)):
            stats[stat_index] = stats[stat_index] * (100 + 10 * (nature_index == up) - 10 * (nature_index == down)) // 100
        team.append(dict(species=species, level=level, ability=ability, moves=moves, stats=stats, nature=nature, ivs=ivs))
    return team


def inline_mon(mon):
    moves = ', '.join(json.dumps(move, ensure_ascii=False) for move in mon['moves'])
    return ('{ species = ' + json.dumps(mon['species'], ensure_ascii=False)
            + f', level = {mon["level"]}, ability = ' + json.dumps(mon['ability'], ensure_ascii=False)
            + f', moves = [{moves}], stats = {mon["stats"]}, nature = {mon["nature"]}, ivs = {mon["ivs"]} }}')


def inline_team(team):
    return '[' + ', '.join(inline_mon(mon) for mon in team) + ']'


def matching_brace(text, start):
    depth = 0
    for index in range(start, len(text)):
        if text[index] == '{':
            depth += 1
        elif text[index] == '}':
            depth -= 1
            if depth == 0:
                return index + 1
    raise ValueError('Unclosed inline trainer')


def compare_current(game_data):
    mismatches = []
    for lock_id, (battle_id, ids) in IDENTITIES.items():
        lock = next(e for stage in game_data['stages'] for e in stage['entries'] if e['id'] == lock_id)
        trainer = next(t for step in lock['steps'] for t in step.get('trainers', []) if t['name'] == 'Silver')
        battle = next(e for stage in game_data['stages'] for e in stage['entries'] if e['id'] == battle_id)
        for record, name in ((trainer, lock_id), (battle, battle_id)):
            for starter, trainer_id in ids.items():
                actual = record['team'] if starter == 'base' else record['starter_teams'][starter]
                if isinstance(actual, dict):
                    actual = actual['team']
                expected = exact_team(trainer_id)
                if len(actual) != len(expected):
                    mismatches.append((name, starter, 'team size'))
                    continue
                for slot, (old, new) in enumerate(zip(actual, expected)):
                    fields = [field for field in new if old.get(field) != new[field]]
                    if fields:
                        mismatches.append((name, starter, slot, new['species'], fields))
    return mismatches


def corrected_text(text):
    lines = text.splitlines(keepends=True)
    for lock_id, (battle_id, ids) in IDENTITIES.items():
        lock_start = next(i for i, line in enumerate(lines) if line.strip() == f'id = "{lock_id}"')
        lock_end = next(i for i in range(lock_start + 1, len(lines)) if lines[i].startswith('[[stages.entries]]'))
        trainer_line = next(i for i in range(lock_start, lock_end) if lines[i].startswith('trainers = [{ name = "Silver"'))
        line = lines[trainer_line]
        left = line.index('{ name = "Silver"')
        right = matching_brace(line, left)
        old = tomllib.loads('trainer = ' + line[left:right])['trainer']
        assert old['battle'] == battle_id and old['required'] is True
        variants = ', '.join(f'{starter} = {inline_team(exact_team(ids[starter]))}' for starter in ('Cyndaquil', 'Totodile', 'Chikorita'))
        silver = ('{ name = "Silver", location = ' + json.dumps(old['location'], ensure_ascii=False)
                  + ', required = true, team = ' + inline_team(exact_team(ids['base']))
                  + ', battle = ' + json.dumps(battle_id)
                  + ', starter_teams = { ' + variants + ' }, sprite = ' + json.dumps(old['sprite']) + ' }')
        lines[trainer_line] = line[:left] + silver + line[right:]
        battle_start = next(i for i, row in enumerate(lines) if row.strip() == f'id = "{battle_id}"')
        battle_end = next(i for i in range(battle_start + 1, len(lines)) if lines[i].startswith('[[stages.entries]]'))
        team_line = next(i for i in range(battle_start, battle_end) if lines[i].startswith('team = '))
        variants_line = next(i for i in range(battle_start, battle_end) if lines[i].startswith('starter_teams = '))
        lines[team_line] = 'team = ' + inline_team(exact_team(ids['base'])) + '\n'
        battle_variants = ', '.join(f'{starter} = {{ team = {inline_team(exact_team(ids[starter]))} }}' for starter in ('Cyndaquil', 'Totodile', 'Chikorita'))
        lines[variants_line] = 'starter_teams = { ' + battle_variants + ' }\n'
    return ''.join(lines)


has_mismatch = False
for game in ('heartgold', 'soulsilver'):
    path = ROOT / f'data/games/{game}.toml'
    current = path.read_text()
    data = tomllib.loads(current)
    mismatches = compare_current(data)
    has_mismatch |= bool(mismatches)
    print(game, 'source discrepancies', len(mismatches))
    if mismatches:
        print(*mismatches[:20], sep='\n')
    result = corrected_text(current)
    parsed = tomllib.loads(result)
    assert not compare_current(parsed)
    if ARGS.write:
        if result != current:
            path.write_text(result)
if has_mismatch and not ARGS.write:
    sys.exit(1)
