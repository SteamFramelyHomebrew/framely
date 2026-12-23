import base64
import importlib.util
import io
import json
import pathlib
import tempfile
import unittest
from unittest import mock
from types import SimpleNamespace
import subprocess
import zipfile

spec = importlib.util.spec_from_file_location('diagnostics', pathlib.Path(__file__).parents[1] / 'tools/export-diagnostics.py')
diag = importlib.util.module_from_spec(spec)
spec.loader.exec_module(diag)

class DiagnosticsTests(unittest.TestCase):
    def archive(self, root):
        result = diag.collect(root, commands=False, runtime=root / 'runtime')
        self.assertTrue(result['name'].endswith('.zip'))
        return zipfile.ZipFile(io.BytesIO(base64.b64decode(result['data'])))

    def test_casting_logs_include_failure_tails_but_exclude_media_and_access_files(self):
        with tempfile.TemporaryDirectory() as temp:
            root = pathlib.Path(temp)
            session = root/'runtime/1000/framely-session-12'
            for area, names in [('receive', ('airplay','receiver')), ('cast', ('stream','recording'))]:
                directory=session/area
                directory.mkdir(parents=True)
                for name in names:
                    (directory/(name+'.log')).write_text(name+' current')
                    (directory/(name+'.failed.log')).write_text(name+' previous failure token=PRIVATE_TOKEN')
                for name in ['frame.bin','video.mp4','events.sock','session.accept','access.json','unknown.log','recording-raw.log','recording-raw.progress']:
                    (directory/name).write_text('DO_NOT_EXPORT')
            (session/'receive/symlink.log').symlink_to(session/'receive/access.json')
            archive=self.archive(root)
            for area,names in [('receive',('airplay','receiver')),('cast',('stream','recording'))]:
                for name in names:
                    prefix='casting/1000/framely-session-12/'+area+'/'+name
                    self.assertIn(prefix+'.log',archive.namelist())
                    self.assertIn('previous failure',archive.read(prefix+'.failed.log').decode())
            text='\n'.join(archive.read(name).decode() for name in archive.namelist())
            self.assertNotIn('DO_NOT_EXPORT',text)
            self.assertNotIn('PRIVATE_TOKEN',text)

    def test_casting_export_selects_recent_sessions_by_time_not_pid(self):
        import os
        with tempfile.TemporaryDirectory() as temp:
            root=pathlib.Path(temp)
            for index in range(9):
                session=root/'runtime/1000'/('framely-session-'+str(9000-index*1000))
                (session/'receive').mkdir(parents=True)
                (session/'receive/airplay.log').write_text(str(index))
                os.utime(session,(index+1,index+1))
            archive=self.archive(root)
            self.assertNotIn('casting/1000/framely-session-9000/receive/airplay.log',archive.namelist())
            self.assertIn('casting/1000/framely-session-1000/receive/airplay.log',archive.namelist())

    def test_stopped_service_partial_logs_and_credentials(self):
        with tempfile.TemporaryDirectory() as temp:
            root = pathlib.Path(temp)
            (root / 'logs').mkdir()
            (root / 'current').mkdir()
            (root / 'current/VERSION').write_text('0.4.3-preview.2-test')
            (root / 'logs/demo.log').write_text('password=private token=secret\nAuthorization: Bearer abc.def\n{"password":"hidden"}\nhttps://user:pass@example.org\nUseful error\n')
            (root / 'network-password.json').write_text('do-not-export')
            (root / 'state.json').write_text(json.dumps({'plugins': {'demo': {'manifest': {'name':'Demo', 'version':'1.0.0'}, 'enabled': True, 'config': {'secret':'do-not-export'}}}, 'proxy': {'http': 'do-not-export'}}))
            archive = self.archive(root)
            text = '\n'.join(archive.read(n).decode() for n in archive.namelist())
            for value in ('private', 'abc.def', 'hidden', 'user:pass', 'do-not-export'):
                self.assertNotIn(value, text)
            self.assertIn('Useful error', text)
            self.assertIn('0.4.3-preview.2-test', text)
            self.assertIn('Demo', text)
            self.assertNotIn('network-password.json', archive.namelist())

    def test_corrupt_state_and_missing_logs_still_export(self):
        with tempfile.TemporaryDirectory() as temp:
            root = pathlib.Path(temp)
            (root / 'state.json').write_text('invalid')
            archive = self.archive(root)
            self.assertTrue(json.loads(archive.read('report.json'))['warnings'])
            self.assertIn('system.json', archive.namelist())

    def test_large_logs_and_symlinks(self):
        with tempfile.TemporaryDirectory() as temp:
            root = pathlib.Path(temp)
            (root / 'logs').mkdir()
            (root / 'secret').write_text('DO_NOT_FOLLOW')
            (root / 'logs/link.log').symlink_to(root / 'secret')
            (root / 'logs/large.log').write_text('X' * (diag.MAX_FILE * 2) + '\nLAST ERROR')
            archive = self.archive(root)
            self.assertNotIn('logs/link.log', archive.namelist())
            data = archive.read('logs/large.log')
            self.assertLessEqual(len(data), diag.MAX_FILE)
            self.assertTrue(data.endswith(b'LAST ERROR'))

    def test_apk_logs_summary_are_bounded_and_exclude_application_files(self):
        with tempfile.TemporaryDirectory() as temp:
            root = pathlib.Path(temp)
            home = root / 'user'
            apk = home / '.local/share/framely/apk-manager'
            (apk / 'logs').mkdir(parents=True)
            (apk / 'apks').mkdir()
            (apk / 'apks/private.apk').write_text('PRIVATE_APK_CONTENT')
            (apk / 'state.json').write_text(json.dumps({'records': {'ctx/pkg': {
                'context':'ctx', 'steamToken':'PRIVATE_BINDING_TOKEN',
                'metadata': {'package':'test.pkg', 'name':'Test app', 'icon':'PRIVATE_ICON'},
                'removed':False, 'pending':'uninstall'}}}))
            for i in range(14):
                path = apk / 'logs' / f'{i:02}.log'
                path.write_text(f'operation {i} token=PRIVATE_LOG_TOKEN')
                import os
                os.utime(path, (i + 1, i + 1))
            saved = home / '.local/share/Steam/logs/lepton-logcats/ctx'
            saved.mkdir(parents=True)
            (saved / 'logcat-crash.log').write_text('Android boot failure password=PRIVATE_PASSWORD')
            (saved / 'video.mp4').write_text('PRIVATE_MEDIA')
            (saved / 'logcat-symlink.log').symlink_to(saved / 'video.mp4')
            result = diag.collect(root, commands=False, runtime=root/'runtime', steam_home=home)
            archive = zipfile.ZipFile(io.BytesIO(base64.b64decode(result['data'])))
            self.assertIn('apk/summary.json', archive.namelist())
            self.assertIn('apk/android-saved/ctx/logcat-crash.log', archive.namelist())
            self.assertNotIn('apk/operations/00.log', archive.namelist())
            self.assertIn('apk/operations/13.log', archive.namelist())
            text = '\n'.join(archive.read(n).decode() for n in archive.namelist())
            self.assertIn('Android boot failure', text)
            self.assertIn('Test app', text)
            self.assertNotIn('PRIVATE_', text)

    def test_active_container_diagnostics_use_session_user_and_keep_timeout_output(self):
        with tempfile.TemporaryDirectory() as temp:
            root = pathlib.Path(temp)
            (root/'steam-user').write_text('teststeam')
            home = root/'user'
            user = SimpleNamespace(pw_name='teststeam', pw_dir=str(home), pw_uid=1000)
            calls = []
            def run(args, **kwargs):
                calls.append(args)
                if 'ps' in args:
                    kwargs['stdout'].write(b'lepton-active\tUp 1 minute\nlepton-stopped\tExited (0)\n')
                elif 'exec' in args:
                    kwargs['stdout'].write(b'=== boot ===\n0\n=== user ===\nRUNNING_LOCKED\n')
                    raise subprocess.TimeoutExpired(args, 8)
                return SimpleNamespace(returncode=0)
            with mock.patch.object(diag.pwd,'getpwnam',return_value=user), mock.patch.object(diag.os,'geteuid',return_value=0), mock.patch.object(diag.subprocess,'run',side_effect=run):
                result = diag.collect(root, runtime=root/'runtime')
            archive = zipfile.ZipFile(io.BytesIO(base64.b64decode(result['data'])))
            text = archive.read('apk/android-live/lepton-active.log').decode()
            self.assertIn('RUNNING_LOCKED', text)
            self.assertIn([str(root / 'current/lib/media/ffmpeg'), '-version'], calls)
            self.assertNotIn(['ffmpeg', '-version'], calls)
            executions = [a for a in calls if 'exec' in a]
            self.assertEqual(len(executions), 1)
            self.assertEqual(executions[0][:4], ['runuser','-u','teststeam','--'])
            self.assertIn('HOME='+str(home), executions[0])
            self.assertIn('XDG_RUNTIME_DIR=/run/user/1000', executions[0])
            self.assertNotIn('start', executions[0])
            self.assertTrue(any('partial output' in w for w in json.loads(archive.read('report.json'))['warnings']))
            inspections = [a for a in calls if 'inspect' in a]
            self.assertEqual(len(inspections), 1)
            self.assertIn('{{.Name}} {{json .State}}', inspections[0])
            self.assertEqual(inspections[0][-2:], ['lepton-active', 'lepton-stopped'])

    def test_registered_steam_launch_survives_old_stopped_containers(self):
        with tempfile.TemporaryDirectory() as temp:
            root = pathlib.Path(temp)
            (root/'steam-user').write_text('teststeam')
            home = root/'user'
            apk = home/'.local/share/framely/apk-manager'
            apk.mkdir(parents=True)
            (apk/'state.json').write_text(json.dumps({'records': {'game': {
                'steamLaunch': True, 'steamAppId': 2147483649}}}))
            user = SimpleNamespace(pw_name='teststeam', pw_dir=str(home), pw_uid=1000)
            def run(args, **kwargs):
                if 'ps' in args:
                    for i in range(70):
                        kwargs['stdout'].write(f'lepton-old{i}\tExited (137)\n'.encode())
                    kwargs['stdout'].write(b'lepton-steamlaunch-2147483649\tExited (137)\n')
                if 'inspect' in args:
                    self.assertIn('lepton-steamlaunch-2147483649', args)
                    self.assertNotIn('lepton-old69', args)
                    kwargs['stdout'].write(b'recent failure')
                return SimpleNamespace(returncode=0)
            with mock.patch.object(diag.pwd,'getpwnam',return_value=user), mock.patch.object(diag.subprocess,'run',side_effect=run):
                result = diag.collect(root, runtime=root/'runtime')
            archive = zipfile.ZipFile(io.BytesIO(base64.b64decode(result['data'])))
            self.assertEqual(archive.read('apk/container-states.txt'), b'recent failure')

    def test_saved_crashes_survive_busy_contexts_and_read_failures_are_reported(self):
        import os
        with tempfile.TemporaryDirectory() as temp:
            root = pathlib.Path(temp)
            home = root / 'user'
            saved = home / '.local/share/Steam/logs/lepton-logcats'
            for context in range(6):
                directory = saved / str(context)
                directory.mkdir(parents=True)
                for buffer in ('main', 'system', 'radio', 'kernel', 'crash'):
                    path = directory / ('logcat-' + buffer + '.log')
                    path.write_text('logcat: Logcat read failure: No such file or directory' if context == 0 and buffer == 'crash' else f'{context} {buffer}')
                    os.utime(path, (context + 1, context + 1))
            result = diag.collect(root, commands=False, runtime=root/'runtime', steam_home=home)
            archive = zipfile.ZipFile(io.BytesIO(base64.b64decode(result['data'])))
            for context in range(6):
                self.assertIn(f'apk/android-saved/{context}/logcat-crash.log', archive.namelist())
            self.assertTrue(any('absence of a crash is unverified' in w for w in json.loads(archive.read('report.json'))['warnings']))

if __name__ == '__main__':
    unittest.main()
