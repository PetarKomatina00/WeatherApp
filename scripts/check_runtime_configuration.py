"""Validate production Compose with disposable credentials; never print env data."""
import json
import os
from pathlib import Path
import subprocess
import tomllib

ROOT=Path(__file__).resolve().parents[1]
REQUIRED=('DATABASE_URL','POSTGRES_PASSWORD','CLIENT_SECRET','ROCKET_SECRET_KEY')
FIXTURE=dict(DATABASE_URL='postgres://postgres:fixture@postgres:5432/weather_app_db',
             POSTGRES_PASSWORD='fixture',CLIENT_SECRET='fixture-oauth',
             ROCKET_SECRET_KEY='AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=')

def configuration(values):
    env={key:value for key,value in os.environ.items() if key not in REQUIRED}
    env.update(values)
    return subprocess.run(['docker','compose','--env-file','/dev/null','-f',str(ROOT/'docker-compose-prod.yml'),
                           'config','--format','json'],env=env,capture_output=True,text=True)

for missing in REQUIRED:
    values=FIXTURE.copy()
    del values[missing]
    result=configuration(values)
    assert result.returncode!=0, f'Missing {missing} must prevent startup'
result=configuration(FIXTURE)
assert result.returncode==0, 'Fixture configuration must be valid (output withheld: may contain credentials)'
services=json.loads(result.stdout)['services']
for i in range(1,4):
    env=services[f'backend-{i}']['environment']
    assert env['SECURITY_MODE']=='production'
    assert env['PUBLIC_BACKEND_URL']=='https://localhost/backend'
    assert env['PUBLIC_FRONTEND_URL']=='https://localhost'
    assert env['CLIENT_SECRET']==FIXTURE['CLIENT_SECRET']
    assert env['ROCKET_SECRET_KEY']==FIXTURE['ROCKET_SECRET_KEY']
    assert env['DATABASE_URL']==FIXTURE['DATABASE_URL']
    assert FIXTURE['DATABASE_URL'] in env['ROCKET_DATABASES']
assert not services['frontend'].get('ports')
assert services['migrate']['environment']['DATABASE_URL']==FIXTURE['DATABASE_URL']
assert services['postgres']['environment']['POSTGRES_PASSWORD']==FIXTURE['POSTGRES_PASSWORD']
assert all(port['host_ip']=='127.0.0.1' for port in services['nginx']['ports'])
assert 'oauth' not in tomllib.loads((ROOT/'config/Rocket.production.toml').read_text())['default']
for folder in ('python_claude','mcp_server'):
    assert '.env' in (ROOT/folder/'.dockerignore').read_text().splitlines()
assert 'backend/Rocket.toml' in (ROOT/'.dockerignore').read_text().splitlines()
print('PASS: required runtime secrets fail closed; three backends share supplied configuration; only the local edge publishes ports; image configs exclude env files and developer Rocket.toml')
