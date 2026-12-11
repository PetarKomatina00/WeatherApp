#!/usr/bin/env python3
"""Start isolated native development services without Docker (Linux/macOS)."""
import argparse
import contextlib
import errno
import fcntl
import hashlib
import json
import os
from pathlib import Path
import secrets
import shlex
import shutil
import signal
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[1]
LOCAL = ROOT / 'local-dev'
STATE = LOCAL / '.state'
STOP_TIMEOUT = 10


def load_env(path, env):
    """Read dotenv values without executing shell code or interpolating secrets."""
    if not path.exists():
        return
    for number, line in enumerate(path.read_text().splitlines(), 1):
        line = line.strip()
        if not line or line.startswith('#'):
            continue
        if line.startswith('export '):
            line = line[7:]
        key, separator, value = line.partition('=')
        key = key.strip()
        if not separator or not key.isidentifier():
            raise RuntimeError(f'Invalid variable in {path.relative_to(ROOT)}:{number}')
        # Shell-style quoting/comments, never evaluation. Unquoted URLs retain #.
        if value.strip().startswith(('"', "'")):
            parts = shlex.split(value, comments=True)
            if len(parts) > 1:
                raise RuntimeError(f'Invalid quoted value in {path.relative_to(ROOT)}:{number}')
            value = parts[0] if parts else ''
        else:
            value = value.split(' #', 1)[0].strip()
        env[key] = value


def environment():
    env = dict(os.environ)
    cargo_bin = Path(env.get('CARGO_HOME', str(Path.home()/'.cargo')))/'bin'
    env['PATH'] = str(cargo_bin)+os.pathsep+env.get('PATH','')
    # Existing shell exports take priority over shared project .env files.
    files = {}
    for path in [ROOT/'backend/.env', ROOT/'python_claude/.env']:
        load_env(path, files)
    env = {**files, **env}
    load_env(LOCAL/'.env', env)
    return env


def tool(name, override=None, env=None):
    candidate = (env or {}).get(override or '', '') or shutil.which(name, path=(env or os.environ).get('PATH'))
    if not candidate or not Path(candidate).is_file():
        raise RuntimeError(f'Missing tool: {name}. See local-dev/README.md.')
    return str(Path(candidate).absolute())


def postgres_tools(env):
    bindir = env.get('POSTGRES_BIN_DIR')
    if not bindir:
        pg_config = shutil.which('pg_config')
        if pg_config:
            bindir = subprocess.check_output([pg_config, '--bindir'], text=True).strip()
    if not bindir:
        raise RuntimeError('PostgreSQL server tools missing. Set POSTGRES_BIN_DIR.')
    tools = {name: str(Path(bindir)/name) for name in ['initdb','pg_ctl','createdb','psql']}
    if not all(Path(path).is_file() for path in tools.values()):
        raise RuntimeError('Install PostgreSQL server tools; see local-dev/README.md.')
    return tools


def free_port(port):
    with socket.socket() as probe:
        try:
            # Match server restart semantics: closed connections in TIME_WAIT
            # must not look like a running service. Never use SO_REUSEPORT.
            probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            probe.bind(('127.0.0.1', port))
            probe.listen(1)
        except OSError as error:
            if error.errno == errno.EADDRINUSE:
                raise RuntimeError(f'Port {port} is occupied. Stop its service before running local-dev.') from None
            raise RuntimeError(f'Cannot bind local port {port}; check sandbox/network permissions.') from None


def run(command, env, cwd=ROOT, quiet=False):
    # Captured errors can include connection URLs; never echo process arguments.
    result = subprocess.run(command, cwd=cwd, env=env,
                            stdout=subprocess.PIPE if quiet else None,
                            stderr=subprocess.PIPE if quiet else None)
    if result.returncode:
        raise RuntimeError('A setup command failed; check tool installation, credentials and local-dev/README.md.')


