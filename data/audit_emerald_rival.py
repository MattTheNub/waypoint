"""Audit Emerald Route 103/110/119 rival sets against the matching pokeemerald source.

Pass the user's unmodified Emerald backup and pret/pokeemerald's
src/data/trainer_parties.h. The script reads source party bytes and reproduces
CreateNPCTrainerParty's IV and personality formulas from src/battle_main.c.
It reports both Brendan and May because they are distinct trainer records.
No ROM or decompilation assets are stored in this repository.
"""

import argparse
import hashlib
import json
import re
import tomllib
from pathlib import Path


EXPECTED_SHA1 = 'f3ae088181bf583e55daf962a92bb46f4f1d07b7'
PARTY = re.compile(r'static const struct TrainerMonNoItemDefaultMoves '
                   r'sParty_(Brendan|May)Route(103|110|119)(Mudkip|Torchic|Treecko)\[\] = \{(.*?)\n\};', re.S)
MON = re.compile(r'\.iv = (\d+),\s*\.lvl = (\d+),\s*\.species = SPECIES_([A-Z0-9_]+),', re.S)
LEARNSET = re.compile(r'static const u16 s(\w+)LevelUpLearnset\[\] = \{(.*?)\n\};', re.S)
LEVEL_MOVE = re.compile(r'LEVEL_UP_MOVE\(\s*(\d+),\s*MOVE_([A-Z0-9_]+)\)')


def stats(base, level, nature, iv):
    up = [1, 2, 5, 3, 4][nature // 5]
    down = [1, 2, 5, 3, 4][nature % 5]
    result = []
    for index, value in enumerate(base):
        raw = (2 * value + iv) * level // 100
        if index == 0:
            result.append(raw + level + 10)
        else:
            result.append((raw + 5) * (100 + 10 * (index == up) - 10 * (index == down)) // 100)
    return result


def game_string_sum(value):
    # pokeemerald's English character table maps A..Z to 0xBB..0xD4.
    assert value.isascii() and value.isupper() and value.isalpha(), value
    return sum(ord(char) - ord('A') + 0xBB for char in value)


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
        return '{ ' + ', '.join((key if re.fullmatch('[A-Za-z0-9_-]+', key) else inline(key))
                                + ' = ' + inline(item) for key, item in value.items()) + ' }'
    raise TypeError(type(value))


def audit(rom, parties, learnsets, write):
    assert hashlib.sha1(rom.read_bytes()).hexdigest() == EXPECTED_SHA1, 'Not the matching Emerald ROM'
    game_path = Path(__file__).parent / 'games/emerald.toml'
    game = tomllib.loads(game_path.read_text())
    species = game['calc']['species']
    move_names = {re.sub('[^A-Z0-9]', '', move.upper()): move for move in game['moves']}
    learned = {name: [(int(level), move_names.get(move.replace('_', ''), move.replace('_', ' ').title()))
                      for level, move in LEVEL_MOVE.findall(body)]
               for name, body in LEARNSET.findall(learnsets.read_text())}
    records = list(PARTY.finditer(parties.read_text()))
    assert len(records) == 18, f'Expected both rivals, all three starter paths, all three routes: {len(records)}'
    variants = {route: {} for route in ('103', '110', '119')}
    for match in records:
        trainer, route, starter, body = match.groups()
        source = list(MON.finditer(body))
        assert len(source) == (1 if route == '103' else 3), (trainer, route, starter, len(source))
        name_hash = 0
        values = []
        for mon in source:
            raw_iv, level, code = mon.groups()
            display = code.title().replace('_', ' ')
            assert display in species, display
            level = int(level)
            name_hash += game_string_sum(trainer.upper()) + game_string_sum(code.replace('_', ''))
            pid = (0x78 if trainer == 'May' else 0x88) + (name_hash << 8)
            nature = pid % 25
            iv = int(raw_iv) * 31 // 255
            moves = []
            for learned_level, move in learned[display]:
                if learned_level > level:
                    continue
                if move not in moves:
                    moves.append(move)
                    moves = moves[-4:]
            assert moves and all(move in game['moves'] for move in moves), (display, moves)
            assert species[display]['abilities'], display
            values.append(dict(species=display, level=level, ability=species[display]['abilities'][0],
                               moves=moves, stats=stats(species[display]['stats'], level, nature, iv),
                               nature=nature, ivs=[iv] * 6, evs=[0] * 6))
        variants[route].setdefault(trainer, {})[starter] = values
        if not write:
            print(f'{trainer} Route {route} vs {starter}: {[(mon["species"], mon["nature"], mon["ivs"][0], mon["stats"]) for mon in values]}')
    if write:
        lines = game_path.read_text().splitlines(keepends=True)
        for route, opponents in variants.items():
            location = f'location = "Route {route}"'
            candidates = [i for i, line in enumerate(lines)
                          if 'name = "Brendan / May"' in line and location in line]
            assert len(candidates) == 1, (route, candidates)
            old = next(trainer for stage in game['stages'] for entry in stage['entries']
                       for stop in entry.get('steps', []) for trainer in stop.get('trainers', [])
                       if trainer['name'] == 'Brendan / May' and trainer['location'] == f'Route {route}')
            replacement = {key: value for key, value in old.items() if key not in ('team', 'starter_teams')}
            replacement['opponent_teams'] = opponents
            lines[candidates[0]] = '  ' + inline(replacement) + ',\n'
        game_path.write_text(''.join(lines))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rom', required=True, type=Path)
    parser.add_argument('--trainer-parties', required=True, type=Path)
    parser.add_argument('--learnsets', required=True, type=Path)
    parser.add_argument('--write', action='store_true')
    args = parser.parse_args()
    audit(args.rom, args.trainer_parties, args.learnsets, args.write)
