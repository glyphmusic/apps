<#
.SYNOPSIS
    Promote a published glyph-apps release to the Stable channel.
.DESCRIPTION
    Marks the GitHub release on glyphmusic/apps as Latest (non-prerelease) and
    updates `stable_app_version` in the remote Cloudflare D1 `server_settings`
    table so `api.glyph.my/v1/health` advertises the new stable version.
.EXAMPLE
    ./scripts/promote-stable.ps1 0.16.3
#>
param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^v?\d+\.\d+\.\d+$')]
    [string]$Version
)

$ErrorActionPreference = 'Stop'

$ver = $Version.TrimStart('v')
$tag = "v$ver"
$workerDir = Join-Path $PSScriptRoot '..\..\glyph-server\crates\glyph-server-worker'

# Rolling prereleases have no combined signature until all selected platforms passed.
$release = gh release view $tag --repo glyphmusic/apps --json isDraft,assets | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $release.isDraft -or
    'SHA256SUMS.txt' -notin $release.assets.name -or
    'SHA256SUMS.txt.minisig' -notin $release.assets.name) {
    throw "Cannot promote $tag before the combined signed checksums are available."
}

Write-Host "1/2 Marking $tag as Latest (stable) on glyphmusic/apps..."
gh release edit $tag --repo glyphmusic/apps --prerelease=false --latest
if ($LASTEXITCODE -ne 0) { throw "gh release edit failed" }

# Listed as Stable in the app's "What's new" from the next build on.
$stableFile = Join-Path $PSScriptRoot '..\glyph-ui\src\lib\stable-releases.json'
$stable = @(Get-Content $stableFile -Raw | ConvertFrom-Json)
if ($ver -notin $stable) {
    ConvertTo-Json @(@($ver) + $stable) | Set-Content $stableFile
    Write-Host "Added $ver to stable-releases.json: commit it with the next change."
}

Write-Host "2/2 Updating stable_app_version to $ver in remote D1 (server_settings)..."
Push-Location $workerDir
try {
    $sql = "UPDATE server_settings SET value = json_set(value, '$.stable_app_version', '$ver') WHERE key = 'limits'; SELECT json_extract(value, '$.stable_app_version') AS stable_app_version FROM server_settings WHERE key = 'limits';"
    npx wrangler d1 execute glyph --remote --command $sql
    if ($LASTEXITCODE -ne 0) { throw "wrangler d1 execute failed" }
} finally {
    Pop-Location
}

Write-Host "Done: $tag is now Stable on GitHub and api.glyph.my (takes up to 30s for cache)."