def backend_source_stamp():
    """Watch both sides of the API contract, including bundled backend data."""
    paths = [ROOT/'Cargo.lock', ROOT/'backend/Cargo.toml', ROOT/'shared/Cargo.toml', ROOT/'backend/Rocket.toml']
    for directory in [ROOT/'backend/src', ROOT/'shared/src', ROOT/'backend/data']:
        paths.extend(path for path in directory.rglob('*') if path.is_file())
    stamp = []
    for path in sorted(paths):
        try:
            info = path.stat()
            stamp.append((str(path), info.st_mtime_ns, info.st_size))
        except FileNotFoundError:
            pass  # Editors may briefly replace files while saving.
    return tuple(stamp)


class Session:
    def __init__(self, env):
        self.env = env
        self.children = []
        self.pg_started = False
        self.pg = postgres_tools(env)
        self.data = STATE/'postgres'
        self.socket_dir = STATE/'socket'

    def spawn(self, name, command, cwd=ROOT):
        log_path = STATE/f'{name}.log'
        # Record ownership before a pending terminal signal can trigger cleanup.
        previous = signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGINT, signal.SIGTERM, signal.SIGHUP})
        try:
            with log_path.open('ab') as log:
                process = subprocess.Popen(command, cwd=cwd, env=self.env,
                                           stdout=log, stderr=log, start_new_session=True,
                                           restore_signals=True,
                                           preexec_fn=lambda: signal.pthread_sigmask(signal.SIG_SETMASK, previous))
            self.children.append((name, process))
        finally:
            signal.pthread_sigmask(signal.SIG_SETMASK, previous)
        return process

    def reload_backend(self, process):
        # Compile first; an incomplete edit must not take down the working server.
        with (STATE/'backend.log').open('ab') as log:
            result = subprocess.run([tool('cargo'),'build','--locked','-p','backend','--bin','backend'],
                                    cwd=ROOT, env=self.env, stdout=log, stderr=log)
        if result.returncode:
            print('Backend build failed; previous server retained. See local-dev/.state/backend.log.', flush=True)
            return process
        with contextlib.suppress(ProcessLookupError):
            os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=STOP_TIMEOUT)
        except subprocess.TimeoutExpired:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(process.pid, signal.SIGKILL)
            process.wait()
        # Also clean up descendants if a launcher exited before its server.
        with contextlib.suppress(ProcessLookupError):
            os.killpg(process.pid, signal.SIGKILL)
        self.children = [(name, child) for name, child in self.children if child is not process]
        replacement = self.spawn('backend',[tool('cargo'),'run','--locked','-p','backend','--bin','backend'],ROOT/'backend')
        self.wait_http('http://127.0.0.1:8000/backend/camping/options',replacement,'backend')
        print('Backend reloaded with updated source and shared API types.', flush=True)
        return replacement

    def wait_http(self, url, process, name, timeout=600):
        deadline = time.monotonic()+timeout
        while time.monotonic()<deadline:
            if process.poll() is not None:
                raise RuntimeError(f'{name} exited; inspect local-dev/.state/{name}.log.')
            try:
                with urllib.request.urlopen(url, timeout=1) as response:
                    if response.status == 200:
                        return
            except (OSError, urllib.error.URLError):
                pass
            time.sleep(.25)
        raise RuntimeError(f'{name} startup timed out; inspect its local log.')

    def database(self):
        port = int(self.env.get('LOCAL_POSTGRES_PORT', '55432'))
        if not 1024<=port<=65535:
            raise RuntimeError('LOCAL_POSTGRES_PORT must be between 1024 and 65535.')
        free_port(port)
        password_file = STATE/'postgres-password'
        if not password_file.exists():
            password_file.write_text(secrets.token_urlsafe(32)+'\n')
        password = password_file.read_text().strip()
        self.socket_dir.mkdir(exist_ok=True, mode=0o700)
        if not (self.data/'PG_VERSION').exists():
            print('Initializing private local PostgreSQL data directory…', flush=True)
            run([self.pg['initdb'],'-D',str(self.data),'--username=weatherapp_local',
                 '--auth-local=trust','--auth-host=scram-sha-256',f'--pwfile={password_file}',
                 '--encoding=UTF8','--no-locale'], self.env, quiet=True)
        print(f'Starting local PostgreSQL on 127.0.0.1:{port}…', flush=True)
        options = shlex.join(['-h','127.0.0.1','-p',str(port),'-k',str(self.socket_dir)])
        self.pg_started = True
        run([self.pg['pg_ctl'],'-D',str(self.data),'-l',str(STATE/'postgres.log'),
             '-o',options,'-w','start'],self.env,quiet=True)
        database_url = f'postgres://weatherapp_local:{quote(password,safe="")}@127.0.0.1:{port}/weather_app_db'
        self.env['DATABASE_URL'] = database_url
        self.env['ROCKET_DATABASES'] = '{postgres={url='+json.dumps(database_url)+',pool_size=8}}'
        # Use the private Unix socket for administration without exposing passwords.
        command = [self.pg['psql'],'-h',str(self.socket_dir),'-p',str(port),'-U','weatherapp_local','-d','postgres','-At','-c',"SELECT 1 FROM pg_database WHERE datname='weather_app_db'"]
        exists = subprocess.check_output(command, env=self.env, text=True).strip()
        if exists != '1':
            run([self.pg['createdb'],'-h',str(self.socket_dir),'-p',str(port),'-U','weatherapp_local','weather_app_db'],self.env,quiet=True)

    def import_data(self, source, dry_run=False):
        cargo = tool('cargo')
        if not dry_run:
            diesel = tool('diesel', 'DIESEL_BIN', self.env)
            print('Applying pending local database migrations…', flush=True)
            run([diesel,'migration','--migration-dir',str(ROOT/'backend/migrations'),'run'],self.env,cwd=ROOT/'backend',quiet=True)
        print('Validating campsite export…' if dry_run else 'Importing original campsite export…', flush=True)
        run([cargo,'run','--locked','-p','backend','--bin','import_campsites','--',
             '--input',str(source),'--dry-run' if dry_run else '--apply', *([] if dry_run else ['--sync'])],self.env)

    def python_service(self, name, requirements, command):
        venv = LOCAL/f'.venv-{name}'
        python = venv/'bin/python'
        signature = hashlib.sha256(requirements.read_bytes()).hexdigest()
        marker = venv/'.requirements-sha256'
        if not python.exists():
            run([sys.executable,'-m','venv',str(venv)],self.env)
        if not marker.exists() or marker.read_text()!=signature:
            print(f'Installing {name} Python requirements…',flush=True)
            run([str(python),'-m','pip','install','-r',str(requirements)],self.env)
            marker.write_text(signature)
        return self.spawn(name,[str(python),*command],requirements.parent)

    def close(self):
        # A cargo/trunk parent may have exited while descendants still own sockets.
        # Every spawned service has its own session/PGID; never kill by port number.
        for _, process in reversed(self.children):
            with contextlib.suppress(ProcessLookupError):
                os.killpg(process.pid, signal.SIGTERM)
        deadline = time.monotonic() + STOP_TIMEOUT
        pending = {process.pid for _, process in self.children}
        while pending and time.monotonic() < deadline:
            for _, process in self.children:
                process.poll()  # Reap exited group leaders.
            for group in list(pending):
                try:
                    os.killpg(group, 0)
                except ProcessLookupError:
                    pending.remove(group)
            if pending:
                time.sleep(.05)
        for group in pending:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(group, signal.SIGKILL)
        for _, process in self.children:
            process.wait()
        if self.pg_started:
            subprocess.run([self.pg['pg_ctl'],'-D',str(self.data),'-m','fast','-w','stop'],
                           env=self.env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            self.pg_started = False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('mode',choices=['start','import','cleanup'])
    parser.add_argument('--no-ai',action='store_true',help='Start map/weather without Python AI services')
    parser.add_argument('--input',type=Path,default=ROOT/'tmp/serbia-campsites.json')
    parser.add_argument('--dry-run',action='store_true',help='Import validation only; no services or writes')
    parser.add_argument('--apply', action='store_true', help='Actually delete expired forecasts (cleanup mode only)')
    args = parser.parse_args()
    if args.apply and args.mode != 'cleanup':
        parser.error('--apply is supported only for cleanup')
    if args.dry_run and args.mode!='import':
        parser.error('--dry-run is supported only for import')
    env=environment()
    tool('cargo')
    if args.mode == 'cleanup':
        if args.dry_run:
            parser.error('cleanup previews by default; omit --dry-run')
        # Attach only to the private cluster; never start/stop services or inherit
        # backend/.env DATABASE_URL, which may target the Docker database.
        password_file = STATE/'postgres-password'
        if not password_file.is_file():
            raise RuntimeError('Start native local-dev first; private database credentials are missing.')
        port = int(env.get('LOCAL_POSTGRES_PORT', '55432'))
        if not 1024 <= port <= 65535:
            raise RuntimeError('LOCAL_POSTGRES_PORT must be between 1024 and 65535.')
        password = password_file.read_text().strip()
        if not password:
            raise RuntimeError('Private database credentials are empty.')
        pg = postgres_tools(env)
        running = subprocess.run([pg['pg_ctl'], '-D', str(STATE/'postgres'), 'status'], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if running.returncode:
            raise RuntimeError('Native local PostgreSQL is not running; start local-dev first.')
        metadata = (STATE/'postgres/postmaster.pid').read_text().splitlines()
        if len(metadata) < 4 or metadata[3] != str(port):
            raise RuntimeError('Native PostgreSQL port does not match this configuration; check LOCAL_POSTGRES_PORT.')
        env['DATABASE_URL'] = f'postgres://weatherapp_local:{quote(password,safe="")}@127.0.0.1:{port}/weather_app_db'
        run([tool('cargo'),'run','--locked','-p','backend','--bin','forecast_cleanup','--', *(['--apply'] if args.apply else [])], env)
        return
    source=args.input.resolve(strict=True)
    if args.dry_run:
        run([tool('cargo'),'run','--locked','-p','backend','--bin','import_campsites','--',
             '--input',str(source),'--dry-run'],env)
        return
    if os.geteuid()==0:
        raise RuntimeError('Run local-dev as your normal user, without sudo.')
    tool('diesel','DIESEL_BIN',env)
    postgres_tools(env)
    if args.mode=='start':
        frontend_config=json.loads((ROOT/'frontend/config.json').read_text())
        if frontend_config.get('backend_url')!='http://127.0.0.1:8000/backend':
            raise RuntimeError('Set frontend/config.json backend_url to http://127.0.0.1:8000/backend for native development.')
        trunk=tool('trunk','TRUNK_BIN',env)
        redis=tool('redis-server')
        required=['AUTH0_DOMAIN','CLIENT_ID','CLIENT_SECRET','AUDIENCE']
        if not args.no_ai:
            required.append('ANTHROPIC_API_KEY')
        missing=[key for key in required if not env.get(key)]
        if missing:
            raise RuntimeError('Set these variables in local-dev/.env: '+', '.join(missing))
        ports=[8000,8001,int(env.get('LOCAL_POSTGRES_PORT','55432')),
               int(env.get('LOCAL_REDIS_PORT','56379')),*([8002,8003] if not args.no_ai else [])]
        if len(set(ports))!=len(ports) or any(not 1024<=port<=65535 for port in ports):
            raise RuntimeError('Local service ports must be distinct and between 1024 and 65535.')
        for port in ports:
            free_port(port)
    os.umask(0o077)
    STATE.mkdir(parents=True,exist_ok=True,mode=0o700)
    with (STATE/'session.lock').open('a') as lock:
        try:
            fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        except BlockingIOError:
            raise RuntimeError('Another local-dev command is already running.') from None
        session=Session(env)
        def interrupted(_signum,_frame):
            raise KeyboardInterrupt
        signal.signal(signal.SIGTERM,interrupted)
        signal.signal(signal.SIGHUP,interrupted)
        try:
            session.database()
            session.import_data(source)
            if args.mode=='import':
                print('Import complete. Local data is retained; PostgreSQL will stop.',flush=True)
                return
            session.spawn('forecast-maintenance',[tool('cargo'),'run','--locked','-p','backend','--bin','forecast_cleanup','--','--apply','--watch'])
            session.spawn('catalog-watch',[tool('cargo'),'run','--locked','-p','backend','--bin','import_campsites','--','--input',str(source),'--apply','--sync','--watch'])
            redis_port=int(env.get('LOCAL_REDIS_PORT','56379'))
            if not 1024<=redis_port<=65535:
                raise RuntimeError('LOCAL_REDIS_PORT must be between 1024 and 65535.')
            free_port(redis_port)
            env.update(SECURITY_MODE='development',PUBLIC_FRONTEND_URL='http://127.0.0.1:8001',
                       PUBLIC_BACKEND_URL='http://127.0.0.1:8000/backend',
                       PYTHON_API_URL='http://127.0.0.1:8002',MCP_SERVER_URL='http://127.0.0.1:8003/mcp',
                       REDIS_URL=f'redis://127.0.0.1:{redis_port}/',REDIS_URL_DEV=f'redis://127.0.0.1:{redis_port}/',
                       ROCKET_ADDRESS='127.0.0.1',ROCKET_PORT='8000',INSTANCE_ID='backend-local')
            # Older Trunk releases require a boolean NO_COLOR value.
            env.pop('NO_COLOR',None)
            session.spawn('redis',[redis,'--bind','127.0.0.1','--port',str(redis_port),
                                  '--dir',str(STATE),'--appendonly','yes','--save',''])
            if not args.no_ai:
                session.python_service('mcp',ROOT/'mcp_server/requirements.txt',['-c',
                    'from mcp_server import MCPWeatherServer; MCPWeatherServer().run(host="127.0.0.1", port=8003)'])
                ai=session.python_service('ai',ROOT/'python_claude/requirements.txt',
                    ['-m','uvicorn','src.endpoint.request:app','--host','127.0.0.1','--port','8002'])
                session.wait_http('http://127.0.0.1:8002/openapi.json',ai,'ai',timeout=60)
            backend=session.spawn('backend',[tool('cargo'),'run','--locked','-p','backend','--bin','backend'],ROOT/'backend')
            print('Compiling/starting backend; logs: local-dev/.state/backend.log',flush=True)
            session.wait_http('http://127.0.0.1:8000/backend/camping/options',backend,'backend')
            frontend=session.spawn('frontend',[trunk,'serve','--address','127.0.0.1','--port','8001'],ROOT/'frontend')
            session.wait_http('http://127.0.0.1:8001/',frontend,'frontend')
            print('Ready: http://127.0.0.1:8001 — Ctrl+C stops local services, retaining data.',flush=True)
            backend_stamp = backend_source_stamp()
            while True:
                updated_stamp = backend_source_stamp()
                if updated_stamp != backend_stamp:
                    backend_stamp = updated_stamp
                    backend = session.reload_backend(backend)
                for name,process in session.children:
                    if process.poll() is not None:
                        raise RuntimeError(f'{name} exited; inspect local-dev/.state/{name}.log.')
                time.sleep(.5)
        finally:
            # Repeated Ctrl+C must not interrupt shutdown halfway through.
            for signum in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
                signal.signal(signum, signal.SIG_IGN)
            session.close()


if __name__=='__main__':
    try:
        main()
    except KeyboardInterrupt:
        print('\nLocal services stopped; data retained.')
    except (RuntimeError, OSError, ValueError):
        # Do not include URLs, provider keys or database passwords in failures.
        error=sys.exc_info()[1]
        if isinstance(error,RuntimeError):
            print(str(error),file=sys.stderr)
        else:
            print('Local setup failed. Check paths, permissions and installed tools; see local-dev/README.md.',file=sys.stderr)
        sys.exit(1)
