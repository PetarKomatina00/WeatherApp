"""Validate replay artifacts and atomically persist documents via local psql."""
import json
import math
import os
import re
import subprocess
import urllib.parse
import uuid
from datetime import datetime
from . import avala, dunav
from .common import safe_url

ADAPTERS = {module.PROVIDER: module for module in (dunav, avala)}


def timestamp(value):
    if not isinstance(value, str):
        raise ValueError('Missing evidence timestamp')
    parsed = datetime.fromisoformat(value.replace('Z', '+00:00'))
    if parsed.tzinfo is None:
        raise ValueError('Evidence timestamp must include timezone')


def validate_result(result):
    adapter = ADAPTERS.get(result.get('provider'))
    if adapter is None or result.get('osm_external_id') != adapter.OSM_ID or result.get('official_url') != adapter.HOMEPAGE:
        raise ValueError('Unsupported provider or campsite identity')
    doc = result.get('document')
    if not isinstance(doc, dict) or set(doc) != {'fetched_at', 'sources', 'facts', 'prices'}:
        raise ValueError('Invalid enrichment document shape')
    timestamp(doc['fetched_at'])
    if not isinstance(doc['sources'], list) or not isinstance(doc['facts'], list) or not isinstance(doc['prices'], list):
        raise ValueError('Enrichment arrays expected')
    if not doc['facts'] and not doc['prices']:
        raise ValueError('Empty extraction must not replace previous findings')
    if any(not safe_url(source, adapter.HOST) for source in doc['sources']):
        raise ValueError('Non-official evidence source')
    base = {'source_url', 'evidence', 'fetched_at'}
    for kind, required in (('facts', base | {'key', 'label', 'value', 'confirmed'}), ('prices', base | {'description', 'amount', 'currency', 'charging_unit'})):
        for item in doc[kind]:
            if not isinstance(item, dict) or set(item) != required:
                raise ValueError('Invalid evidence fields')
            if not isinstance(item['evidence'], str) or not item['evidence'].strip() or len(item['evidence']) > 5000:
                raise ValueError('Missing or excessive evidence text')
            if not safe_url(item['source_url'], adapter.HOST) or item['source_url'] not in doc['sources']:
                raise ValueError('Evidence must refer to an official listed source')
            timestamp(item['fetched_at'])
            if kind == 'facts':
                if item['confirmed'] is not None and type(item['confirmed']) is not bool:
                    raise ValueError('Fact confirmation must be boolean or unknown')
                for key in ('key', 'label', 'value'):
                    if not isinstance(item[key], str) or not item[key].strip():
                        raise ValueError('Missing fact text')
            else:
                amount = item['amount']
                if amount is not None and (type(amount) not in (float, int) or not math.isfinite(amount) or amount < 0):
                    raise ValueError('Invalid price amount')
                if not isinstance(item['description'], str) or not item['description'].strip():
                    raise ValueError('Missing price description')
                for key in ('currency', 'charging_unit'):
                    if item[key] is not None and not isinstance(item[key], str):
                        raise ValueError('Invalid price terms')
    return adapter


def quote(value):
    if '\x00' in value:
        raise ValueError('NUL is not valid SQL text')
    return "'" + value.replace("'", "''") + "'"


def sql_for(results):
    commands = ['BEGIN;', "SET LOCAL standard_conforming_strings = on;"]
    seen = set()
    for result in results:
        adapter = validate_result(result)
        if adapter.PROVIDER in seen:
            raise ValueError('Repeated provider in artifact')
        seen.add(adapter.PROVIDER)
        identity, host, homepage, provider = map(quote, (adapter.OSM_ID, adapter.HOST, adapter.HOMEPAGE, adapter.PROVIDER))
        document = quote(json.dumps(result['document'], ensure_ascii=True, allow_nan=False))
        block = f"""
DECLARE target UUID; matches INTEGER;
BEGIN
  -- Prefer the known source identity; exact host lookup is the bounded fallback.
  SELECT campsite_id INTO target FROM campsite_sources
    WHERE source='openstreetmap' AND external_id={identity};
  IF target IS NULL THEN
    SELECT count(*), min(id::text)::uuid INTO matches, target FROM campsites c
    WHERE lower(substring(c.website from '^https?://(?:www[.])?([^/:?#]+)(?::443)?(?:[/?#]|$)'))={host}
       OR EXISTS (SELECT 1 FROM campsite_sources s WHERE s.campsite_id=c.id AND
          ((s.source='official_website' AND s.external_id={host}) OR
          lower(substring(s.raw_element->'tags'->>'website' from '^https?://(?:www[.])?([^/:?#]+)(?::443)?(?:[/?#]|$)'))={host} OR
          lower(substring(s.raw_element->'tags'->>'contact:website' from '^https?://(?:www[.])?([^/:?#]+)(?::443)?(?:[/?#]|$)'))={host}));
    IF matches <> 1 THEN RAISE EXCEPTION 'Official website must identify exactly one existing campsite'; END IF;
  END IF;
  IF EXISTS (SELECT 1 FROM campsite_sources WHERE source='official_website' AND external_id={host} AND campsite_id<>target) THEN
    RAISE EXCEPTION 'Official website is already assigned to a different campsite';
  END IF;
  INSERT INTO campsite_sources(campsite_id,source,external_id,source_url,field_provenance)
    VALUES(target,'official_website',{host},{homepage},'{{}}'::jsonb)
    ON CONFLICT(source,external_id) DO UPDATE SET checked_at=now(),source_url=EXCLUDED.source_url;
  INSERT INTO campsite_enrichments(campsite_id,provider,document)
    VALUES(target,{provider},{document}::jsonb)
    ON CONFLICT(campsite_id,provider) DO UPDATE SET document=EXCLUDED.document,updated_at=now()
      WHERE campsite_enrichments.document IS DISTINCT FROM EXCLUDED.document;
END;"""
        delimiter = '$crawler_' + uuid.uuid4().hex + '$'
        while delimiter in block:
            delimiter = '$crawler_' + uuid.uuid4().hex + '$'
        commands.append('DO ' + delimiter + block + delimiter + ';')
    if not results:
        raise ValueError('No crawl results to persist')
    commands.append('COMMIT;')
    return '\n'.join(commands)


def apply(results):
    sql = sql_for(results)
    env = dict(os.environ)
    # The database URL never enters a process argument, log or error output.
    url = env.pop('DATABASE_URL', None)
    if url:
        parts = urllib.parse.urlsplit(url)
        if parts.scheme not in ('postgres', 'postgresql'):
            raise ValueError('DATABASE_URL must identify PostgreSQL')
        mapping = {'PGHOST': parts.hostname, 'PGPORT': str(parts.port or 5432), 'PGUSER': urllib.parse.unquote(parts.username or ''),
                   'PGPASSWORD': urllib.parse.unquote(parts.password or ''), 'PGDATABASE': urllib.parse.unquote(parts.path.lstrip('/'))}
        env.update({key: value for key, value in mapping.items() if value})
    elif not env.get('PGDATABASE'):
        raise ValueError('Set DATABASE_URL or PostgreSQL PG* environment variables')
    env['PGCONNECT_TIMEOUT'] = '10'
    process = subprocess.run(['psql', '-X', '-w', '-v', 'ON_ERROR_STOP=1', '-q'], input=sql,
                             text=True, env=env, capture_output=True)
    if process.returncode:
        # psql errors can include a connection string or entire document; omit them.
        raise RuntimeError('Database update failed; connection details and response bodies omitted. Verify migrations, connectivity and campsite identity.')
