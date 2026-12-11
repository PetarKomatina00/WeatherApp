#!/usr/bin/env python3
"""Exercise real retention SQL/processes in a disposable PostgreSQL container.

Build first: cargo build --locked -p backend --bin forecast_cleanup
Run: python3 scripts/check_forecast_retention.py
No application database or provider is contacted. Docker is required.
"""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
from urllib.parse import urlsplit, urlunsplit
import uuid

ROOT = Path(__file__).resolve().parents[1]
LABEL = 'weatherapp.test=forecast-maintenance'
LOCK_ID = int('5745415448455234', 16)


def command(args, data=None):
    result = subprocess.run(args, input=data, text=True, capture_output=True, timeout=40)
    if result.returncode:
        raise RuntimeError('Disposable test command failed: ' + args[0])
    return result.stdout.strip()


def wait_for(check, message, seconds=15):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if check():
            return
        time.sleep(.15)
    raise AssertionError(message)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--config', type=Path, help='Reuse only an explicitly labelled disposable container')
    args = parser.parse_args()
    binary = ROOT / 'target/debug/forecast_cleanup'
    if not binary.is_file():
        raise RuntimeError('Build forecast_cleanup first.')
    owned = args.config is None
    if owned:
        name = 'weatherapp-forecast-test-pg-' + uuid.uuid4().hex[:12]
        command(['docker', 'run', '-d', '--name', name, '--label', LABEL,
                 '--tmpfs', '/var/lib/postgresql/data:rw,size=256m',
                 '-e', 'POSTGRES_PASSWORD=forecast-test-only', '-e', 'POSTGRES_DB=forecast_test',
                 '-p', '127.0.0.1::5432', 'postgres:17'])
        port = command(['docker', 'port', name, '5432/tcp']).rsplit(':', 1)[1]
        config = {'pg_container': name,
                  'TEST_FORECAST_DATABASE_URL': f'postgres://postgres:forecast-test-only@127.0.0.1:{port}/forecast_test'}
    else:
        config = json.loads(args.config.read_text())
        name = config['pg_container']
    # Refuse any unlabelled/application container, even with an operator-supplied config.
    assert name.startswith('weatherapp-forecast-test-pg-')
    assert command(['docker', 'inspect', '--format', '{{index .Config.Labels "weatherapp.test"}}', name]) == 'forecast-maintenance'

    def sql(statement):
        return command(['docker', 'exec', '-i', name, 'psql', '-X', '-v', 'ON_ERROR_STOP=1',
                        '-U', 'postgres', '-d', 'forecast_test', '-At'], statement)

    camp, source = str(uuid.uuid4()), str(uuid.uuid4())
    env = {**os.environ, 'DATABASE_URL': config['TEST_FORECAST_DATABASE_URL']}
    children = []
    try:
        wait_for(lambda: subprocess.run(['docker', 'exec', name, 'pg_isready', '-U', 'postgres', '-d', 'forecast_test'],
                                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0,
                 'Disposable PostgreSQL did not become ready')
        if owned:
            for path in sorted((ROOT / 'backend/migrations').glob('*/up.sql')):
                sql(path.read_text() + '\n;\n')
        sql(f"""INSERT INTO campsites(id,name,latitude,longitude) VALUES ('{camp}','Retention fixture',44.8,20.4);
            INSERT INTO campsite_sources(id,campsite_id,source,external_id,source_url)
            VALUES ('{source}','{camp}','manual','{camp}','https://example.invalid');
            INSERT INTO campsite_contacts(campsite_id,contact_type,value,source_id)
            VALUES ('{camp}','email','test@example.invalid','{source}');
            INSERT INTO campsite_forecast_snapshots(campsite_id,fetched_at,provider,document)
            SELECT '{camp}',now()-age,'OpenWeather','{{}}'::jsonb
            FROM unnest(ARRAY[interval '49 hours',interval '48 hours 5 minutes',interval '47 hours 55 minutes',interval '60 minutes',interval '10 minutes']) age;""")

        def count():
            return int(sql(f"SELECT count(*) FROM campsite_forecast_snapshots WHERE campsite_id='{camp}'"))

        def invoke(*flags):
            result = subprocess.run([str(binary), *flags], env=env, text=True, capture_output=True, timeout=12)
            assert result.returncode == 0, 'Retention CLI failed'
            return result.stdout

        assert count() == 5
        assert 'eligible=2' in invoke()
        assert count() == 5, 'Preview must not delete'
        assert 'deleted=2' in invoke('--apply')
        assert count() == 3, 'Recent and fallback snapshots must survive'
        assert sql(f"SELECT count(*) FROM campsites WHERE id='{camp}'") == '1'
        assert sql(f"SELECT count(*) FROM campsite_contacts WHERE campsite_id='{camp}'") == '1'
        assert 'deleted=0' in invoke('--apply'), 'Repeated cleanup is harmless'
        print('PASS: preview, 48-hour cutoff, repeat cleanup, camp/contact preservation')

        lock_name = 'forecast-retention-test-' + uuid.uuid4().hex
        holder = subprocess.Popen(['docker', 'exec', name, 'psql', '-X', '-U', 'postgres', '-d', 'forecast_test',
                                   '-c', f"SET application_name='{lock_name}'; SELECT pg_advisory_lock({LOCK_ID}); SELECT pg_sleep(30);"],
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        children.append(holder)
        try:
            wait_for(lambda: sql(f'SELECT pg_try_advisory_lock({LOCK_ID})') == 'f', 'Lock holder did not start')
            assert 'skipped; another cleanup owns the lock' in invoke('--apply')
        finally:
            sql(f"SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE application_name='{lock_name}'")
            holder.wait(timeout=5)
        print('PASS: separate process cannot overlap an existing cleanup')

        def old_snapshot():
            ident = str(uuid.uuid4())
            sql(f"INSERT INTO campsite_forecast_snapshots(id,campsite_id,fetched_at,provider,document) VALUES ('{ident}','{camp}',now()-interval '49 hours','OpenWeather','{{}}')")
            return ident

        with tempfile.TemporaryFile(mode='w+') as log:
            ident = old_snapshot()
            worker = subprocess.Popen([str(binary), '--apply', '--watch', '--interval-seconds', '1'],
                                      env=env, stdout=log, stderr=log)
            children.append(worker)
            try:
                wait_for(lambda: sql(f"SELECT count(*) FROM campsite_forecast_snapshots WHERE id='{ident}'") == '0', 'Startup cleanup failed')
                ident = old_snapshot()
                wait_for(lambda: sql(f"SELECT count(*) FROM campsite_forecast_snapshots WHERE id='{ident}'") == '0', 'Repeated scheduled cleanup failed')
                assert worker.poll() is None
            finally:
                worker.terminate()
                worker.wait(timeout=10)
            assert worker.returncode == 0, 'SIGTERM must stop watch mode cleanly'
            log.seek(0)
            assert log.read().count('deleted=') >= 2
        print('PASS: startup and repeated automatic passes, clean SIGTERM')

        with tempfile.TemporaryFile(mode='w+') as log:
            parsed = urlsplit(env['DATABASE_URL'])
            unavailable = urlunsplit((parsed.scheme, 'postgres:test@127.0.0.1:1', parsed.path, '', ''))
            worker = subprocess.Popen([str(binary), '--apply', '--watch', '--interval-seconds', '1'],
                                      env={**env, 'DATABASE_URL': unavailable}, stdout=log, stderr=log)
            children.append(worker)
            try:
                time.sleep(1.5)
                assert worker.poll() is None, 'Transient database failure must not kill watch mode'
            finally:
                worker.terminate()
                worker.wait(timeout=10)
            log.seek(0)
            output = log.read()
            assert output.count('retention failed') >= 2
            assert 'postgres://' not in output and 'postgresql://' not in output
        print('PASS: unavailable database retries without printing credentials')
        spec = importlib.util.spec_from_file_location('forecast_test_local_runner', ROOT / 'local-dev/run.py')
        runner = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(runner)
        original_state = runner.STATE
        with tempfile.TemporaryDirectory() as directory:
            runner.STATE = Path(directory)
            session = runner.Session(env)
            try:
                child = session.spawn('forecast-maintenance', [str(binary), '--apply', '--watch', '--interval-seconds', '1'])
                wait_for(lambda: (runner.STATE / 'forecast-maintenance.log').stat().st_size > 0,
                         'Native-owned worker did not run')
                assert child.poll() is None
            finally:
                session.close()
                runner.STATE = original_state
            assert child.poll() is not None, 'Native session cleanup must stop its maintenance worker'
        print('PASS: native session shutdown stops its owned worker process group')
    finally:
        for child in children:
            if child.poll() is None:
                child.terminate()
                child.wait(timeout=10)
        if owned:
            command(['docker', 'rm', '-f', name])
        else:
            sql(f"DELETE FROM campsite_contacts WHERE campsite_id='{camp}'; DELETE FROM campsite_sources WHERE id='{source}'; DELETE FROM campsites WHERE id='{camp}';")


if __name__ == '__main__':
    main()
