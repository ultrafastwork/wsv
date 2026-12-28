<#
.SYNOPSIS
    Builds, packs, signs and publishes a wsv release (the app's updater reads it).

.DESCRIPTION
    1. Builds wsv.exe and wsv-gui.exe (release profile).
    2. Packs them as wsv-<version>-windows-x86_64.zip: one folder, wsv\, with
       both executables, .wsv-app (marks an install folder the updater may
       replace), LICENSE.md and README.md.
    3. Writes latest.json with `nsh update-manifest` and signs it with the
       release key (Ed25519; only its public half is in the repo, in
       assets/release-key.pub). The secret key is read from a file, never
       passed in a command line: default %USERPROFILE%\.wsv-release\wsv.secret,
       or $env:WSV_RELEASE_KEY (a path).
    4. Creates the GitHub release v<version> on ultrafastwork/wsv with the
       zip, latest.json and latest.json.sig (unless -NoPublish).

    The version comes from [workspace.package] in Cargo.toml: bump it first.
    Users' wsv-gui finds the release at
    https://github.com/ultrafastwork/wsv/releases/latest/download/latest.json.

.PARAMETER Notes
    A text file with what changed (shown in the app). Default: the commits
    since the previous tag.

.PARAMETER NoPublish
    Build and sign into the output folder only.

.PARAMETER Out
    The output folder (default: dist\<version> in Cargo's target folder).

.EXAMPLE
    pwsh scripts/release.ps1 -NoPublish
    pwsh scripts/release.ps1 -Notes notes.md
#>
[CmdletBinding()]
param(
    [string]$Notes,
    [switch]$NoPublish,
    [string]$Out
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repo = 'ultrafastwork/wsv'
$appId = 'dev.wsv.gui'
$root = Resolve-Path (Join-Path $PSScriptRoot '..')
Push-Location $root
try {
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    $tag = "v$version"
    $key = if ($env:WSV_RELEASE_KEY) { $env:WSV_RELEASE_KEY } else { Join-Path $env:USERPROFILE '.wsv-release\wsv.secret' }
    if (-not (Test-Path $key)) { throw "The release key isn't at $key (nsh keygen; see README: Releases)." }
    if (-not $NoPublish) {
        if (git status --porcelain) { throw 'Commit everything first: a release is built from a clean tree.' }
        if (gh release view $tag --repo $repo 2>$null) { throw "$tag is already released: bump the version in Cargo.toml." }
    }

    $target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    if (-not $Out) { $Out = Join-Path $target "dist\$version" }
    Write-Host "Building wsv $version" -ForegroundColor Cyan
    cargo build --release --locked -p wsv-cli -p wsv-gui
    if ($LASTEXITCODE) { throw 'The build failed.' }

    # The archive: exactly one top folder, as the updater expects.
    Remove-Item $Out -Recurse -Force -ErrorAction SilentlyContinue
    $stage = Join-Path $Out 'stage'
    $app = Join-Path $stage 'wsv'
    New-Item -ItemType Directory -Force $app | Out-Null
    Copy-Item (Join-Path $target 'release\wsv.exe'), (Join-Path $target 'release\wsv-gui.exe'), LICENSE.md, README.md $app
    [IO.File]::WriteAllText((Join-Path $app '.wsv-app'), "{ `"id`": `"$appId`", `"version`": `"$version`" }`n")
    $zip = Join-Path $Out "wsv-$version-windows-x86_64.zip"
    Compress-Archive -Path $app -DestinationPath $zip -CompressionLevel Optimal

    # The manifest, signed. nsh reads the app's id, version and updater
    # settings from an app folder's nsh.json; wsv isn't an nsh-packaged app,
    # so a stand-in folder (with an empty entry) carries them.
    $entry = Join-Path $Out 'entry'
    New-Item -ItemType Directory -Force $entry | Out-Null
    $publicKey = (Get-Content (Join-Path $root 'assets\release-key.pub') -Raw).Trim()
    $nshJson = @{ id = $appId; name = 'wsv'; version = $version; updater = @{ github = $repo; publicKey = $publicKey } }
    [IO.File]::WriteAllText((Join-Path $entry 'nsh.json'), ($nshJson | ConvertTo-Json))
    [IO.File]::WriteAllText((Join-Path $entry 'App.tsx'), "export default function App() { return null }`n")
    if (-not $Notes) {
        $Notes = Join-Path $Out 'notes.md'
        $previous = git describe --tags --abbrev=0 2>$null
        $log = if ($previous) { git log --format='- %s' "$previous..HEAD" } else { "- wsv $version" }
        [IO.File]::WriteAllText($Notes, (($log | Select-Object -First 30) -join "`n") + "`n")
    }
    nsh update-manifest $zip --entry $entry --key $key --notes $Notes `
        --base-url "https://github.com/$repo/releases/download/$tag" -o $Out
    if ($LASTEXITCODE) { throw 'nsh update-manifest failed.' }
    $manifest = Join-Path $Out 'latest.json'
    $signature = Join-Path $Out 'latest.json.sig'
    foreach ($f in $manifest, $signature) { if (-not (Test-Path $f)) { throw "Missing $f" } }
    $m = Get-Content $manifest -Raw | ConvertFrom-Json
    $sha = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($m.version -ne $version -or $m.platforms.'windows-x86_64'.sha256 -ne $sha) { throw 'The manifest does not match the archive.' }
    # The app's own check: the signature against the key built into wsv-gui.
    $env:WSV_VERIFY_RELEASE = $Out
    cargo test --release --locked -p wsv-gui --lib update::tests::built_release_verifies -- --exact --quiet
    $failed = $LASTEXITCODE
    Remove-Item Env:WSV_VERIFY_RELEASE
    if ($failed) { throw 'The signed manifest does not verify with assets/release-key.pub.' }
    Write-Host "Signed: $manifest" -ForegroundColor Green

    if ($NoPublish) {
        Write-Host "Not published. Files: $Out"
        return
    }
    gh release create $tag $zip $manifest $signature --repo $repo --title "wsv $version" --notes-file $Notes --target (git rev-parse HEAD)
    if ($LASTEXITCODE) { throw 'gh release create failed.' }
    Write-Host "Released ${tag}: https://github.com/$repo/releases/tag/$tag" -ForegroundColor Green
}
finally {
    Pop-Location
}
