"""Retention wrapper must attach only to the owned native cluster."""
import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('retention_runner', Path(__file__).with_name('run.py'))
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


class RetentionLauncherTests(unittest.TestCase):
    def test_cleanup_targets_private_cluster_and_never_stops_services(self):
        with tempfile.TemporaryDirectory() as directory:
            state = Path(directory)
            (state/'postgres').mkdir()
            (state/'postgres-password').write_text('native-test-password\n')
            (state/'postgres/postmaster.pid').write_text('123\nprivate-data\n0\n55432\n')
            env = {'DATABASE_URL': 'postgres://wrong-docker-target/db'}
            with patch.object(runner, 'STATE', state), patch.object(runner, 'environment', return_value=env), patch.object(runner, 'tool', return_value='/cargo'), patch.object(runner, 'postgres_tools', return_value={'pg_ctl': '/pg_ctl'}), patch.object(runner.subprocess, 'run', return_value=subprocess.CompletedProcess([], 0)) as command, patch.object(runner, 'run') as launched, patch.object(sys, 'argv', ['run.py', 'cleanup', '--apply']):
                runner.main()
            self.assertEqual(command.call_args.args[0], ['/pg_ctl','-D',str(state/'postgres'),'status'])
            self.assertEqual(launched.call_count, 1)
            self.assertEqual(launched.call_args.args[0][-3:], ['forecast_cleanup','--','--apply'])
            self.assertEqual(launched.call_args.args[1]['DATABASE_URL'], 'postgres://weatherapp_local:native-test-password@127.0.0.1:55432/weather_app_db')

    def test_cleanup_rejects_port_mismatch(self):
        with tempfile.TemporaryDirectory() as directory:
            state = Path(directory)
            (state/'postgres').mkdir()
            (state/'postgres-password').write_text('private\n')
            (state/'postgres/postmaster.pid').write_text('123\nprivate-data\n0\n55433\n')
            with patch.object(runner, 'STATE', state), patch.object(runner, 'environment', return_value={}), patch.object(runner, 'tool', return_value='/cargo'), patch.object(runner, 'postgres_tools', return_value={'pg_ctl': '/pg_ctl'}), patch.object(runner.subprocess, 'run', return_value=subprocess.CompletedProcess([], 0)), patch.object(runner, 'run') as launched, patch.object(sys, 'argv', ['run.py', 'cleanup']):
                with self.assertRaisesRegex(RuntimeError, 'port does not match'):
                    runner.main()
                launched.assert_not_called()


if __name__ == '__main__':
    unittest.main()
