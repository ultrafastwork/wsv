<#
.SYNOPSIS
    Uninstalls wsv for this user, also when wsv itself no longer runs.

.DESCRIPTION
    The same as `wsv uninstall`, without needing wsv: closes the app, stops
    the supervisor (wsvd) and PHP with its watchdog, then deletes the install
    folder (%LOCALAPPDATA%\Programs\wsv, only if it holds .wsv-app), its PATH
    entry, its Start Menu shortcut and its entry in Windows' installed apps.
    It shows what goes and asks first.

    Your sites, their databases, the stacks (C:/tools) and their configuration
    (C:/ProgramData) are never touched. wsv's own leftovers stay unless you
    choose them: the data folder, the stored MySQL root password, the local
    certificate authority and the hosts entries of your sites.

.PARAMETER Yes
    Don't ask.

.PARAMETER DryRun
    Show what would be removed, and change nothing.

.PARAMETER RemoveData
    Also delete wsv's data folder: settings, logs, the list of your sites.

.PARAMETER RemoveMysqlPassword
    Also delete the stored MySQL root password (MySQL keeps it).

.PARAMETER RemoveCa
    Also remove the local certificate authority of HTTPS sites.

.PARAMETER RemoveHosts
    Also remove the hosts entries of wsv's sites (Windows asks for
    administrator rights).

.EXAMPLE
    irm https://raw.githubusercontent.com/ultrafastwork/wsv/main/scripts/uninstall.ps1 | iex

