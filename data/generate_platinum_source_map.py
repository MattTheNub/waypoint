"""Map every Platinum catalog battle to exact pret/pokeplatinum trainer IDs.

The existing late-game map is preserved while earlier records are resolved
from matching species, levels, trainer names, and source locations. Ambiguous
matches fail instead of guessing an ID.
"""

import argparse
import json
from pathlib import Path
import re
import tomllib
import unicodedata


PARSER = argparse.ArgumentParser(description=__doc__)
PARSER.add_argument('--decomp', required=True, type=Path)
PARSER.add_argument('--write', action='store_true')
ARGS = PARSER.parse_args()
ROOT = Path(__file__).parent
GAME = tomllib.loads((ROOT / 'games/platinum.toml').read_text())
OLD = json.loads((ROOT / 'trainer_sources/platinum-late.json').read_text())


def key(value):
    value = unicodedata.normalize('NFKD', value).replace('♀', 'F').replace('♂', 'M')
    return re.sub('[^A-Z0-9]', '', value.upper())


IDS = (ARGS.decomp / 'generated/trainers.txt').read_text().splitlines()
SOURCES = []
for index, symbol in enumerate(IDS):
    path = ARGS.decomp / 'res/trainers/data' / (symbol.removeprefix('TRAINER_').lower() + '.json')
    if not path.exists():
        continue
    data = json.loads(path.read_text())
    SOURCES.append(dict(id=index, source=path.stem, symbol=symbol,
                        name=data['name'], trainer_class=data['class'],
                        team=[(key(mon['species'].removeprefix('SPECIES_')), mon['level'])
                              for mon in data['party']]))


def catalog_rows():
    for stage in GAME['stages']:
        for entry in stage['entries']:
            if entry['type'] == 'battle':
                yield entry['id'], None, None, entry
            elif entry['type'] in ('area_lock', 'side_area'):
                for step, stop in enumerate(entry['steps']):
                    for index, trainer in enumerate(stop.get('trainers', [])):
                        yield entry['id'], step, index, trainer


def candidates(team, name, location):
    signature = [(key(mon['species'].split(' (')[0]), mon['level']) for mon in team]
    matches = [source for source in SOURCES if source['team'] == signature
               and ((name == 'Barry' and source['trainer_class'] == 'TRAINER_CLASS_RIVAL')
                    or key(source['name']) in key(name))]
    if len(matches) > 1:
        loc = key(location or '')
        placed = [source for source in matches if loc and loc in key(source['source'])]
        if placed:
            matches = placed
    return matches


def ref(source):
    return dict(id=source['id'], source=source['source'])


def main():
    prior = {(row['entry'], row.get('step'), row.get('index')): row for row in OLD['entries']}
    rows = list(catalog_rows())
    assert len(prior) == len(OLD['entries'])
    result = []
    errors = []
    for entry, step, index, record in rows:
        old = prior.get((entry, step, index))
        if old:
            result.append(old)
            continue
        kind = 'battle' if step is None else 'trainer'
        row = dict(entry=entry, kind=kind)
        if step is not None:
            row.update(step=step, index=index)
        row.update(name=record['name'], location=record.get('location', ''))
        if record.get('participants'):
            refs = []
            for person in record['participants']:
                team = [record['team'][slot] for slot in person['slots']]
                found = candidates(team, person['name'], record.get('location'))
                if len(found) != 1:
                    errors.append((entry, step, index, person['name'],
                                   [s['source'] for s in found]))
                else:
                    refs.append(ref(found[0]))
            row['trainers'] = refs
        else:
            found = candidates(record.get('team', []), record['name'], record.get('location'))
            if len(found) != 1:
                errors.append((entry, step, index, record['name'],
                               [s['source'] for s in found]))
            else:
                row['trainers'] = [ref(found[0])]
        if record.get('starter_teams'):
            variants = {}
            for starter, value in record['starter_teams'].items():
                team = value['team'] if isinstance(value, dict) else value
                found = candidates(team, record['name'], record.get('location'))
                if len(found) != 1:
                    errors.append((entry, step, index, starter,
                                   [s['source'] for s in found]))
                else:
                    variants[starter] = [ref(found[0])]
            row['starter_trainers'] = variants
        result.append(row)
    assert len(result) == len(rows)
    if errors:
        raise SystemExit('Unresolved records:\n' + '\n'.join(map(str, errors)))
    mapped_symbols = {'TRAINER_' + ref['source'].upper()
                      for row in result for ref in row['trainers']}
    mapped_symbols.update('TRAINER_' + ref['source'].upper()
                          for row in result
                          for refs in row.get('starter_trainers', {}).values() for ref in refs)
    # A map with no cataloged trainers was previously invisible to this check.
    # Derive campaign locations from the catalog's pre-postgame encounters so
    # newly added route and cave maps must also have their trainers mapped.
    campaign_locations = {
        re.sub('[^a-z0-9]+', '_', entry['name'].lower()).strip('_')
        for stage in GAME['stages'] if not stage.get('postgame')
        for entry in stage['entries'] if entry['type'] == 'encounter'
    }
    # These maps belong to Diamond/Pearl's unused Hearthome Gym or the
    # National Pokédex section of Victory Road, outside Platinum's campaign.
    excluded_maps = {
        'hearthome_city_dp_gym_trainer_room_1',
        'hearthome_city_dp_gym_trainer_room_2',
        'victory_road_1f_room_2',
    }
    complete_maps = []
    missing_from_maps = []
    for event_file in (ARGS.decomp / 'res/field/maps').glob('*/events.json'):
        events = json.loads(event_file.read_text())
        map_symbols = {obj['trainer']['id'] for obj in events['object_events']
                       if 'trainer' in obj}
        campaign_map = (event_file.parent.name not in excluded_maps and any(
            event_file.parent.name == location
            or event_file.parent.name.startswith(location + '_')
            for location in campaign_locations
        ))
        if map_symbols & mapped_symbols or (campaign_map and map_symbols):
            missing = sorted(map_symbols - mapped_symbols)
            if missing:
                missing_from_maps.append((event_file.parent.name, missing))
            else:
                complete_maps.append(event_file.parent.name)
    mapped = dict(game='platinum', source='pret/pokeplatinum',
                  complete_maps=sorted(complete_maps), entries=result)
    output = ROOT / 'trainer_sources/platinum.json'
    rendered = json.dumps(mapped, indent=2, ensure_ascii=False) + '\n'
    if ARGS.write:
        output.write_text(rendered)
    elif not output.exists() or output.read_text() != rendered:
        raise SystemExit(f'{output} differs from source mapping; rerun with --write')
    if missing_from_maps:
        raise SystemExit('Unmapped trainers in campaign maps:\n'
                         + '\n'.join(map(str, missing_from_maps)))
    print(f'platinum: {len(rows)} mapped battles; all catalog records resolved')


if __name__ == '__main__':
    main()
