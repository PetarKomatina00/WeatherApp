#!/usr/bin/env python3
"""Isolated catalog migration/import test. Requires Docker and a built importer."""
import json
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

def main():
    subprocess.run(['cargo', 'build', '--locked', '-p', 'backend', '--bin', 'import_campsites', '--offline'], cwd=ROOT, check=True)
    docker('run', '-d', '--rm', '--name', NAME, '-e', 'POSTGRES_PASSWORD=catalog-test-only', '-p', '127.0.0.1::5432', 'postgres:17')
    try:
        for _ in range(60):
            if subprocess.run(['docker', 'exec', NAME, 'pg_isready', '-h', '127.0.0.1', '-U', 'postgres'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
                break
            time.sleep(0.5)
        else:
            raise RuntimeError('Test database did not start')
        sql((ROOT / 'backend/migrations/2026-12-08-120000_create_campsite_catalog/up.sql').read_text())
        port = json.loads(docker('inspect', NAME))[0]['NetworkSettings']['Ports']['5432/tcp'][0]['HostPort']
        env = dict(os.environ, DATABASE_URL=f'postgres://postgres:catalog-test-only@127.0.0.1:{port}/postgres')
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
