#!/usr/bin/env python3
"""Isolated catalog migration/import test. Requires Docker and a built importer."""
import argparse
import hashlib
import json
import re
import os
from pathlib import Path
import subprocess
import tempfile
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
NAME = 'weather-catalog-test-' + uuid.uuid4().hex[:10]

def docker(*args, data=None):
    return subprocess.check_output(['docker', *args], input=data, text=True).strip()

def sql(statement):
    return docker('exec', '-i', NAME, 'psql', '-U', 'postgres', '-v', 'ON_ERROR_STOP=1', '-At', data=statement)

def verify_real_input(path, env):
    """Import the unchanged operator export twice into the disposable database."""
    path = path.resolve(strict=True)
    original = path.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    payload = json.loads(original)
    command = [str(ROOT / 'target/debug/import_campsites'), '--input', str(path)]
    def invoke(*flags):
        result = subprocess.run([*command, *flags], env=env, text=True,
                                capture_output=True, check=True)
        print(result.stdout, end='')
        print(result.stderr, end='')
        return result.stdout + result.stderr
    preview = invoke('--dry-run')
    match = re.search(r'Validated (\d+) campsites; skipped (\d+)', preview)
    if not match:
        raise RuntimeError('Missing validation counts')
    accepted, skipped = map(int, match.groups())
    assert accepted == len(payload['elements']), 'Every object in this export must be preserved'
    assert skipped == 0
    assert accepted + skipped == len(payload['elements'])
    assert sql('SELECT count(*) FROM campsites') == '0'
    first = invoke('--apply')
    assert f'new={accepted}, updated=0, unchanged=0' in first
    def snapshot():
        return sql("""SELECT jsonb_build_object(
          'campsites', (SELECT jsonb_agg(to_jsonb(c) ORDER BY id) FROM campsites c),
          'amenities', (SELECT jsonb_agg(to_jsonb(a) ORDER BY campsite_id) FROM campsite_amenities a),
          'sources', (SELECT jsonb_agg(jsonb_build_object('id', id, 'campsite_id', campsite_id,
             'source', source, 'external_id', external_id, 'source_url', source_url)
             ORDER BY external_id) FROM campsite_sources)
        )::text""")
    before = snapshot()
    second = invoke('--apply')
    assert f'new=0, updated=0, unchanged={accepted}' in second
    assert before == snapshot(), 'Repeated import changed stable data or identities'
    assert sql('SELECT count(*) FROM campsites') == str(accepted)
    assert sql('SELECT count(*) FROM campsite_sources') == str(accepted)
    assert sql('SELECT count(*) FROM campsite_amenities') == str(accepted)
    expected = {f'{e["type"]}/{e["id"]}': e for e in payload['elements']}
    stored = json.loads(sql("SELECT jsonb_object_agg(external_id,raw_element)::text FROM campsite_sources"))
    assert stored == expected, 'Raw source fields were lost or changed'
    unnamed = sum(not e.get('tags', {}).get('name', '').strip() for e in payload['elements'])
    assert sql('SELECT count(*) FROM campsites WHERE name IS NULL') == str(unnamed)
    assert sql("SELECT count(*) FROM campsite_sources WHERE source <> 'openstreetmap' OR field_provenance = '{}'::jsonb") == '0'
    assert sql('SELECT (SELECT count(*) FROM campsite_contacts) + (SELECT count(*) FROM campsite_prices) + (SELECT count(*) FROM campsite_rentals)') == '0'
    # Empty subsequent responses must not delete known campsites.
    with tempfile.TemporaryDirectory() as tmp:
        empty = Path(tmp) / 'empty.json'
        empty.write_text('{"elements":[]}')
        subprocess.run([str(ROOT / 'target/debug/import_campsites'), '--input', str(empty), '--apply'], env=env, check=True)
    assert before == snapshot()
    with tempfile.TemporaryDirectory() as tmp:
        watched = Path(tmp) / 'catalog.json'
        watched.write_bytes(original)
        sync_command = [str(ROOT / 'target/debug/import_campsites'), '--input', str(watched), '--apply', '--sync']
        # A malformed/empty authoritative snapshot must not erase the database.
        watched.write_text('{"elements":[]}')
        assert subprocess.run(sync_command, env=env, capture_output=True).returncode != 0
        assert before == snapshot()
        watched.write_bytes(original)
        watcher = subprocess.Popen([*sync_command, '--watch'], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            time.sleep(1)
            reduced = dict(payload, elements=payload['elements'][1:])
            # Atomic replacement reproduces editors that save by rename.
            replacement = Path(tmp) / 'replacement.json'
            replacement.write_text(json.dumps(reduced))
            replacement.replace(watched)
            deadline = time.monotonic() + 15
            while sql('SELECT count(*) FROM campsite_sources') != str(accepted - 1):
                if watcher.poll() is not None or time.monotonic() > deadline:
                    raise AssertionError('Watcher did not synchronize changed catalog')
                time.sleep(.2)
            assert sql('SELECT count(*) FROM campsites') == str(accepted - 1)
            watched.write_bytes(original)
            deadline = time.monotonic() + 15
            while sql('SELECT count(*) FROM campsite_sources') != str(accepted):
                assert time.monotonic() < deadline
                time.sleep(.2)
        finally:
            watcher.terminate()
            watcher.wait(timeout=5)
        # Another source keeps its campsite and protected values when OSM disappears.
        first_id = next(iter(expected))
        # IDs originate in validated numeric OSM identifiers, not free-form tags.
        assert re.fullmatch(r'(node|way|relation)/[0-9]+', first_id)
        sql(f"INSERT INTO campsite_sources(campsite_id,source,external_id,source_url,field_provenance) SELECT campsite_id,'manual','sync-protection-test','https://example.invalid/','{{}}'::jsonb FROM campsite_sources WHERE source='openstreetmap' AND external_id='{first_id}'")
        watched.write_text(json.dumps(dict(payload, elements=payload['elements'][1:])))
        subprocess.run(sync_command, env=env, check=True, stdout=subprocess.DEVNULL)
        assert sql("SELECT count(*) FROM campsite_sources WHERE source='manual'") == '1'
        assert sql('SELECT count(*) FROM campsites') == str(accepted)
        watched.write_bytes(original)
        subprocess.run(sync_command, env=env, check=True, stdout=subprocess.DEVNULL)
        sql("DELETE FROM campsite_sources WHERE source='manual' AND external_id='sync-protection-test'")
    print('PASS: empty sync rejected; live file replacement removes obsolete OSM records and re-adds restored records')
    assert path.read_bytes() == original, 'Original export was modified'
    print(f'PASS: real export, {len(payload["elements"])} input records, {accepted} accepted source objects, {skipped} skipped; repeat import and empty import preserve identities and values')
    print(f'Input SHA-256: {digest}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--input', type=Path, help='Verify a real OSM export instead of synthetic fixtures')
    parser.add_argument('--search-api', action='store_true', help='Also verify geographic HTTP endpoints against the isolated real catalog')
    args = parser.parse_args()
    if args.search_api and not args.input:
        parser.error('--search-api requires --input')
    subprocess.run(['cargo', 'build', '--locked', '-p', 'backend', '--bin', 'import_campsites', '--offline'], cwd=ROOT, check=True)
    docker('run', '-d', '--rm', '--name', NAME, '-e', 'POSTGRES_PASSWORD=catalog-test-only', '-p', '127.0.0.1::5432', 'postgres:17')
    try:
        for _ in range(60):
            if subprocess.run(['docker', 'exec', NAME, 'pg_isready', '-h', '127.0.0.1', '-U', 'postgres'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
                break
            time.sleep(0.5)
        else:
            raise RuntimeError('Test database did not start')
        for migration in sorted((ROOT / 'backend/migrations').glob('2026-12-08-*/up.sql')):
            sql(migration.read_text())
        port = json.loads(docker('inspect', NAME))[0]['NetworkSettings']['Ports']['5432/tcp'][0]['HostPort']
        env = dict(os.environ, DATABASE_URL=f'postgres://postgres:catalog-test-only@127.0.0.1:{port}/postgres')
        if args.input is not None:
            verify_real_input(args.input, env)
            if args.search_api:
                test_env = dict(env, TEST_CAMPING_DATABASE_URL=env['DATABASE_URL'])
                subprocess.run(['cargo','test','--locked','-p','backend','--bin','backend','--offline',
                    'rocket_routes::camping_route::tests::postgres_http_search','--','--ignored','--exact'],
                    cwd=ROOT, env=test_env, check=True)
            return
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'fixture.json'
            record = {'type':'node', 'id':1, 'lat':44, 'lon':20, 'tags':{'tourism':'camp_site', 'name':'Synthetic parser fixture; not seed data', 'toilets':'yes'}}
            def execute(apply=True):
                path.write_text(json.dumps({'elements':[record]}))
                subprocess.run([str(ROOT/'target/debug/import_campsites'), '--input', str(path), *(['--apply'] if apply else [])], env=env, check=True)
            execute(False)
            assert sql('SELECT count(*) FROM campsites') == '0'
            execute()
            original = sql('SELECT id FROM campsites')
            execute()
            assert sql('SELECT count(*) FROM campsites') == '1'
            assert sql('SELECT id FROM campsites') == original
            record['tags'].pop('toilets')
            execute()
            assert sql('SELECT has_toilet FROM campsite_amenities') == 't'
            assert sql('SELECT has_shower IS NULL FROM campsite_amenities') == 't'
            record['tags']['toilets'] = 'no'
            execute()
            assert sql('SELECT has_toilet FROM campsite_amenities') == 'f'
            sql("INSERT INTO campsite_sources(campsite_id,source,external_id,source_url,field_provenance) SELECT id,'official','test','https://example.invalid','{\"name\":{}}'::jsonb FROM campsites; UPDATE campsites SET name='Official verified name';")
            execute()
            assert sql('SELECT name FROM campsites') == 'Official verified name'
            # A trigger injects a real mid-transaction failure after the campsite insert.
            sql("CREATE FUNCTION fail_import() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'injected failure'; END $$; CREATE TRIGGER fail_import BEFORE INSERT ON campsite_amenities FOR EACH ROW EXECUTE FUNCTION fail_import();")
            record['id'] = 2
            path.write_text(json.dumps({'elements':[record]}))
            result = subprocess.run([str(ROOT/'target/debug/import_campsites'),'--input',str(path),'--apply'],env=env)
            assert result.returncode != 0
            assert sql('SELECT count(*) FROM campsites') == '1'
        print('PASS: migration, dry-run, idempotency, null preservation, explicit updates, source priority, transaction rollback')
    finally:
        docker('stop', NAME)

if __name__ == '__main__':
    main()
