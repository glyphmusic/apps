import hashlib
import importlib.util
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location('publisher', Path(__file__).with_name('publish-release.py'))
publisher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publisher)

targets_spec = importlib.util.spec_from_file_location('release_targets', Path(__file__).with_name('release-targets.py'))
release_targets = importlib.util.module_from_spec(targets_spec)
targets_spec.loader.exec_module(release_targets)


class PublicationTests(unittest.TestCase):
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
