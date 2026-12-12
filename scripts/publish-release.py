"""Publish signed platform sets and a combined manifest without replacing assets."""
import argparse
import hashlib
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path


APP_TARGETS = {'desktop', 'android', 'wearos'}


def parse_app_targets(raw):
    if raw is None:
        return set(APP_TARGETS)
    chosen = {part.strip().lower() for part in raw.split(',') if part.strip()}
    unknown = chosen - APP_TARGETS
    if unknown or not chosen:
        raise ValueError(f'Unknown app release targets: {sorted(unknown) or raw}')
    return chosen


DESKTOP = {
    'x86_64-unknown-linux-gnu': 'linux-x64',
    'aarch64-unknown-linux-gnu': 'linux-arm64',
    'x86_64-apple-darwin': 'macos-x64',
    'aarch64-apple-darwin': 'macos-arm64',
    'x86_64-pc-windows-msvc': 'windows-x64',
}


def platform_assets(version, platform):
    prefix = f'glyph-{version}-'
    if platform == 'play':
        return {prefix + 'play-aab.zip'}
    if platform == 'wearos':
        return {prefix + 'wearos.apk'}
    if platform == 'android':
        return {prefix + 'android' + suffix + '.apk' for suffix in ('', '-hyperos', '-originos')}
    installer = DESKTOP[platform]
    if installer.startswith('windows'):
        return {prefix + platform + '.zip', prefix + installer + '-setup.exe'}
    extensions = ['dmg'] if installer.startswith('macos') else ['deb', 'rpm', 'AppImage']
    return {prefix + platform + '.tar.gz'} | {prefix + installer + '.' + ext for ext in extensions}


def expected_assets(kind, version, app_targets=None):
    targets = list(DESKTOP)
    prefix = {'server': 'glyph-server', 'apps': 'glyph', 'rdlp': 'r-dlp'}[kind]
    if kind != 'apps':
        names = {f'{prefix}-{version}-{target}.{"zip" if "windows" in target else "tar.gz"}'
                 for target in targets}
        if kind == 'server':
            names.add(f'glyph-server-{version}.tgz')
        return names

    selected = set(APP_TARGETS) if app_targets is None else set(app_targets)
    unknown = selected - APP_TARGETS
    if unknown or not selected:
        raise ValueError(f'Unknown app release targets: {sorted(unknown)}')
    return set().union(*(platform_assets(version, p) for p in platforms_for(selected)))


def platforms_for(selected):
    platforms = set(selected)
    if 'desktop' in platforms:
        platforms.remove('desktop')
        platforms.update(DESKTOP)
    if platforms & {'android', 'wearos'}:
        platforms.add('play')
    return platforms


def digest(file):
    with file.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def manifest(directory, expected):
    files = {p.name for p in directory.iterdir() if p.is_file()}
    if files != expected | {name + '.sha256' for name in expected}:
        raise ValueError('Release artifact inventory does not match the expected platform set')
    lines = []
    for name in sorted(expected):
        match = re.fullmatch(r'([a-fA-F0-9]{64})[ \t]+\*?([^\r\n]+)\r?\n?',
                             (directory / (name + '.sha256')).read_text())
        if not match or match[2] != name or match[1].lower() != digest(directory / name):
            raise ValueError(f'Release checksum mismatch: {name}')
        lines.append(f'{match[1].lower()}  {name}\n')
    return ''.join(lines)


def gh(*args):
    return subprocess.check_output(['gh', *args], text=True)


def require_unpublished(release):
    if not release.get('draft'):
        raise ValueError('Refusing to modify an already published release; use a new version')
    if release.get('assets'):
        raise ValueError('Draft already contains assets; review the interrupted release before retrying')


def is_stable(kind, tag, channel_file=Path('RELEASE_CHANNEL')):
    """Apps releases go out as pre-releases (the "Latest" update channel)
    unless RELEASE_CHANNEL says "stable"; a tag with a suffix (v1.2.3-beta)
    is always a pre-release. Server and r-dlp releases stay stable."""
    if '-' in tag:
        return False
    if kind != 'apps':
        return True
    return channel_file.exists() and channel_file.read_text(encoding='utf-8').strip().lower() == 'stable'


