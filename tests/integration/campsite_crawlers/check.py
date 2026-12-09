#!/usr/bin/env python3
"""Disposable PostgreSQL test for crawler persistence; no live app database touched."""
import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import uuid

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT))
from scripts.campsite_crawlers import avala, dunav
from scripts.campsite_crawlers.common import Page
from scripts.campsite_crawlers.storage import apply

NAME = 'weather-enrichment-test-' + uuid.uuid4().hex[:10]
NOW = '2026-12-08T13:00:00Z'


def docker(*args, data=None):
    return subprocess.check_output(['docker', *args], input=data, text=True).strip()


def sql(statement):
    return docker('exec', '-i', NAME, 'psql', '-X', '-U', 'postgres', '-v', 'ON_ERROR_STOP=1', '-At', data=statement)


def result(adapter, html):
    return dict(provider=adapter.PROVIDER, osm_external_id=adapter.OSM_ID, official_url=adapter.HOMEPAGE,
                document=adapter.extract([Page(adapter.HOMEPAGE, html, NOW)], NOW))


def main():
    docker('run', '-d', '--rm', '--name', NAME, '-e', 'POSTGRES_PASSWORD=enrichment-test-only', '-p', '127.0.0.1::5432', 'postgres:17')
    try:
        for _ in range(60):
            if subprocess.run(['docker', 'exec', NAME, 'pg_isready', '-h', '127.0.0.1', '-U', 'postgres'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
                break
            time.sleep(.2)
        else:
            raise RuntimeError('Test PostgreSQL did not start')
        for path in sorted((ROOT / 'backend/migrations').glob('2026-12-08-*/up.sql')):
            sql(path.read_text())
        port = json.loads(docker('inspect', '--format', '{{json .NetworkSettings.Ports}}', NAME))['5432/tcp'][0]['HostPort']
        os.environ['DATABASE_URL'] = f'postgresql://postgres:enrichment-test-only@127.0.0.1:{port}/postgres'
        sql("""INSERT INTO campsites(name,latitude,longitude,website) VALUES('Existing OSM Dunav',44.8,20.3,'https://www.campdunav.com/'),('Existing OSM Avala',44.6,20.5,'https://www.campingbelgradeavala.com/');
INSERT INTO campsite_sources(campsite_id,source,external_id,source_url)
SELECT id,'openstreetmap',CASE WHEN name LIKE '%Dunav' THEN 'way/532336249' ELSE 'node/5901385006' END,'https://www.openstreetmap.org/' FROM campsites;""")
        results = [result(dunav, '<p>Besplatan Wi-Fi</p>'), result(avala, '<p>Adults – 9 euro</p>')]
        # A hostile delimiter is literal evidence, not executable SQL.
        results[0]['document']['facts'][0]['evidence'] = "$crawler$; DROP TABLE campsites; -- ' quote"
        apply(results)
        snapshot = sql('SELECT jsonb_agg(to_jsonb(e) ORDER BY provider)::text FROM campsite_enrichments e')
        apply(results)
        assert snapshot == sql('SELECT jsonb_agg(to_jsonb(e) ORDER BY provider)::text FROM campsite_enrichments e'), 'Repeat upsert changed document/timestamp'
        assert sql("SELECT count(*) FROM campsite_sources WHERE source='official_website'") == '2'
        assert sql("SELECT count(*) FROM campsite_sources WHERE source='official_website' AND field_provenance='{}'::jsonb") == '2'
        assert sql("SELECT count(*) FROM campsites WHERE name LIKE 'Existing OSM %'") == '2'
        assert json.loads(sql("SELECT document::text FROM campsite_enrichments WHERE provider='camp_dunav'")) == results[0]['document']
        # Without OSM identity, exactly matching canonical website still resolves.
        sql("DELETE FROM campsite_sources WHERE source='openstreetmap' AND external_id='node/5901385006'; DELETE FROM campsite_sources WHERE source='official_website' AND external_id='campingbelgradeavala.com';")
        apply([results[1]])
        assert sql('SELECT count(*) FROM campsite_enrichments') == '2'
        # Two exact host matches must never be resolved by a guessed name.
        sql("DELETE FROM campsite_sources WHERE source='official_website' AND external_id='campingbelgradeavala.com'; INSERT INTO campsites(name,latitude,longitude,website) VALUES('Ambiguous website owner',44,20,'https://campingbelgradeavala.com/');")
        try:
            apply([results[1]])
            raise AssertionError('Ambiguous host must not choose a campsite')
        except RuntimeError:
            pass
        sql("DELETE FROM campsites WHERE name='Ambiguous website owner';")
        apply([results[1]])
        # A later identity failure rolls back the entire multi-site update.
        sql("DELETE FROM campsite_sources WHERE external_id='campingbelgradeavala.com'; UPDATE campsites SET website='https://campingbelgradeavala.com:444/' WHERE name LIKE '%Avala';")
        changed = copy.deepcopy(results)
        changed[0]['document']['facts'][0]['value'] = 'must roll back'
        try:
            apply(changed)
            raise AssertionError('Invalid identity should fail transaction')
        except RuntimeError:
            pass
        assert snapshot == sql('SELECT jsonb_agg(to_jsonb(e) ORDER BY provider)::text FROM campsite_enrichments e')
        print('PASS: migration, exact identity/host lookup, SQL delimiter literal, idempotency, independent source ownership and atomic rollback')
    finally:
        docker('stop', NAME)


if __name__ == '__main__':
    main()
