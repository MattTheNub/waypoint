"""Map HeartGold and SoulSilver catalog battles to exact trainer archive IDs.

Use pret/pokeheartgold's files/poketool/trainer/trainers.json as the source.
Every cataloged team, starter variant, and paired participant must match a
unique source trainer by name, species, and level.
"""

import argparse
import hashlib
import json
from pathlib import Path
import re
import tomllib
import unicodedata


PARSER = argparse.ArgumentParser(description=__doc__)
PARSER.add_argument('--source-trainers', required=True, type=Path)
PARSER.add_argument('--decomp', required=True, type=Path,
                    help='pret/pokeheartgold checkout with map headers and zone events')
PARSER.add_argument('--write', action='store_true')
ARGS = PARSER.parse_args()
ROOT = Path(__file__).parent
RAW = ARGS.source_trainers.read_bytes()
SOURCE = json.loads(RAW)['trainers']


def key(value):
    value = unicodedata.normalize('NFKD', value).replace('♀', 'F').replace('♂', 'M')
    return re.sub('[^A-Z0-9]', '', value.upper())


def candidates(team, name, trainer_class=None):
    signature = [(key(mon['species'].split(' (')[0]), mon['level']) for mon in team]
    result = []
    for trainer_id, source in enumerate(SOURCE):
        party = [(key(mon['species'].removeprefix('SPECIES_')), mon['level'])
                 for mon in source.get('party', [])]
        display = re.sub(r'\{[^}]*\}', '', source.get('name', ''))
        if (signature == party and
                ((source['class'] == trainer_class) if trainer_class else
                 key(display) in key(name))):
            result.append(trainer_id)
    return result


def catalog_rows(game):
    for stage in game['stages']:
        for entry in stage['entries']:
            if entry['type'] == 'battle':
                yield entry['id'], None, None, entry
            elif entry['type'] in ('area_lock', 'side_area'):
                for step, stop in enumerate(entry['steps']):
                    for index, trainer in enumerate(stop.get('trainers', [])):
                        yield entry['id'], step, index, trainer


def campaign_banks(kind):
    """Map Johto and the League approach, excluding postgame and event-only maps."""
    assert kind in ('events', 'scripts')
    headers = (ARGS.decomp / 'src/data/map_headers.h').read_text()
    include = {'MAPSEC_ROUTE_26', 'MAPSEC_ROUTE_27', 'MAPSEC_TOHJO_FALLS',
               'MAPSEC_VICTORY_ROAD', 'MAPSEC_INDIGO_PLATEAU'}
    exclude = {'MAPSEC_SS_AQUA', 'MAPSEC_MT_SILVER'}
    banks = set()
    pattern = (r'\.eventsBank\s*=\s*NARC_zone_event_([A-Z0-9_]+)_bin'
               if kind == 'events' else
               r'\.scriptsBank\s*=\s*(scr_seq_[A-Z0-9_]+)_bin')
    for name, body in re.findall(r'\[(MAP_[A-Z0-9_]+)\]\s*=\s*\{(.*?)\},', headers, re.S):
        # Giovanni's hidden Tohjo Falls room requires the event Celebi and is
        # outside the ordinary main-campaign path.
        if name == 'MAP_TOHJO_FALLS_HIDDEN_ROOM':
            continue
        bank = re.search(pattern, body)
        section = re.search(r'\.mapsec\s*=\s*(\w+)', body)
        region = re.search(r'\.regionNo\s*=\s*(\w+)', body)
        if not (bank and section and region):
            continue
        if ((region.group(1) == 'MAP_REGION_JOHTO' and section.group(1) not in exclude)
                or section.group(1) in include):
            banks.add(bank.group(1))
    return sorted(banks)


def audit_field_maps(mapped):
    constants = (ARGS.decomp / 'include/constants/trainers.h').read_text()
    trainer_ids = {name: int(index) for name, index in re.findall(
        r'#define (TRAINER_[A-Z0-9_]+)\s+(\d+)', constants)}
    covered = []
    missing = []
    for bank in campaign_banks('events'):
        path = ARGS.decomp / 'files/fielddata/eventdata/zone_event' / f'{bank}.json'
        events = json.loads(path.read_text())
        symbols = {symbol for obj in events.get('objects', [])
                   for symbol in re.findall(
                       r'std_trainer(?:_2)?\((TRAINER_[A-Z0-9_]+)\)',
                       str(obj.get('scriptId', '')))}
        unknown = symbols - trainer_ids.keys()
        if unknown:
            raise ValueError(f'{bank}: unknown trainer symbols {sorted(unknown)}')
        ids = {trainer_ids[symbol] for symbol in symbols}
        if ids:
            covered.append(bank)
            if ids - mapped:
                missing.append((bank, sorted(ids - mapped)))
    if missing:
        raise SystemExit('Unmapped trainers in HGSS campaign maps:\n'
                         + '\n'.join(map(str, missing)))
    return covered