def prepare(repo, tag):
    # Only the run that reserved this draft gets its ID. Never adopt another run.
    existing = json.loads(gh('release', 'list', '--repo', repo, '--limit', '100', '--json', 'tagName'))
    if any(r['tagName'] == tag for r in existing):
        raise ValueError('Release or draft exists. Retry failed jobs in the original run.')
    gh('release', 'create', tag, '--repo', repo, '--verify-tag', '--draft', '--prerelease',
       '--notes-file', 'RELEASE_NOTES.md')
    release = json.loads(gh('release', 'view', tag, '--repo', repo, '--json', 'databaseId,isDraft'))
    if not release['isDraft']:
        raise ValueError('Expected a new draft')
    print(f"release_id={release['databaseId']}")


def remote_assets(repo, tag, release_id):
    release = json.loads(gh('api', f'repos/{repo}/releases/{int(release_id)}'))
    if release['tag_name'] != tag or not release['prerelease']:
        raise ValueError('Release identity or channel changed')
    return release['draft'], {a['name']: a['digest'] for a in release['assets']}


def append_verified(repo, tag, release_id, directory, names):
    # GitHub rejects duplicate filenames. A retry may only reuse identical bytes.
    _, assets = remote_assets(repo, tag, release_id)
    hashes = {name: 'sha256:' + digest(directory / name) for name in names}
    missing = []
    for name, value in hashes.items():
        if name not in assets:
            missing.append(str(directory / name))
        elif assets[name] != value:
            raise ValueError(f'Cannot replace existing asset: {name}')
    if missing:
        gh('release', 'upload', tag, '--repo', repo, *missing)
    draft, assets = remote_assets(repo, tag, release_id)
    if any(assets.get(name) != value for name, value in hashes.items()):
        raise ValueError('Uploaded digests differ from the verified build')
    return draft


def append_signed(repo, tag, release_id, directory, filename, content):
    sums = directory / filename
    sums.write_text(content, encoding='utf-8', newline='\n')
    sig = filename + '.minisig'
    _, assets = remote_assets(repo, tag, release_id)
    if sig in assets:
        # Minisign uses randomness. Verify the original signature on retries.
        gh('release', 'download', tag, '--repo', repo, '--pattern', sig, '--dir', str(directory))
        subprocess.run(['sh', 'scripts/sign-release.sh', str(sums), repo, tag, 'verify'], check=True)
    else:
        subprocess.run(['sh', 'scripts/sign-release.sh', str(sums), repo, tag], check=True)
    append_verified(repo, tag, release_id, directory, [filename, sig])


def publish_platform(repo, tag, release_id, directory, platform):
    names = platform_assets(tag[1:], platform)
    content = manifest(directory, names)
    # Clients can see an installer only after both verification files exist.
    append_signed(repo, tag, release_id, directory, f'SHA256SUMS-{platform}.txt', content)
    if append_verified(repo, tag, release_id, directory, names) and platform != 'play':
        gh('api', '--method', 'PATCH', f'repos/{repo}/releases/{int(release_id)}',
           '-F', 'draft=false', '-f', 'make_latest=false')


