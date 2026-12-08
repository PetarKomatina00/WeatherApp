"""Focused launcher behavior checks; no installed database or network required."""
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('local_dev_runner', Path(__file__).with_name('run.py'))
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


class LauncherTests(unittest.TestCase):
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
