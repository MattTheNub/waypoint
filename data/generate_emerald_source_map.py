"""Map Emerald catalog battles to exact pret/pokeemerald trainer records.

Supply the matching decompilation's trainer and map files. This script
deliberately fails on ambiguous records so a lookalike party is never silently
treated as evidence for a particular trainer ID.
"""

import argparse
from collections import Counter
import json
from pathlib import Path
import re
import tomllib
import unicodedata


PARSER = argparse.ArgumentParser(description=__doc__)
PARSER.add_argument('--trainers', required=True, type=Path)
PARSER.add_argument('--parties', required=True, type=Path)
PARSER.add_argument('--opponents', required=True, type=Path)
PARSER.add_argument('--maps', required=True, type=Path)
PARSER.add_argument('--write', action='store_true')
ARGS = PARSER.parse_args()
ROOT = Path(__file__).parent
GAME = tomllib.loads((ROOT / 'games/emerald.toml').read_text())


def key(value):
    value = unicodedata.normalize('NFKD', value).replace('♀', 'F').replace('♂', 'M')
    return re.sub('[^A-Z0-9]', '', value.upper())


IDS = {symbol: int(value) for symbol, value in re.findall(
    r'^#define (TRAINER_[A-Z0-9_]+)\s+(\d+)$', ARGS.opponents.read_text(), re.M)}
PARTIES = {name: [(key(species), int(level)) for level, species in re.findall(
    r'\.lvl\s*=\s*(\d+),\s*\.species\s*=\s*SPECIES_([A-Z0-9_]+)', body)]
    for name, body in re.findall(
        r'static const struct TrainerMon\w+ (sParty_\w+)\[\]\s*=\s*\{(.*?)^\};',
        ARGS.parties.read_text(), re.M | re.S)}


def map_locations():
    result = {}
    for script in ARGS.maps.glob('*/scripts.inc'):
        for symbol in set(re.findall(r'\bTRAINER_[A-Z0-9_]+\b', script.read_text())):
            result.setdefault(symbol, set()).add(script.parent.name)
    return result


# These maps or battles require entering the Hall of Fame. The Battle
# Frontier's generated parties do not use the campaign trainer table.
POSTGAME_MAPS = {'MeteorFalls_StevensCave', 'Route110_TrickHousePuzzle8'}
POSTGAME_TRAINERS = {('VictoryRoad_1F', 'TRAINER_WALLY_VR_2')}
BATTLE_COMMAND = re.compile(
    r'^\s*trainerbattle(?:_\w+\s+|\s+TRAINER_BATTLE_\w+,\s*)'
    r'(TRAINER_[A-Z0-9_]+)\b', re.M)
FIELD_LABEL = re.compile(r'^([A-Za-z0-9_]+)::?\s*$', re.M)


def audit_campaign(mapped):
    symbols = set()
    for row in mapped:
        if 'symbol' in row:
            symbols.add(row['symbol'])
        symbols.update(part['symbol'] for part in row.get('participant_sources', {}).values())
        for variants in row.get('opponent_sources', {}).values():
            symbols.update(option['symbol'] for option in variants.values())

    manifest = json.loads((ARGS.maps / 'map_groups.json').read_text())
    scripts = {path.parent.name: path.read_text() for path in ARGS.maps.glob('*/scripts.inc')}
    events = {}
    for script in scripts.values():
        labels = list(FIELD_LABEL.finditer(script))
        for i, label in enumerate(labels):
            stop = labels[i + 1].start() if i + 1 < len(labels) else len(script)
            trainers = BATTLE_COMMAND.findall(script[label.end():stop])
            if trainers:
                events.setdefault(label[1], set()).update(trainers)
    covered = []
    errors = []
    for group in manifest['group_order']:
        for name in manifest[group]:
            if name in POSTGAME_MAPS or name.startswith(('SSTidal', 'BattleFrontier_', 'BattlePyramid')):
                continue
            directory = ARGS.maps / name
            if not (directory / 'map.json').is_file():
                raise ValueError(f'Missing map data for {name}')
            trainers = set(BATTLE_COMMAND.findall(scripts.get(name, '')))
            for obj in json.loads((directory / 'map.json').read_text()).get('object_events', []):
                if obj.get('trainer_type') not in {'TRAINER_TYPE_NORMAL', 'TRAINER_TYPE_BURIED'}:
                    continue
                event = obj['script']
                if event not in events:
                    errors.append(f'{name}: unresolved trainer object script {event}')
                else:
                    trainers.update(events[event])
            trainers.difference_update(symbol for map_name, symbol in POSTGAME_TRAINERS
                                       if name == map_name)
            if trainers:
                covered.append(name)
            if trainers - symbols:
                errors.append(f'{name}: {", ".join(sorted(trainers - symbols))}')
    if errors:
        raise SystemExit('Unmapped Emerald campaign trainer script references:\n' + '\n'.join(errors))
    return sorted(covered)


