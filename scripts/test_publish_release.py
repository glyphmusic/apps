import hashlib
import importlib.util
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('publisher', Path(__file__).with_name('publish-release.py'))
publisher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publisher)

targets_spec = importlib.util.spec_from_file_location('release_targets', Path(__file__).with_name('release-targets.py'))
release_targets = importlib.util.module_from_spec(targets_spec)
targets_spec.loader.exec_module(release_targets)


class PublicationTests(unittest.TestCase):
    @unittest.skipUnless(shutil.which('minisign') and shutil.which('sh'), 'requires minisign and sh')
    def test_failed_mac_can_resume_without_replacing_published_platforms(self):
        # Simulate the release API, but actually sign and verify with a disposable key.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / 'scripts').mkdir()
            shutil.copy(Path(__file__).with_name('sign-release.sh'), root / 'scripts')
            # Minisign 2 defaults to SLH-DSA. Glyph release keys are Ed25519.
            version = subprocess.check_output(['minisign', '-v'], text=True, stderr=subprocess.STDOUT)
            ed25519 = ['-E'] if 'minisign 2.' in version else []
            subprocess.run(['minisign', '-G', *ed25519, '-W', '-p', 'release-key.pub', '-s', 'test.key'],
                           cwd=root, check=True, stdout=subprocess.DEVNULL)
            files = {}
            draft = True

            def github(*args):
                nonlocal draft
                if args[:2] == ('release', 'upload'):
                    for path in map(Path, args[5:]):
                        self.assertNotIn(path.name, files)
                        files[path.name] = path.read_bytes()
                elif args[:2] == ('release', 'download'):
                    folder = Path(args[args.index('--dir') + 1])
                    for name, data in files.items():
                        if '--pattern' not in args or name == args[args.index('--pattern') + 1]:
                            (folder / name).write_bytes(data)
                elif args[:3] == ('api', '--method', 'PATCH'):
                    draft = False
                else:
                    self.assertEqual(args, ('api', 'repos/test/apps/releases/42'))
                    return json.dumps(dict(draft=draft, prerelease=True, tag_name='v1.2.3', assets=[
                        dict(name=n, digest='sha256:' + hashlib.sha256(b).hexdigest()) for n, b in files.items()]))

            def fixture(folder, names):
                folder.mkdir()
                for name in names:
                    (folder / name).write_bytes(name.encode())
                    (folder / (name + '.sha256')).write_text(publisher.digest(folder / name) + '  ' + name)
                return folder

            args = ('test/apps', 'v1.2.3', '42')
            targets = {'desktop', 'android'}
            mac = 'x86_64-apple-darwin'
            previous = Path.cwd()
            try:
                os.chdir(root)
                with patch.object(publisher, 'gh', github), patch.dict(os.environ, GLYPH_RELEASE_KEY=Path('test.key').read_text()):
                    for platform in sorted(publisher.platforms_for(targets) - {mac}):
                        folder = fixture(Path(platform), publisher.platform_assets('1.2.3', platform))
                        publisher.publish_platform(*args, folder, platform)
                    self.assertFalse(draft)
                    self.assertIn('glyph-1.2.3-android.apk', files)
                    all_files = fixture(Path('combined'), publisher.expected_assets('apps', '1.2.3', targets))
                    with self.assertRaisesRegex(ValueError, 'inventory'):
                        publisher.finish(*args, all_files, targets)
                    self.assertNotIn('SHA256SUMS.txt', files)
                    first = files.copy()
                    for attempt in ('mac', 'retry'):
                        folder = fixture(Path(attempt), publisher.platform_assets('1.2.3', mac))
                        publisher.publish_platform(*args, folder, mac)
                    publisher.finish(*args, all_files, targets)
                    self.assertTrue(first.items() <= files.items())
                    self.assertIn('SHA256SUMS.txt.minisig', files)
            finally:
                os.chdir(previous)

    def test_app_releases_are_latest_unless_marked_stable(self):
        with tempfile.TemporaryDirectory() as tmp:
            channel = Path(tmp) / 'RELEASE_CHANNEL'
            self.assertFalse(publisher.is_stable('apps', 'v1.2.3', channel))
            channel.write_text('latest', encoding='utf-8')
            self.assertFalse(publisher.is_stable('apps', 'v1.2.3', channel))
            channel.write_text('stable', encoding='utf-8')
            self.assertTrue(publisher.is_stable('apps', 'v1.2.3', channel))
            self.assertFalse(publisher.is_stable('apps', 'v1.2.3-beta', channel))
            self.assertTrue(publisher.is_stable('server', 'v1.2.3', Path(tmp) / 'missing'))

    def test_complete_build_and_windows_binary_marker(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            names = publisher.expected_assets('server', '0.8.0')
            for name in names:
                (root / name).write_bytes(name.encode())
                digest = hashlib.sha256(name.encode()).hexdigest()
                (root / (name + '.sha256')).write_text(f'{digest} *{name}\n')
            text = publisher.manifest(root, names)
            self.assertEqual(len(text.splitlines()), 6)
            for name in names:
                self.assertIn(f'  {name}\n', text)
            changed = next(iter(names))
            (root / changed).write_bytes(b'different run')
            with self.assertRaisesRegex(ValueError, 'checksum mismatch'):
                publisher.manifest(root, names)

    def test_missing_extra_wrong_name_and_duplicate_entries(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            name = 'exact.zip'
            (root / name).write_bytes(b'content')
            digest = hashlib.sha256(b'content').hexdigest()
            sidecar = root / (name + '.sha256')
            with self.assertRaisesRegex(ValueError, 'inventory'):
                publisher.manifest(root, {name})
            for entry in [f'{digest}  other.zip\n', f'{digest}  {name}\n' * 2]:
                sidecar.write_text(entry)
                with self.assertRaisesRegex(ValueError, 'checksum mismatch'):
                    publisher.manifest(root, {name})
            sidecar.write_text(f'{digest}  {name}\n')
            (root / 'unexpected.zip').write_bytes(b'extra')
            with self.assertRaisesRegex(ValueError, 'inventory'):
                publisher.manifest(root, {name})

    def test_published_release_and_interrupted_upload_cannot_be_overwritten(self):
        with self.assertRaisesRegex(ValueError, 'already published'):
            publisher.require_unpublished({'draft': False, 'assets': []})
        with self.assertRaisesRegex(ValueError, 'already contains assets'):
            publisher.require_unpublished({'draft': True, 'assets': [{'name': 'old.zip'}]})
        publisher.require_unpublished({'draft': True, 'assets': []})

    def test_app_inventory_includes_every_installer_and_android(self):
        names = publisher.expected_assets('apps', '0.8.0')
        self.assertEqual(len(names), 19)
        self.assertIn('glyph-0.8.0-linux-x64.AppImage', names)
        self.assertIn('glyph-0.8.0-linux-arm64.AppImage', names)
        self.assertIn('glyph-0.8.0-android.apk', names)
        self.assertIn('glyph-0.8.0-android-hyperos.apk', names)
        self.assertIn('glyph-0.8.0-android-originos.apk', names)
        self.assertIn('glyph-0.8.0-wearos.apk', names)
        self.assertIn('glyph-0.8.0-play-aab.zip', names)
        self.assertIn('glyph-0.8.0-windows-x64-setup.exe', names)
        self.assertTrue(all('0.8.0' in name for name in names))

    def test_partial_app_inventory_and_target_detection(self):
        wear_only = publisher.expected_assets('apps', '0.18.0', {'wearos'})
        self.assertEqual(wear_only, {'glyph-0.18.0-wearos.apk', 'glyph-0.18.0-play-aab.zip'})

        desktop_only = publisher.expected_assets('apps', '0.18.0', {'desktop'})
        self.assertEqual(len(desktop_only), 14)
        self.assertNotIn('glyph-0.18.0-wearos.apk', desktop_only)
        self.assertNotIn('glyph-0.18.0-play-aab.zip', desktop_only)

        desktop_android = publisher.expected_assets('apps', '0.18.0', {'desktop', 'android'})
        self.assertEqual(len(desktop_android), 18)
        self.assertNotIn('glyph-0.18.0-wearos.apk', desktop_android)
        self.assertIn('glyph-0.18.0-play-aab.zip', desktop_android)

        self.assertEqual(release_targets.classify_paths(['mobile/glyph-wear/app/src/Main.kt']), {'wearos'})
        self.assertEqual(release_targets.classify_paths(['crates/glyph-tauri/src/main.rs']), {'desktop'})
        self.assertEqual(release_targets.classify_paths(['.github/workflows/release-build.yml']), {'desktop'})
        self.assertEqual(release_targets.classify_paths(['mobile/android/app/src/MainActivity.java']), {'android'})
        self.assertEqual(release_targets.classify_paths(['glyph-ui/src/App.svelte']), {'desktop', 'android'})
        self.assertEqual(release_targets.classify_paths(['CHANGELOG.md', 'Cargo.toml'], False, False), set())
        self.assertFalse(release_targets.diff_has_non_version_changes(
            '@@ -5 +5 @@\n-version = "0.17.4"\n+version = "0.17.5"\n'
        ))
        self.assertTrue(release_targets.diff_has_non_version_changes(
            '@@ -10 +10 @@\n-tokio = "1.0"\n+tokio = "1.1"\n'
        ))


if __name__ == '__main__':
    unittest.main()