def audit_field_scripts(mapped):
    constants = (ARGS.decomp / 'include/constants/trainers.h').read_text()
    trainer_ids = {name: int(index) for name, index in re.findall(
        r'#define (TRAINER_[A-Z0-9_]+)\s+(\d+)', constants)}
    covered = []
    missing = []
    for bank in campaign_banks('scripts'):
        path = ARGS.decomp / 'files/fielddata/script/scr_seq' / f'{bank}.s'
        if not path.exists():
            raise ValueError(f'Missing campaign field script {path}')
        symbols = set(re.findall(r'\bTrainerBattle\s+(TRAINER_[A-Z0-9_]+)',
                                 path.read_text()))
        unknown = symbols - trainer_ids.keys()
        if unknown:
            raise ValueError(f'{bank}: unknown trainer symbols {sorted(unknown)}')
        ids = {trainer_ids[symbol] for symbol in symbols}
        if ids:
            covered.append(bank)
            if ids - mapped:
                missing.append((bank, sorted(ids - mapped)))
    if missing:
        raise SystemExit('Unmapped scripted trainers in HGSS campaign maps:\n'
                         + '\n'.join(map(str, missing)))
    return covered


def main():
    for game_id in ('heartgold', 'soulsilver'):
        game = tomllib.loads((ROOT / f'games/{game_id}.toml').read_text())
        mapped = []
        errors = []
        for entry, step, index, record in catalog_rows(game):
            row = dict(entry=entry, step=step, index=index)
            # Cherrygrove calls the first Silver battle PASSERBY_BOY in its
            # field script; RIVAL_SILVER has duplicate species and levels but
            # a different trainer class and generated personality.
            trainer_class = 'TRAINERCLASS_PASSERBY' if entry == 'silver' else None
            if record.get('participants'):
                row['participant_sources'] = {}
                for person in record['participants']:
                    team = [record['team'][slot] for slot in person['slots']]
                    found = candidates(team, person['name'], trainer_class)
                    if len(found) != 1:
                        errors.append((entry, step, index, person['name'], found))
                    else:
                        row['participant_sources'][person['name']] = found[0]
            else:
                found = candidates(record['team'], record['name'], trainer_class)
                if len(found) != 1:
                    errors.append((entry, step, index, 'base', found))
                else:
                    row['source'] = found[0]
            variants = {}
            for starter, value in record.get('starter_teams', {}).items():
                team = value['team'] if isinstance(value, dict) else value
                found = candidates(team, record['name'], trainer_class)
                if len(found) != 1:
                    errors.append((entry, step, index, starter, found))
                else:
                    variants[starter] = found[0]
            if variants:
                row['starter_sources'] = variants
            mapped.append(row)
        if errors:
            raise SystemExit(game_id + ' unresolved records:\n' + '\n'.join(map(str, errors)))
        mapped_ids = {source for row in mapped
                      for source in ([row['source']] if 'source' in row else
                                     list(row.get('participant_sources', {}).values()))
                      + list(row.get('starter_sources', {}).values())}
        covered_maps = audit_field_maps(mapped_ids)
        covered_scripts = audit_field_scripts(mapped_ids)
        result = dict(game=game_id, source='pret/pokeheartgold',
                      source_sha256=hashlib.sha256(RAW).hexdigest(),
                      covered_field_maps=covered_maps,
                      covered_field_scripts=covered_scripts, entries=mapped)
        path = ROOT / f'trainer_sources/{game_id}.json'
        rendered = json.dumps(result, indent=2) + '\n'
        if ARGS.write:
            path.write_text(rendered)
        elif not path.exists() or path.read_text() != rendered:
            raise SystemExit(f'{path} differs from source mapping; rerun with --write')
        print(f'{game_id}: {len(mapped)} mapped battles; all catalog records resolved')


if __name__ == '__main__':
    main()