LOCATIONS = map_locations()
# The two B2F Carvanha grunts have the same name, party, class, and portrait.
# Map event coordinates distinguish the first submarine-room grunt from the
# east member of the later paired encounter. The sequence is independently
# described in Bulbapedia's Emerald walkthrough, section 13.
# https://bulbapedia.bulbagarden.net/wiki/Appendix:Emerald_walkthrough/Section_13
SOURCE_HINTS = {
    ('lilycove-aqua-hideout', 0, 3, None):
        ('TRAINER_GRUNT_AQUA_HIDEOUT_4', 'AquaHideout_B2F', 23, 10),
    ('lilycove-aqua-hideout', 0, 5, 'Team Aqua Grunt (east)'):
        ('TRAINER_GRUNT_AQUA_HIDEOUT_8', 'AquaHideout_B2F', 13, 5),
    # The entrance and boulder-room Carvanha have the same species and level.
    ('mossdeep-to-sootopolis', 2, 2, 'Team Aqua Grunt (south)'):
        ('TRAINER_GRUNT_SEAFLOOR_CAVERN_4', 'SeafloorCavern_Room4', 5, 12),
}


def verify_hint(symbol, map_name, x, y):
    map_dir = ARGS.maps / map_name
    scripts = (map_dir / 'scripts.inc').read_text()
    events = json.loads((map_dir / 'map.json').read_text())['object_events']
    for event in events:
        if event['x'] != x or event['y'] != y:
            continue
        label = event.get('script', '') + '::'
        if label not in scripts:
            continue
        body = scripts.split(label, 1)[1].split('\n\n', 1)[0]
        if re.search(r'\btrainerbattle_\w+\s+' + symbol + r'\b', body):
            return
    raise ValueError(f'{symbol} is not the event at {map_name} ({x}, {y})')


def selected_source(matches, entry, step, index, participant=None):
    hint = SOURCE_HINTS.get((entry, step, index, participant))
    if hint:
        symbol, map_name, x, y = hint
        verify_hint(symbol, map_name, x, y)
        matches = [source for source in matches if source['symbol'] == symbol]
    return matches


SOURCES = []
for symbol, body in re.findall(
    r'^\s*\[(TRAINER_[A-Z0-9_]+)\]\s*=\s*\{(.*?)^\s*\},',
    ARGS.trainers.read_text(), re.M | re.S):
    name = re.search(r'\.trainerName\s*=\s*_\("(.*?)"\)', body)
    party = re.search(r'\.party\s*=\s*\w+\((sParty_\w+)\)', body)
    trainer_class = re.search(r'\.trainerClass\s*=\s*TRAINER_CLASS_([A-Z0-9_]+)', body)
    pic = re.search(r'\.trainerPic\s*=\s*TRAINER_PIC_([A-Z0-9_]+)', body)
    if name and party and trainer_class and pic and party.group(1) in PARTIES:
        SOURCES.append(dict(symbol=symbol, source=IDS[symbol], name=name.group(1),
                            trainer_class=trainer_class.group(1), pic=pic.group(1),
                            team=PARTIES[party.group(1)], maps=LOCATIONS.get(symbol, set())))


