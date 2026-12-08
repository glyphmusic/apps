# Flatpak (Flathub)

Files for the Flathub repo `flathub/my.glyph.Glyph`:

- `my.glyph.Glyph.yml`: the manifest. It takes the `.deb` of the newest
  stable GitHub release and puts it into `/app`.
- `my.glyph.Glyph.metainfo.xml`: name, text, screenshots and releases for
  software centers.

The app ID `my.glyph.Glyph` belongs to the domain glyph.my. Flathub checks it
with a file at `https://glyph.my/.well-known/org.flathub.VerifiedApps.txt`.

## Test locally (Linux)

```bash
flatpak install -y flathub org.flatpak.Builder
git clone https://github.com/flathub/shared-modules
flatpak run org.flatpak.Builder --user --install --force-clean \
  --install-deps-from=flathub build-dir my.glyph.Glyph.yml
flatpak run my.glyph.Glyph
flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest my.glyph.Glyph.yml
flatpak run --command=flatpak-builder-lint org.flatpak.Builder appstream my.glyph.Glyph.metainfo.xml
```

## New versions

Flathub's bot (`x-checker-data`) opens a pull request in the Flathub repo
when a new stable release is out. Pre-releases are skipped. Before merging it,
add the version to `<releases>` in the metainfo file (here and there).
