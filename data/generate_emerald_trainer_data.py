"""Verify or regenerate Emerald trainer calculator data from pret/pokeemerald.

First run generate_emerald_source_map.py with matching source files. This
generator uses those exact trainer IDs, the game's CreateNPCTrainerParty
formula, species data and level-up learnsets. Local source files are inputs;
they are not written into the repository.
"""

import argparse
from collections import Counter
import json
from pathlib import Path
import re
import tomllib
import unicodedata

from audit_emerald_rival import inline, stats


PARSER = argparse.ArgumentParser(description=__doc__)
PARSER.add_argument('--trainers', required=True, type=Path)
PARSER.add_argument('--parties', required=True, type=Path)
PARSER.add_argument('--opponents', required=True, type=Path)
PARSER.add_argument('--species-names', required=True, type=Path)
PARSER.add_argument('--learnsets', required=True, type=Path)
PARSER.add_argument('--charmap', required=True, type=Path)
PARSER.add_argument('--write', action='store_true')
ARGS = PARSER.parse_args()
ROOT = Path(__file__).parent
GAME_PATH = ROOT / 'games/emerald.toml'
GAME = tomllib.loads(GAME_PATH.read_text())
MAP = json.loads((ROOT / 'trainer_sources/emerald.json').read_text())
assert MAP['game'] == 'emerald' and MAP['source'] == 'pret/pokeemerald'


def key(value):
    value = unicodedata.normalize('NFKD', value).replace('♀', 'F').replace('♂', 'M')
    normalized = re.sub('[^A-Z0-9]', '', value.upper())
    return (normalized.replace('FAINT', 'FEINT').replace('VICEGRIP', 'VISEGRIP')
            .replace('HIJUMPKICK', 'HIGHJUMPKICK'))


def label(code):
    result = code.replace('_', ' ').title()
    return {'X Sp Atk': 'X Special', 'X Defense': 'X Defend',
            'Will O Wisp': 'Will-O-Wisp', 'U Turn': 'U-turn'}.get(result, result)


CHARMAP = {character: int(value, 16) for character, value in re.findall(
    r"^'(.)'\s*=\s*([0-9A-F]{2})$", ARGS.charmap.read_text(), re.M)}
CHARMAP["'"] = 0xB4


def name_sum(value):
    assert all(char in CHARMAP for char in value), value
    return sum(CHARMAP[char] for char in value)


SPECIES_NAMES = dict(re.findall(
    r'\[SPECIES_([A-Z0-9_]+)\]\s*=\s*_\("(.*?)"\)',
    ARGS.species_names.read_text()))
SPECIES = {key(name): name for name in GAME['calc']['species']}
MOVES = {key(name): name for name in GAME['moves']}
LEARNSETS = {key(name): [(int(level), code) for level, code in re.findall(
    r'LEVEL_UP_MOVE\(\s*(\d+),\s*MOVE_([A-Z0-9_]+)\)', body)]
    for name, body in re.findall(r'static const u16 s(\w+)LevelUpLearnset\[\] = \{(.*?)^\};',
                                 ARGS.learnsets.read_text(), re.M | re.S)}
PARTIES = {name: (kind, re.findall(r'^\s*\{(.*?)^\s*\},?', body, re.M | re.S))
           for kind, name, body in re.findall(
               r'static const struct (TrainerMon\w+) (sParty_\w+)\[\] = \{(.*?)^\};',
               ARGS.parties.read_text(), re.M | re.S)}
TRAINERS = {}
for symbol, body in re.findall(
    r'^\s*\[(TRAINER_[A-Z0-9_]+)\]\s*=\s*\{(.*?)^\s*\},',
    ARGS.trainers.read_text(), re.M | re.S):
    name = re.search(r'\.trainerName\s*=\s*_\("(.*?)"\)', body)
    party = re.search(r'\.party\s*=\s*\w+\((sParty_\w+)\)', body)
    if name and party:
        TRAINERS[symbol] = (name.group(1), party.group(1), body)
IDS = {symbol: int(value) for symbol, value in re.findall(
    r'^#define (TRAINER_[A-Z0-9_]+)\s+(\d+)$', ARGS.opponents.read_text(), re.M)}


