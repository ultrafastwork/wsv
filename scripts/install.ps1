<#
.SYNOPSIS
    Installs the latest wsv release (wsv.exe and wsv-gui.exe) for this user.

.DESCRIPTION
    Downloads the release named by
    https://github.com/ultrafastwork/wsv/releases/latest/download/latest.json,
    checks the zip's SHA-256 against it, and unpacks it into
    %LOCALAPPDATA%\Programs\wsv (no admin rights needed). Adds that folder to
    your PATH (so `wsv` works in new terminals), a Start Menu shortcut for
    the app, and an entry in Windows' Settings > Apps > Installed apps (to
    uninstall it; or: wsv uninstall). From then on, wsv-gui updates itself (Settings > Updates): each
    update's manifest is checked against wsv's signing key.

    Run it again to repair or reinstall. Close wsv-gui first.

.PARAMETER Zip
    Install this release zip instead of downloading (it must hold wsv\).

.EXAMPLE
    irm https://raw.githubusercontent.com/ultrafastwork/wsv/main/scripts/install.ps1 | iex
#>
[CmdletBinding()]
param([string]$Zip)
$ErrorActionPreference = 'Stop'

$feed = 'https://github.com/ultrafastwork/wsv/releases/latest/download/latest.json'
$programs = Join-Path $env:LOCALAPPDATA 'Programs'
$dest = Join-Path $programs 'wsv'
# Tests: a key under HKCU, and a folder, to use instead of the real ones.
$registry = if ($env:WSV_REGISTRY_ROOT) { "HKCU:\$($env:WSV_REGISTRY_ROOT)" } else { 'HKCU:' }
$startMenu = if ($env:WSV_START_MENU) { $env:WSV_START_MENU } else { [Environment]::GetFolderPath('Programs') }
$work = Join-Path ([IO.Path]::GetTempPath()) "wsv-install-$PID"

if (Get-Process wsv-gui -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$dest\*" }) {
    throw 'Close wsv (its tray menu: Quit), then run this again.'
}
New-Item -ItemType Directory -Force $work, $programs | Out-Null
try {
    if (-not $Zip) {
        $manifest = Invoke-RestMethod $feed
        $asset = $manifest.platforms.'windows-x86_64'
        if (-not $asset -or -not $asset.url.StartsWith('https://')) { throw 'The release has no Windows build.' }
        Write-Host "Downloading wsv $($manifest.version)"
        $Zip = Join-Path $work 'wsv.zip'
        Invoke-WebRequest $asset.url -OutFile $Zip -MaximumRetryCount 3
        $sha = (Get-FileHash $Zip -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($sha -ne $asset.sha256) { throw "Checksum mismatch: expected $($asset.sha256), got $sha." }
    }
    $unpacked = Join-Path $work 'unpacked'
    Expand-Archive $Zip $unpacked
    $new = Join-Path $unpacked 'wsv'
    if (-not (Test-Path (Join-Path $new 'wsv-gui.exe')) -or -not (Test-Path (Join-Path $new '.wsv-app'))) {
        throw 'This is not a wsv release zip.'
    }
    # Replace the folder's contents (a running wsv.exe, e.g. the PHP
    # watchdog, is renamed aside; the app deletes it on its next start).
    New-Item -ItemType Directory -Force $dest | Out-Null
    foreach ($item in Get-ChildItem $new -Force) {
        $target = Join-Path $dest $item.Name
        if (Test-Path $target) {
            try { Remove-Item $target -Recurse -Force }
            catch { Rename-Item $target ".nsh-updater-old-$PID-$($item.Name)" }
        }
        Move-Item $item.FullName $target
    }

    # PATH (user), so `wsv` works in new terminals. Read as stored: entries
    # such as %USERPROFILE%\bin stay as they are.
    $envKey = "$registry\Environment"
    if (-not (Test-Path $envKey)) { New-Item $envKey -Force | Out-Null }
    $key = Get-Item $envKey
    $path = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    $kind = if ($path) { $key.GetValueKind('Path') } else { 'ExpandString' }
    $entries = $path -split ';' | ForEach-Object { [Environment]::ExpandEnvironmentVariables($_).Trim('"').TrimEnd('\') }
    if ($entries -notcontains $dest) {
        $next = if ($path) { "$dest;$path" } else { $dest }
        Set-ItemProperty $envKey Path $next -Type $kind
        # Setting a variable the .NET way tells running programs about the change.
        [Environment]::SetEnvironmentVariable('WSV_INSTALL_PING', $null, 'User')
        Write-Host "Added $dest to your PATH (new terminals)."
    }
    # Start Menu shortcut.
    $lnk = Join-Path $startMenu 'wsv.lnk'
    $shell = New-Object -ComObject WScript.Shell
    $s = $shell.CreateShortcut($lnk)
    $s.TargetPath = Join-Path $dest 'wsv-gui.exe'
    $s.WorkingDirectory = $dest
    $s.IconLocation = "$(Join-Path $dest 'wsv-gui.exe'),0"
    $s.Description = 'wsv: web stack for Windows'
    $s.Save()
    # Installed apps (Windows' Settings). The app keeps the version right
    # after an update: platform/windows_install.rs writes the same values.
    # Releases up to 0.3.5 have no `wsv uninstall` to name there.
    & (Join-Path $dest 'wsv.exe') uninstall --help *> $null
    if ($LASTEXITCODE -eq 0) {
        $version = (Get-Content (Join-Path $dest '.wsv-app') -Raw | ConvertFrom-Json).version
        $app = "$registry\Software\Microsoft\Windows\CurrentVersion\Uninstall\wsv"
        New-Item $app -Force | Out-Null
        $size = (Get-ChildItem $dest -File -Force | Measure-Object Length -Sum).Sum
        $text = @{
            DisplayName          = 'wsv'
            DisplayVersion       = $version
            Publisher            = 'Ultrafast Work'
            DisplayIcon          = "$dest\wsv-gui.exe,0"
            InstallLocation      = $dest
            UninstallString      = "`"$dest\wsv.exe`" uninstall"
            QuietUninstallString = "`"$dest\wsv.exe`" uninstall --yes --quiet"
            URLInfoAbout         = 'https://wsv.ultrafast.work'
        }
        foreach ($name in $text.Keys) { Set-ItemProperty $app $name $text[$name] -Type String }
        $numbers = @{ NoModify = 1; NoRepair = 1; EstimatedSize = [int]($size / 1KB) }
        foreach ($name in $numbers.Keys) { Set-ItemProperty $app $name $numbers[$name] -Type DWord }
    }
    $v = & (Join-Path $dest 'wsv.exe') --version
    Write-Host "Installed $v into $dest. Start it from the Start Menu (wsv)." -ForegroundColor Green
}
finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
