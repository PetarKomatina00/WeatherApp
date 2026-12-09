"""Focused launcher behavior checks; no installed database or network required."""
import importlib.util
import os
from pathlib import Path
import subprocess
import json
import errno
import signal
import socket
import time
import sys
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('local_dev_runner', Path(__file__).with_name('run.py'))
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


class LauncherTests(unittest.TestCase):
    def test_setup_installs_only_missing_packages_and_check_never_installs(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory=Path(tmp);binary=directory/'bin';binary.mkdir()
            log=directory/'sudo-calls'
            scripts={
                'dpkg-query': '#!/bin/bash\ncase "${@: -1}" in postgresql|postgresql-client|redis-server) exit 1;; *) printf "install ok installed";; esac\n',
                'sudo': '#!/bin/bash\nprintf "%s\\n" "$*" >> "$SETUP_TEST_LOG"\n',
                'rustup': '#!/bin/bash\necho wasm32-unknown-unknown\n',
                'cargo': '#!/bin/bash\nexit 0\n',
                'trunk': '#!/bin/bash\nexit 0\n',
                'diesel': '#!/bin/bash\nexit 0\n',
            }
            for name,content in scripts.items():
                executable=binary/name;executable.write_text(content);executable.chmod(0o755)
            env=dict(os.environ,CARGO_HOME=str(directory),SETUP_TEST_LOG=str(log))
            command=['bash',str(Path(__file__).with_name('setup.sh'))]
            check=subprocess.run([*command,'--check'],env=env,capture_output=True,text=True)
            self.assertEqual(check.returncode,1)
            self.assertFalse(log.exists())
            install=subprocess.run(command,env=env,capture_output=True,text=True)
            self.assertEqual(install.returncode,0,install.stderr)
            self.assertEqual(log.read_text().splitlines(),['apt-get update','apt-get install -y -- postgresql postgresql-client redis-server'])

    def test_port_permission_denial_is_not_reported_as_occupied(self):
        with patch.object(runner.socket,'socket') as socket_mock:
            probe=socket_mock.return_value.__enter__.return_value
            probe.bind.side_effect=OSError(errno.EPERM,'not permitted')
            with self.assertRaisesRegex(RuntimeError,'permissions'):
                runner.free_port(8000)
            probe.bind.side_effect=OSError(errno.EADDRINUSE,'occupied')
            with self.assertRaisesRegex(RuntimeError,'occupied'):
                runner.free_port(8000)

    def test_port_probe_allows_restart_after_connection_closes(self):
        with socket.socket() as server, socket.socket() as client:
            server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            server.bind(('127.0.0.1', 0))
            port = server.getsockname()[1]
            server.listen(1)
            client.connect(('127.0.0.1', port))
            connection, _ = server.accept()
            # The server actively closes, leaving its port in TIME_WAIT.
            connection.close()
            self.assertEqual(client.recv(1), b'')
        runner.free_port(port)

    def test_port_probe_rejects_running_listener_with_address_reuse(self):
        with socket.socket() as server:
            server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            server.bind(('127.0.0.1', 0))
            server.listen(1)
            with self.assertRaisesRegex(RuntimeError, 'occupied'):
                runner.free_port(server.getsockname()[1])

    def test_backend_reload_watches_shared_contract_and_backend_source(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(runner, 'ROOT', Path(tmp)):
            root = Path(tmp)
            shared = root/'shared/src/camping.rs'
            backend = root/'backend/src/main.rs'
            shared.parent.mkdir(parents=True)
            backend.parent.mkdir(parents=True)
            shared.write_text('old contract')
            backend.write_text('old server')
            initial = runner.backend_source_stamp()
            shared.write_text('new boolean contract')
            changed = runner.backend_source_stamp()
            self.assertNotEqual(initial, changed)
            backend.write_text('new request handler')
            self.assertNotEqual(changed, runner.backend_source_stamp())
            stable = runner.backend_source_stamp()
            (root/'unrelated.txt').write_text('not watched')
            self.assertEqual(stable, runner.backend_source_stamp())

    def test_failed_rebuild_keeps_previous_backend(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(runner,'STATE',Path(tmp)), patch.object(runner,'postgres_tools',return_value={}):
            session = runner.Session(dict(os.environ))
            old = object()
            session.children = [('backend', old)]
            with patch.object(runner.subprocess,'run') as build, patch.object(runner.os,'killpg') as kill, patch('builtins.print'):
                build.return_value.returncode = 1
                self.assertIs(session.reload_backend(old), old)
                kill.assert_not_called()
                self.assertEqual(session.children, [('backend', old)])

    def test_dotenv_is_data_not_shell_code(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/'.env'
            sentinel = Path(tmp)/'must-not-exist'
            path.write_text(f'export TOKEN="a b # c" # comment\nURL=https://example.invalid/#anchor\nVALUE=$(touch {sentinel})\n')
            env = {}
            runner.load_env(path,env)
            self.assertEqual(env['TOKEN'],'a b # c')
            self.assertEqual(env['URL'],'https://example.invalid/#anchor')
            self.assertIn('$(touch',env['VALUE'])
            self.assertFalse(sentinel.exists())

    def test_tool_preserves_multicall_symlink_name(self):
        with tempfile.TemporaryDirectory() as tmp:
            alias = Path(tmp)/'cargo'
            alias.symlink_to(sys.executable)
            self.assertEqual(runner.tool('cargo','CARGO',{'CARGO':str(alias)}),str(alias))

    def test_close_terminates_its_child_without_postgres(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(runner,'STATE',Path(tmp)), patch.object(runner,'postgres_tools',return_value={}):
            session = runner.Session(dict(os.environ))
            child = session.spawn('test',[sys.executable,'-c','import time; time.sleep(60)'])
            session.close()
            self.assertIsNotNone(child.poll())

    def test_close_releases_socket_after_parent_exits_and_child_ignores_term(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(runner,'STATE',Path(tmp)), patch.object(runner,'postgres_tools',return_value={}), patch.object(runner,'STOP_TIMEOUT',.2):
            ready=Path(tmp)/'ready.json'
            child_code=("import socket, signal, time, json, os; from pathlib import Path; "
                        "signal.signal(signal.SIGTERM, signal.SIG_IGN); "
                        "s=socket.socket(); s.bind(('127.0.0.1',0)); s.listen(); "
                        f"Path({str(ready)!r}).write_text(json.dumps({{'port':s.getsockname()[1],'pid':os.getpid()}})); "
                        "time.sleep(60)")
            parent_code=f'import subprocess,sys; subprocess.Popen([sys.executable,"-c",{child_code!r}])'
            session=runner.Session(dict(os.environ))
            parent=session.spawn('orphan-test',[sys.executable,'-c',parent_code])
            try:
                parent.wait(timeout=5)
                deadline=time.monotonic()+5
                while not ready.exists() and time.monotonic()<deadline:
                    time.sleep(.02)
                self.assertTrue(ready.exists(),'Child did not open its socket')
                port=json.loads(ready.read_text())['port']
                with socket.socket() as probe:
                    self.assertEqual(probe.connect_ex(('127.0.0.1',port)),0)
                session.close()
                deadline=time.monotonic()+2
                while True:
                    try:
                        with socket.socket() as probe:
                            probe.bind(('127.0.0.1',port))
                        break
                    except OSError:
                        if time.monotonic()>=deadline: raise
                        time.sleep(.02)
            finally:
                try: os.killpg(parent.pid,signal.SIGKILL)
                except ProcessLookupError: pass

    def test_quoted_secret_parse_error_does_not_echo_value(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/'.env'
            path.write_text('TOKEN="private-value" unexpected\n')
            with patch.object(runner,'ROOT',Path(tmp)):
                with self.assertRaises(RuntimeError) as error:
                    runner.load_env(path,{})
            self.assertNotIn('private-value',str(error.exception))


if __name__=='__main__':
    unittest.main()