def move_name(code):
    # The decompilation constant uses the singular form.
    lookup = 'SMELLINGSALTS' if code == 'SMELLING_SALT' else key(code)
    assert lookup in MOVES, code
    return MOVES[lookup]


def level_moves(species, level):
    assert key(species) in LEARNSETS, species
    moves = []
    for learned, code in LEARNSETS[key(species)]:
        if learned <= level:
            move = move_name(code)
            if move not in moves:
                moves.append(move)
                moves = moves[-4:]
    assert moves, (species, level)
    return moves


def source_team(row):
    symbol = row['symbol']
    assert IDS[symbol] == row['source'] and symbol in TRAINERS, row
    name, party_name, header = TRAINERS[symbol]
    kind, members = PARTIES[party_name]
    assert members, symbol
    pid_base = (0x80 if '.doubleBattle = TRUE' in header else
                0x78 if 'F_TRAINER_FEMALE' in header else 0x88)
    name_hash = 0
    team = []
    for member in members:
        iv_match = re.search(r'\.iv\s*=\s*(\d+)', member)
        level_match = re.search(r'\.lvl\s*=\s*(\d+)', member)
        species_match = re.search(r'\.species\s*=\s*SPECIES_([A-Z0-9_]+)', member)
        assert iv_match and level_match and species_match, (symbol, member)
        code = species_match.group(1)
        assert code in SPECIES_NAMES and key(code) in SPECIES, (symbol, code)
        display = SPECIES[key(code)]
        level = int(level_match.group(1))
        name_hash += name_sum(name) + name_sum(SPECIES_NAMES[code])
        nature = (pid_base + (name_hash << 8)) % 25
        iv = int(iv_match.group(1)) * 31 // 255
        assert 0 <= iv <= 31
        if 'CustomMoves' in kind:
            move_codes = re.findall(r'MOVE_([A-Z0-9_]+)', member)
            assert len(move_codes) == 4, (symbol, member)
            moves = [move_name(move) for move in move_codes if move != 'NONE']
        else:
            moves = level_moves(display, level)
        abilities = GAME['calc']['species'][display]['abilities']
        assert moves and abilities, (symbol, display)
        mon = dict(species=display, level=level, ability=abilities[0])
        item = re.search(r'\.heldItem\s*=\s*ITEM_([A-Z0-9_]+)', member)
        if item and item.group(1) != 'NONE':
            mon['item'] = label(item.group(1))
        mon.update(moves=moves, stats=stats(GAME['calc']['species'][display]['stats'],
                                          level, nature, iv), nature=nature,
                   ivs=[iv] * 6, evs=[0] * 6)
        team.append(mon)
    item_codes = re.findall(r'ITEM_([A-Z0-9_]+)',
                            re.search(r'\.items\s*=\s*\{([^}]*)\}', header).group(1))
    bag = [dict(name=label(code), count=count) for code, count in
           Counter(code for code in item_codes if code != 'NONE').items()]
    return team, bag


def all_rows():
    for stage in GAME['stages']:
        for entry in stage['entries']:
            if entry['type'] == 'battle':
                yield entry['id'], None, None, entry
            elif entry['type'] in ('area_lock', 'side_area'):
                for step, stop in enumerate(entry['steps']):
                    for index, trainer in enumerate(stop.get('trainers', [])):
                        yield entry['id'], step, index, trainer


def entry_span(lines, entry_id):
    ids = [i for i, line in enumerate(lines) if line == f'id = "{entry_id}"\n']
    assert len(ids) == 1, (entry_id, ids)
    start = next(i for i in range(ids[0], -1, -1) if lines[i] == '[[stages.entries]]\n')
    end = next((i for i in range(start + 1, len(lines)) if lines[i] == '[[stages.entries]]\n'), len(lines))
    return start, end


