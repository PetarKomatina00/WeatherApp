#!/usr/bin/env python3
"""Fetch two official sites into an inspectable artifact, optionally persist it."""
import argparse
import json
import sys
from datetime import datetime, timezone
from pathlib import Path
from . import avala, dunav
from .common import Fetcher
from .storage import ADAPTERS, apply, validate_result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--site', choices=['all', *ADAPTERS], default='all')
    parser.add_argument('--output', type=Path, help='Write extracted JSON for inspection/replay')
    parser.add_argument('--input', type=Path, help='Replay a previously inspected artifact without network access')
    parser.add_argument('--apply', action='store_true', help='Persist evidence documents in PostgreSQL (DATABASE_URL or PG* env)')
    args = parser.parse_args(argv)
    try:
        if args.input:
            artifact = json.loads(args.input.read_text())
            if not isinstance(artifact, dict) or artifact.get('version') != 1 or not isinstance(artifact.get('results'), list):
                raise ValueError('Unsupported artifact format')
            if args.site != 'all':
                artifact['results'] = [r for r in artifact['results'] if r.get('provider') == args.site]
        else:
            artifact = {'version': 1, 'results': [], 'diagnostics': []}
            now = datetime.now(timezone.utc).isoformat(timespec='seconds').replace('+00:00', 'Z')
            for adapter in (dunav, avala):
                if args.site not in ('all', adapter.PROVIDER):
                    continue
                fetcher = Fetcher(adapter.HOST, now)
                fetcher.initialize_robots(adapter.HOMEPAGE)
                document = adapter.extract(adapter.discover(fetcher), now)
                result = dict(provider=adapter.PROVIDER, osm_external_id=adapter.OSM_ID, official_url=adapter.HOMEPAGE, document=document)
                validate_result(result)
                artifact['results'].append(result)
                artifact['diagnostics'].append(dict(provider=adapter.PROVIDER, requests=fetcher.count, failures=fetcher.diagnostics))
        if not artifact['results']:
            raise ValueError('No matching extraction results')
        for result in artifact['results']:
            validate_result(result)
        if args.output:
            args.output.write_text(json.dumps(artifact, ensure_ascii=False, indent=2) + '\n')
        if args.apply:
            apply(artifact['results'])
        for result in artifact['results']:
            document = result['document']
            print(f"{result['provider']}: {len(document['facts'])} facts, {len(document['prices'])} prices; " + ('persisted' if args.apply else 'not written to database'))
        if not args.output and not args.apply:
            print('Specify --output to save the extraction artifact.')
        return 0
    except (OSError, ValueError, RuntimeError, KeyError, TypeError):
        print('Crawler failed; verify official-site access, artifact shape, migrations and database connectivity. Credentials and response bodies are omitted.', file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main())