.EXAMPLE
    & ([scriptblock]::Create((irm https://raw.githubusercontent.com/ultrafastwork/wsv/main/scripts/uninstall.ps1))) -Yes -RemoveData
#>
[CmdletBinding()]
param(
    [switch]$Yes,
    [switch]$DryRun,
    [switch]$RemoveData,
    [switch]$RemoveMysqlPassword,
    [switch]$RemoveCa,
    [switch]$RemoveHosts
)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { throw 'Run this in PowerShell 7 (pwsh).' }

$dest = Join-Path $env:LOCALAPPDATA 'Programs\wsv'
# The same settings wsv reads (tests and sandboxes set them).
$data = if ($env:WSV_DATA_DIR) { $env:WSV_DATA_DIR } else { Join-Path $env:LOCALAPPDATA 'wsv' }
$data = [IO.Path]::GetFullPath($data)
$hostsFile = if ($env:WSV_HOSTS_FILE) { $env:WSV_HOSTS_FILE } else { "$env:SystemRoot\System32\drivers\etc\hosts" }
$credential = if ($env:WSV_CREDENTIAL_TARGET) { $env:WSV_CREDENTIAL_TARGET } else { 'wsv:mysql-root' }
$registry = if ($env:WSV_REGISTRY_ROOT) { "HKCU:\$($env:WSV_REGISTRY_ROOT)" } else { 'HKCU:' }
$startMenu = if ($env:WSV_START_MENU) { $env:WSV_START_MENU } else { [Environment]::GetFolderPath('Programs') }
$envKey = "$registry\Environment"
$appKey = "$registry\Software\Microsoft\Windows\CurrentVersion\Uninstall\wsv"

function Test-Inside([string]$Path, [string]$Folder) {
    $p = [IO.Path]::GetFullPath($Path).TrimEnd('\')
    $f = [IO.Path]::GetFullPath($Folder).TrimEnd('\')
    $p -eq $f -or $p.StartsWith("$f\", [StringComparison]::OrdinalIgnoreCase)
}

# Deletes a file or folder, trying again while a program that just ended
# still holds it.
function Remove-Path([string]$Path) {
    for ($i = 0; Test-Path -LiteralPath $Path; $i++) {
        try { Remove-Item -LiteralPath $Path -Recurse -Force }
        catch { if ($i -ge 25) { throw } else { Start-Sleep -Milliseconds 200 } }
    }
}

# --- What there is -------------------------------------------------------
$installed = Test-Path -LiteralPath $dest
if ($installed -and -not (Test-Path -LiteralPath (Join-Path $dest '.wsv-app') -PathType Leaf)) {
    throw "$dest has no .wsv-app file, so it isn't a wsv release install: nothing was changed."
}
$records = @(Get-ChildItem (Join-Path $data 'sites') -Filter *.json -File -ErrorAction SilentlyContinue |
        ForEach-Object { try { Get-Content -LiteralPath $_.FullName -Raw | ConvertFrom-Json } catch { } })
foreach ($inside in @($data) + @($records.path | Where-Object { $_ })) {
    if ($installed -and (Test-Inside $inside $dest)) {
        throw "$dest holds $inside, so it won't be deleted. Move that out first."
    }
}

$pathValue = ''
if (Test-Path $envKey) { $pathValue = [string](Get-Item $envKey).GetValue('Path', '', 'DoNotExpandEnvironmentNames') }
$pathKept = @($pathValue -split ';' | Where-Object {
        [Environment]::ExpandEnvironmentVariables($_).Trim().Trim('"').Replace('/', '\').TrimEnd('\') -ne $dest
    })
$inPath = $pathKept.Count -lt @($pathValue -split ';').Count

$lnk = Join-Path $startMenu 'wsv.lnk'
$hasLnk = (Test-Path -LiteralPath $lnk) -and
    (Test-Inside (New-Object -ComObject WScript.Shell).CreateShortcut($lnk).TargetPath $dest)
$listed = (Test-Path $appKey) -and (Get-ItemProperty $appKey).InstallLocation -eq $dest

# wsv's programs: the app and any other copy in the install folder, and
# wsvd and the PHP watchdog, which run from copies in the data folder.
function Get-WsvProcess {
    Get-Process | Where-Object {
        $_.Id -ne $PID -and $_.Path -and
        ((Test-Inside $_.Path $dest) -or (Test-Inside $_.Path (Join-Path $data 'bin')))
    }
}

$dataEntries = 'bin', 'logs', 'sites', 'tmp', 'updates', '.env', 'settings.json', 'settings.json.tmp'
$hasData = [bool]($dataEntries | Where-Object { Test-Path -LiteralPath (Join-Path $data $_) })
# Its heading names the credential always, a second line only if it exists.
$hasPassword = @(cmdkey "/list:$credential" | Select-String -SimpleMatch $credential).Count -gt 1
$ca = $null
$caFile = Join-Path $data 'ca\wsv-ca.pem'
if (Test-Path -LiteralPath $caFile) {
    try { $ca = [Security.Cryptography.X509Certificates.X509Certificate2]::CreateFromPemFile($caFile, (Join-Path $data 'ca\wsv-ca-key.pem')) } catch { }
}
$hostName = '^(?=.{1,253}$)([A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?)(\.[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*$'

# The hosts file's lines without `$Names` on 127.0.0.1; other names on a line stay.
function Remove-HostNames([string[]]$Lines, [string[]]$Names) {
    foreach ($line in $Lines) {
        $body, $comment = $line -split '(?=#)', 2
        $address, $on = @(-split $body)
        if ($address -ne '127.0.0.1' -or -not ($on | Where-Object { $_ -in $Names })) { $line; continue }
        $left = @($on | Where-Object { $_ -notin $Names })
        if ($left) { (@($address) + $left + @($comment | Where-Object { $_ })) -join ' ' }
    }
}
$hostLines = @(Get-Content -LiteralPath $hostsFile -ErrorAction SilentlyContinue)
$hostNames = @($records.domain | Where-Object { $_ -match $hostName } | Sort-Object -Unique | Where-Object {
        (Remove-HostNames $hostLines @($_)) -join "`n" -ne ($hostLines -join "`n")
    })

# --- Show it and ask -----------------------------------------------------
if (-not ($installed -or $inPath -or $hasLnk -or $listed -or $hasData -or $hasPassword -or $ca)) {
    Write-Host 'wsv is not installed for this user.'
    return
}
Write-Host 'This removes:' -ForegroundColor Cyan
if ($installed) { Write-Host "  $dest" }
if ($inPath) { Write-Host '  Its entry in your PATH' }
if ($hasLnk) { Write-Host "  Its Start Menu shortcut ($lnk)" }
if ($listed) { Write-Host "  Its entry in Windows' installed apps" }
$running = @(Get-WsvProcess)
if ($running) {
    Write-Host 'First it stops:' -ForegroundColor Cyan
    Write-Host "  $(($running.ProcessName | Sort-Object -Unique) -join ', ') (PHP stops with wsv's watchdog)"
}
Write-Host 'This stays:' -ForegroundColor Cyan
Write-Host '  Your sites and their files, their databases, the stacks (C:/tools) and their configuration (C:/ProgramData)'

$extras = @(
    @{ Name = 'RemoveData'; There = $hasData; Text = "wsv's data folder: settings, logs, the list of your sites ($data)" }
    @{ Name = 'RemoveMysqlPassword'; There = $hasPassword; Text = 'the stored MySQL root password (MySQL keeps it: note it down)' }
    @{ Name = 'RemoveCa'; There = [bool]$ca; Text = 'the certificate authority of HTTPS sites; browsers then warn about them' }
    @{ Name = 'RemoveHosts'; There = [bool]$hostNames; Text = "the hosts entries of your sites ($($hostNames -join ', '))" }
)
$chosen = @{}
foreach ($e in $extras | Where-Object There) {
    $chosen[$e.Name] = [bool](Get-Variable $e.Name -ValueOnly)
    if (-not $Yes -and -not $DryRun -and -not $chosen[$e.Name]) {
        $chosen[$e.Name] = (Read-Host "Also remove $($e.Text)? [y/N]") -match '^\s*y(es)?\s*$'
    }
    Write-Host "  $($e.Text): $($chosen[$e.Name] ? 'removed too' : 'stays')"
}
if ($DryRun) { Write-Host 'Nothing was changed.'; return }
if (-not $Yes -and (Read-Host 'Uninstall wsv? [y/N]') -notmatch '^\s*y(es)?\s*$') {
    Write-Host 'Nothing was changed.'
    return
}

# --- Do it ---------------------------------------------------------------
$problems = @()
function Invoke-Step([string]$Done, [scriptblock]$Do) {
    try { & $Do; Write-Host "OK  $Done" -ForegroundColor Green }
    catch { $script:problems += "$_"; Write-Host "!!  $_" -ForegroundColor Red }
}

# The app first: it may start wsvd, which may start PHP.
foreach ($name in 'wsv-gui', 'wsvd', '*') {
    $found = @(Get-WsvProcess | Where-Object ProcessName -Like $name)
    if ($found) {
        $found | Stop-Process -Force -ErrorAction SilentlyContinue
        $found | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue
    }
}
if (Get-WsvProcess) { throw 'A wsv program is still running (as administrator?). Close it, then run this again.' }

if ($chosen.RemoveHosts) {
    Invoke-Step "Hosts entries removed: $($hostNames -join ', ')" {
        $next = @(Remove-HostNames $hostLines $hostNames)
        try { [IO.File]::WriteAllLines($hostsFile, [string[]]$next) }
        catch [UnauthorizedAccessException] {
            # Only this edit runs as administrator. The names were checked above.
            $command = "`$ErrorActionPreference = 'Stop'; function Remove-HostNames {$(${function:Remove-HostNames})}; " +
                "`$f = '$($hostsFile.Replace("'", "''"))'; " +
                "[IO.File]::WriteAllLines(`$f, [string[]]@(Remove-HostNames @(Get-Content -LiteralPath `$f) @('$($hostNames -join "','")')))"
            $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($command))
            $p = Start-Process pwsh -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ArgumentList '-NoProfile', '-EncodedCommand', $encoded
            if ($p.ExitCode) { throw 'The hosts file could not be changed.' }
        }
    }
}
if ($chosen.RemoveCa) {
    Invoke-Step 'Local certificate authority removed' {
        $store = [Security.Cryptography.X509Certificates.X509Store]::new('Root', 'CurrentUser')
        $store.Open('ReadWrite')
        try { $store.Remove($ca) } finally { $store.Close() }
        Remove-Path (Join-Path $data 'ca')
        $script:ca = $null
    }
}
if ($chosen.RemoveMysqlPassword) {
    Invoke-Step 'Stored MySQL root password deleted' {
        cmdkey "/delete:$credential" | Out-Null
        if ($LASTEXITCODE) { throw 'The stored MySQL root password could not be deleted.' }
    }
}
if ($chosen.RemoveData) {
    Invoke-Step "wsv's data deleted from $data" {
        foreach ($entry in $dataEntries) { Remove-Path (Join-Path $data $entry) }
        # Only an empty folder goes: whatever else is in it isn't wsv's (or is
        # the certificate authority, while Windows still trusts it).
        if (-not (Get-ChildItem -LiteralPath $data -Force)) { Remove-Item -LiteralPath $data }
    }
}
if ($hasLnk) { Invoke-Step 'Start Menu shortcut deleted' { Remove-Path $lnk } }
if ($inPath) {
    Invoke-Step 'Removed from your PATH' {
        Set-ItemProperty $envKey Path ($pathKept -join ';') -Type (Get-Item $envKey).GetValueKind('Path')
        # Setting a variable the .NET way tells running programs about the change.
        [Environment]::SetEnvironmentVariable('WSV_INSTALL_PING', $null, 'User')
    }
}
if ($installed) {
    Invoke-Step "Deleted $dest" {
        if (Test-Inside (Get-Location).ProviderPath $dest) { Set-Location ([IO.Path]::GetTempPath()) }
        # The marker goes last, so a half-deleted folder can be tried again.
        Get-ChildItem -LiteralPath $dest -Force | Where-Object Name -NE '.wsv-app' | ForEach-Object { Remove-Path $_.FullName }
        Remove-Path $dest
    }
}
if ($listed -and -not (Test-Path -LiteralPath $dest)) {
    Invoke-Step "Removed from Windows' installed apps" { Remove-Item $appKey -Recurse }
}
if ($problems) { throw "wsv was not removed completely: $($problems -join ' ')" }
Write-Host 'wsv is uninstalled.' -ForegroundColor Green