def replace_row(lines, row, record):
    start, end = entry_span(lines, row['entry'])
    if row['step'] is None:
        team_index = next(i for i in range(start, end) if lines[i].startswith('team = '))
        team_end = (next(i for i in range(team_index + 1, end) if lines[i] == ']\n')
                    if lines[team_index] == 'team = [\n' else team_index)
        lines[team_index:team_end + 1] = ['team = ' + inline(record['team']) + '\n']
        start, end = entry_span(lines, row['entry'])
        if 'opponent_teams' in record:
            existing = next((i for i in range(start, end)
                             if lines[i].startswith('opponent_teams = ')), None)
            assert existing is not None
            lines[existing] = 'opponent_teams = ' + inline(record['opponent_teams']) + '\n'
        bag_positions = [i for i in range(start, end) if lines[i].startswith('bag_items = ')]
        assert len(bag_positions) <= 1
        if record.get('bag_items'):
            value = 'bag_items = ' + inline(record['bag_items']) + '\n'
            if bag_positions:
                lines[bag_positions[0]] = value
            else:
                lines.insert(team_index + 1, value)
        elif bag_positions:
            lines.pop(bag_positions[0])
    else:
        steps = [i for i in range(start, end) if lines[i] == '[[stages.entries.steps]]\n']
        begin = steps[row['step']]
        stop = steps[row['step'] + 1] if row['step'] + 1 < len(steps) else end
        trainers = next(i for i in range(begin, stop) if lines[i] == 'trainers = [\n')
        positions = [i for i in range(trainers + 1, stop)
                     if lines[i].lstrip().startswith('{ ')]
        assert len(positions) > row['index'], row
        lines[positions[row['index']]] = '  ' + inline(record) + ',\n'


def main():
    originals = {(entry, step, index): record for entry, step, index, record in all_rows()}
    mapped = {(row['entry'], row['step'], row['index']) for row in MAP['entries']}
    assert len(mapped) == len(MAP['entries']) and mapped == originals.keys(), 'Incomplete source map'
    lines = GAME_PATH.read_text().splitlines(keepends=True)
    changed = 0
    for row in MAP['entries']:
        old = originals[row['entry'], row['step'], row['index']]
        new = dict(old)
        if 'opponent_sources' in row:
            new['opponent_teams'] = {opponent: {starter: source_team(source)[0]
                                     for starter, source in variants.items()}
                                     for opponent, variants in row['opponent_sources'].items()}
        elif 'participant_sources' in row:
            team = [None] * len(old['team'])
            total_bag = Counter()
            participants = []
            for participant in old['participants']:
                source = row['participant_sources'][participant['name']]
                members, bag = source_team(source)
                assert len(members) == len(participant['slots']), row
                for slot, mon in zip(participant['slots'], members):
                    assert team[slot] is None, row
                    team[slot] = mon
                updated = dict(participant)
                if bag:
                    updated['bag_items'] = bag
                    for item in bag:
                        total_bag[item['name']] += item['count']
                else:
                    updated.pop('bag_items', None)
                participants.append(updated)
            assert all(team), row
            new['team'] = team
            new['participants'] = participants
            if total_bag:
                new['bag_items'] = [dict(name=name, count=count)
                                    for name, count in total_bag.items()]
            else:
                new.pop('bag_items', None)
        else:
            new['team'], bag = source_team(row)
            if bag:
                new['bag_items'] = bag
            else:
                new.pop('bag_items', None)
        if 'opponent_sources' in row:
            for opponent, variants in new['opponent_teams'].items():
                for starter, team in variants.items():
                    previous = old['opponent_teams'][opponent][starter]
                    assert [(key(mon['species']), mon['level']) for mon in team] == [
                        (key(mon['species']), mon['level']) for mon in previous], row
        else:
            assert [(key(mon['species']), mon['level']) for mon in new['team']] == [
                (key(mon['species']), mon['level']) for mon in old['team']], row
        changed += old != new
        replace_row(lines, row, new)
    result = ''.join(lines)
    tomllib.loads(result)
    if ARGS.write:
        GAME_PATH.write_text(result)
    elif result != GAME_PATH.read_text():
        raise SystemExit(f'emerald: {changed} battles differ from source; rerun with --write')
    print(f'emerald: {len(mapped)} mapped battles, {changed} changed')


if __name__ == '__main__':
    main()