def catalog_rows():
    for stage in GAME['stages']:
        for entry in stage['entries']:
            if entry['type'] == 'battle':
                yield entry['id'], None, None, entry
            elif entry['type'] in ('area_lock', 'side_area'):
                for step, stop in enumerate(entry['steps']):
                    for index, trainer in enumerate(stop.get('trainers', [])):
                        yield entry['id'], step, index, trainer


def source_matches(team, name, location, sprite):
    signature = [(key(mon['species']), mon['level']) for mon in team]
    matches = [row for row in SOURCES if row['team'] == signature
               and key(row['name']) in key(name)]
    if len(matches) > 1 and name.startswith('Team Magma'):
        matches = [row for row in matches if row['trainer_class'] == 'TEAM_MAGMA']
    if len(matches) > 1 and name.startswith('Team Aqua'):
        matches = [row for row in matches if row['trainer_class'] == 'TEAM_AQUA']
    if len(matches) > 1 and location:
        loc = key(location)
        located = [row for row in matches if any(loc in key(map_name)
                   or key(map_name) in loc for map_name in row['maps'])]
        if located:
            matches = located
    if len(matches) > 1 and sprite in ('/trainer-portraits.png#492', '/trainer-portraits.png#493',
                                      '/trainer-portraits.png#453', '/trainer-portraits.png#454'):
        suffix = 'F' if sprite.endswith(('#492', '#453')) else 'M'
        pictured = [row for row in matches if row['pic'].endswith('_' + suffix)]
        if pictured:
            matches = pictured
    return matches


def main():
    mapped = []
    errors = []
    for entry, step, index, record in catalog_rows():
        row = dict(entry=entry, step=step, index=index)
        if record.get('opponent_teams'):
            row['opponent_sources'] = {}
            for opponent, variants in record['opponent_teams'].items():
                row['opponent_sources'][opponent] = {}
                for starter, team in variants.items():
                    matches = [source for source in source_matches(
                        team, opponent, record.get('location'), record.get('sprite'))
                        if source['symbol'].startswith(f'TRAINER_{opponent.upper()}_')]
                    if len(matches) != 1:
                        errors.append((entry, step, index, opponent, starter,
                                       [source['symbol'] for source in matches]))
                    else:
                        source = matches[0]
                        row['opponent_sources'][opponent][starter] = dict(
                            source=source['source'], symbol=source['symbol'])
        elif record.get('participants'):
            row['participant_sources'] = {}
            for participant in record['participants']:
                team = [record['team'][slot] for slot in participant['slots']]
                matches = selected_source(source_matches(
                    team, participant['name'], record.get('location'), None),
                    entry, step, index, participant['name'])
                if len(matches) != 1:
                    errors.append((entry, step, index, participant['name'], None,
                                   [source['symbol'] for source in matches]))
                else:
                    source = matches[0]
                    row['participant_sources'][participant['name']] = dict(
                        source=source['source'], symbol=source['symbol'])
        else:
            matches = selected_source(source_matches(
                record['team'], record['name'], record.get('location'),
                record.get('sprite')), entry, step, index)
            if len(matches) != 1:
                errors.append((entry, step, index, record['name'], record.get('location'),
                               [source['symbol'] for source in matches]))
            else:
                source = matches[0]
                row.update(source=source['source'], symbol=source['symbol'])
        mapped.append(row)
    if errors:
        raise SystemExit('Unresolved records:\n' + '\n'.join(map(str, errors)))
    result = dict(game='emerald', source='pret/pokeemerald',
                  campaign_script_maps=audit_campaign(mapped), entries=mapped)
    path = ROOT / 'trainer_sources/emerald.json'
    rendered = json.dumps(result, indent=2) + '\n'
    if ARGS.write:
        path.write_text(rendered)
    elif not path.exists() or path.read_text() != rendered:
        raise SystemExit(f'{path} differs from source mapping; rerun with --write')
    print(f'emerald: {len(mapped)} mapped battles; all catalog records resolved')


if __name__ == '__main__':
    main()
