"""Detect which app targets (desktop, android, wearos, ios) need to be built for a release tag."""
import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

ALL_TARGETS = ('desktop', 'android', 'wearos', 'ios')
TAG_RE = re.compile(r'^v\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?$')
VERSION_LINE_RE = re.compile(r'^version\s*=\s*"[^"]*"\s*$')

DESKTOP_PREFIXES = (
    'crates/glyph-tauri/',
    'packaging/windows/',
    'packaging/macos/',
    'packaging/linux/',
    'glyph-stream-deck/',
)
DESKTOP_FILES = {
    'config.example.toml',
    '.github/workflows/release.yml',
    '.github/workflows/release-build.yml',
    '.github/workflows/release-desktop.yml',
}

ANDROID_PREFIXES = (
    'mobile/android/',
    'crates/glyph-android/',
)
ANDROID_FILES = {
    '.github/workflows/android.yml',
}

WEAROS_PREFIXES = (
    'mobile/glyph-wear/',
)
WEAROS_FILES = {
    '.github/workflows/wearos.yml',
}

IOS_PREFIXES = (
    'mobile/ios/',
    'crates/glyph-ios/',
)
IOS_FILES = {
    '.github/workflows/ios.yml',
    'scripts/build-ios.sh',
}

SHARED_DESKTOP_ANDROID_PREFIXES = (
    'crates/glyph-app/',
    'crates/glyph-audio/',
    'crates/glyph-core/',
    'crates/glyph-errors/',
    'crates/glyph-protocol/',
    'glyph-ui/',
    'assets/',
    'vendor/',
    '.cargo/',
)


def git(*args, cwd=None):
    return subprocess.check_output(['git', *args], text=True, cwd=cwd)


def find_previous_tag(tag, cwd=None):
    """Return the newest v* release tag reachable from tag (excluding tag itself)."""
    out = git('tag', '--merged', tag, '--sort=-v:refname', 'v*', cwd=cwd)
    for line in out.splitlines():
        candidate = line.strip()
        if candidate and candidate != tag and TAG_RE.fullmatch(candidate):
            return candidate
    return None


def diff_has_non_version_changes(diff_text):
    """True if a unified diff touches any line other than `version = "..."`."""
    for line in diff_text.splitlines():
        if not line or line.startswith(('diff ', 'index ', '--- ', '+++ ', '@@ ')):
            continue
        if line[0] in ('+', '-'):
            body = line[1:].strip()
            if not body:
                continue
            if not VERSION_LINE_RE.fullmatch(body):
                return True
    return False


def classify_paths(paths, cargo_toml_non_version=False, cargo_lock_non_version=False):
    """Map changed repo-relative paths to the set of affected targets."""
    targets = set()
    for raw in paths:
        path = raw.replace('\\', '/')
        if path in WEAROS_FILES or path.startswith(WEAROS_PREFIXES):
            targets.add('wearos')
        if path in ANDROID_FILES or path.startswith(ANDROID_PREFIXES):
            targets.add('android')
        if path in IOS_FILES or path.startswith(IOS_PREFIXES):
            targets.add('ios')
        if path in DESKTOP_FILES or path.startswith(DESKTOP_PREFIXES):
            targets.add('desktop')
        if path.startswith(SHARED_DESKTOP_ANDROID_PREFIXES):
            targets.update(('desktop', 'android', 'ios'))
        if path == 'Cargo.toml' and cargo_toml_non_version:
            targets.update(('desktop', 'android', 'ios'))
        if path == 'Cargo.lock' and cargo_lock_non_version:
            targets.update(('desktop', 'android', 'ios'))
    return targets


def parse_override(raw):
    value = (raw or 'auto').strip().lower()
    if value in ('', 'auto'):
        return None
    if value == 'all':
        return set(ALL_TARGETS)
    chosen = {part.strip() for part in value.split(',') if part.strip()}
    unknown = chosen - set(ALL_TARGETS)
    if unknown or not chosen:
        raise ValueError(f'Unknown release targets: {sorted(unknown) or raw}')
    return chosen


def detect_targets(tag, override='auto', cwd=None):
    explicit = parse_override(override)
    if explicit is not None:
        ordered = [t for t in ALL_TARGETS if t in explicit]
        return ordered, None, f'override={override}'

    prev = find_previous_tag(tag, cwd=cwd)
    if not prev:
        return list(ALL_TARGETS), None, 'no previous release tag found; building all targets'

    changed = [line.strip() for line in git('diff', '--name-only', f'{prev}..{tag}', cwd=cwd).splitlines() if line.strip()]
    cargo_toml_changed = False
    cargo_lock_changed = False
    if 'Cargo.toml' in changed:
        cargo_toml_changed = diff_has_non_version_changes(
            git('diff', '-U0', f'{prev}..{tag}', '--', 'Cargo.toml', cwd=cwd)
        )
    if 'Cargo.lock' in changed:
        cargo_lock_changed = diff_has_non_version_changes(
            git('diff', '-U0', f'{prev}..{tag}', '--', 'Cargo.lock', cwd=cwd)
        )

    targets = classify_paths(changed, cargo_toml_changed, cargo_lock_changed)
    if not targets:
        return list(ALL_TARGETS), prev, f'no app source files changed since {prev}; building all targets'

    ordered = [t for t in ALL_TARGETS if t in targets]
    return ordered, prev, f'changed since {prev} ({len(changed)} files)'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('tag')
    parser.add_argument('--override', default='auto')
    parser.add_argument('--github-output', type=Path, default=None)
    args = parser.parse_args()

    targets, prev, reason = detect_targets(args.tag, override=args.override)
    target_set = set(targets)
    csv = ','.join(targets)

    print(f'Release tag: {args.tag}')
    print(f'Previous tag: {prev or "none"}')
    print(f'Decision: {csv} ({reason})')

    out_path = args.github_output or (Path(os.environ['GITHUB_OUTPUT']) if os.environ.get('GITHUB_OUTPUT') else None)
    if out_path:
        with out_path.open('a', encoding='utf-8') as f:
            for name in ALL_TARGETS:
                f.write(f'{name}={"true" if name in target_set else "false"}\n')
            f.write(f'targets={csv}\n')
            f.write(f'prev_tag={prev or ""}\n')
            f.write(f'reason={reason}\n')


if __name__ == '__main__':
    main()