def finish(repo, tag, release_id, directory, targets):
    names = expected_assets('apps', tag[1:], targets)
    content = manifest(directory, names)
    platforms = platforms_for(targets)
    draft, assets = remote_assets(repo, tag, release_id)
    checks = {f'SHA256SUMS-{p}.txt{ext}' for p in platforms for ext in ('', '.minisig')}
    required = names | checks
    allowed = required | {'SHA256SUMS.txt', 'SHA256SUMS.txt.minisig'}
    if draft or not required <= assets.keys() <= allowed:
        raise ValueError('Incomplete or unexpected platform inventory')
    if any(assets[n] != 'sha256:' + digest(directory / n) for n in names):
        raise ValueError('Published assets differ from the workflow artifacts')
    # Verify the complete remote inventory independently before signing for older apps.
    with tempfile.TemporaryDirectory(prefix='glyph-release-verify-') as tmp:
        gh('release', 'download', tag, '--repo', repo, '--dir', tmp)
        downloaded = Path(tmp)
        for name in required:
            if 'sha256:' + digest(downloaded / name) != assets[name]:
                raise ValueError(f'Remote release checksum mismatch: {name}')
        for platform in platforms:
            sums = downloaded / f'SHA256SUMS-{platform}.txt'
            subset = platform_assets(tag[1:], platform)
            expected = ''.join(f'{digest(directory / n)}  {n}\n' for n in sorted(subset))
            if sums.read_bytes() != expected.encode():
                raise ValueError(f'Unexpected checksum list for {platform}')
            subprocess.run(['sh', 'scripts/sign-release.sh', str(sums), repo, tag, 'verify'], check=True)
    append_signed(repo, tag, release_id, directory, 'SHA256SUMS.txt', content)
    _, assets = remote_assets(repo, tag, release_id)
    if assets.keys() != allowed:
        raise ValueError('Final inventory mismatch')


def publish(kind, tag, repo, directory, app_targets=None):
    if not re.fullmatch(r'v\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?', tag):
        raise ValueError('Invalid release tag')
    expected = expected_assets(kind, tag[1:], app_targets=app_targets)
    stable = is_stable(kind, tag)
    content = manifest(directory, expected)
    sums = directory / 'SHA256SUMS.txt'
    sums.write_text(content, encoding='utf-8', newline='\n')
    subprocess.run(['sh', 'scripts/sign-release.sh', str(sums), repo, tag], check=True)
    # API absence must be a genuine 404, never an authentication/network error.
    lookup = subprocess.run(['gh', 'api', f'repos/{repo}/releases/tags/{tag}'],
                            text=True, capture_output=True)
    if lookup.returncode == 0:
        require_unpublished(json.loads(lookup.stdout))
    elif 'HTTP 404' not in lookup.stderr:
        raise RuntimeError(lookup.stderr)
    else:
        gh('release', 'create', tag, '--repo', repo, '--verify-tag', '--draft',
           '--notes-file', 'RELEASE_NOTES.md', *([] if stable else ['--prerelease']))
    # No clobber: concurrent or resumed publishers fail closed.
    uploads = sorted(expected | {'SHA256SUMS.txt', 'SHA256SUMS.txt.minisig'})
    gh('release', 'upload', tag, '--repo', repo, *(str(directory / n) for n in uploads))
    with tempfile.TemporaryDirectory(prefix='glyph-release-verify-') as tmp:
        gh('release', 'download', tag, '--repo', repo, '--dir', tmp)
        downloaded = Path(tmp)
        if {p.name for p in downloaded.iterdir()} != set(uploads):
            raise ValueError('Remote release inventory differs from the verified build')
        for name in uploads:
            if digest(downloaded / name) != digest(directory / name):
                raise ValueError(f'Remote release checksum mismatch: {name}')
    gh('release', 'edit', tag, '--repo', repo, '--draft=false',
       '--latest' if stable else '--latest=false')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('kind', choices=['server', 'apps', 'rdlp'])
    parser.add_argument('tag')
    parser.add_argument('repo')
    parser.add_argument('directory', type=Path)
    parser.add_argument('--targets', default=None,
                        help='Comma-separated app targets to expect (desktop,android,wearos)')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--prepare', action='store_true')
    mode.add_argument('--platform', choices=sorted(platforms_for(APP_TARGETS)))
    args = parser.parse_args()
    if not re.fullmatch(r'v\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?', args.tag):
        parser.error('Invalid release tag')
    app_targets = parse_app_targets(args.targets) if args.kind == 'apps' and args.targets is not None else None
    release_id = os.environ.get('RELEASE_ID')
    if args.prepare:
        if not is_stable(args.kind, args.tag):
            prepare(args.repo, args.tag)
    elif args.platform:
        publish_platform(args.repo, args.tag, release_id, args.directory, args.platform)
    elif release_id:
        finish(args.repo, args.tag, release_id, args.directory, app_targets)
    else:
        publish(args.kind, args.tag, args.repo, args.directory.resolve(), app_targets=app_targets)
