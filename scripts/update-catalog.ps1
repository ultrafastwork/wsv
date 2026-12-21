<#
.SYNOPSIS
    Brings catalog/stacks.json up to the stacks' newest upstream releases.

.DESCRIPTION
    For each stack, reads the releases its upstream announces (the stack's
    "upstream" sources in the catalog, the same ones `wsv stack outdated`
    reads). For every branch the catalog lists (PHP 8.5, MySQL 8.4, ...) whose
    upstream has a newer release, it makes the new release's URLs from the
    catalog's newest one in that branch (the version swapped in), downloads
    each build over HTTPS, hashes it (SHA-256) and replaces the old release
    with it. A platform whose build doesn't exist upstream (404) keeps the old
    release. A new branch is only reported: add it with -Add.

    The catalog is embedded in wsv: after this, run the tests, rebuild and
    release (scripts/release.ps1) so users get it through the app's updater.

.PARAMETER Stack
    Only these stacks (nginx, php, mysql, redis, valkey, mailpit).

.PARAMETER Add
    Add a release of a new branch beside the existing ones, e.g.
    "mysql=9.7.4.1": its URLs come from the catalog's newest release of each
    platform, with the version and the branch folder (MySQL-8.4) swapped.

.PARAMETER Platform
    With -Add: only these platforms (e.g. macos-x86_64).

.PARAMETER Default
    With -Add: make the added release the stack's default.

.PARAMETER DryRun
    Report what would change; download and write nothing.

.EXAMPLE
    pwsh scripts/update-catalog.ps1
    pwsh scripts/update-catalog.ps1 -Stack php -DryRun
    pwsh scripts/update-catalog.ps1 -Add mysql=9.7.4.1
#>
[CmdletBinding()]
param(
    [string[]]$Stack,
    [string]$Add,
    [string[]]$Platform,
    [switch]$Default,
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
# `pwsh -File` passes "a,b" as one string.
$Stack = @($Stack | ForEach-Object { $_ -split ',' } | Where-Object { $_ })

$catalogPath = Join-Path $PSScriptRoot '..\catalog\stacks.json' | Resolve-Path
$catalog = Get-Content $catalogPath -Raw | ConvertFrom-Json
$work = Join-Path ([IO.Path]::GetTempPath()) "wsv-catalog-$PID"
$headers = @{ 'User-Agent' = 'wsv-update-catalog' }
$changed = $false

function Get-Parts([string]$v) { $v.Split('.') | ForEach-Object { [long]$_ } }
function Compare-Version([string]$a, [string]$b) {
    $pa = @(Get-Parts $a); $pb = @(Get-Parts $b)
    for ($i = 0; $i -lt [Math]::Max($pa.Count, $pb.Count); $i++) {
        $x = if ($i -lt $pa.Count) { $pa[$i] } else { 0 }
        $y = if ($i -lt $pb.Count) { $pb[$i] } else { 0 }
        if ($x -ne $y) { return [Math]::Sign($x - $y) }
    }
    0
}
# A version's branch: its first $script:parts parts (the source's branch_parts).
$script:parts = 2
function Get-Branch([string]$v) { ($v.Split('.') | Select-Object -First $script:parts) -join '.' }
function Get-Newest([string[]]$versions) {
    $best = $null
    foreach ($v in $versions) { if ($null -eq $best -or (Compare-Version $v $best) -gt 0) { $best = $v } }
    $best
}

# The versions a source announces (the same scan as wsv-core's upstream.rs).
function Read-Upstream($source) {
    $page = (Invoke-WebRequest $source.url -Headers $headers -TimeoutSec 60).Content
    $prefix, $suffix = $source.pattern -split '\{version\}', 2
    $rx = [regex]::Escape($prefix) + '([0-9][0-9.]*)'
    $found = foreach ($m in [regex]::Matches($page, $rx)) {
        $v = $m.Groups[1].Value.TrimEnd('.')
        $after = $page.Substring($m.Groups[1].Index + $v.Length)
        if ($v -match '^\d+(\.\d+)*$' -and $after.StartsWith($suffix)) { $v }
    }
    @($found | Sort-Object -Unique)
}

function Get-OsOf([string]$platform) { $platform.Split('-')[0] }

# The SHA-256 upstream itself publishes for $url, over HTTPS: windows.php.net's
# releases.json, or a GitHub release asset's digest. $null: none (Nginx,
# MySQL, static-php), so the file is downloaded and hashed instead.
$script:published = @{}
function Get-PublishedSha([string]$url) {
    $name = [IO.Path]::GetFileName(([uri]$url).AbsolutePath)
    if ($url -like 'https://downloads.php.net/~windows/releases/*') {
        if (-not $script:published.ContainsKey('php')) {
            $script:published.php = Invoke-RestMethod 'https://downloads.php.net/~windows/releases/releases.json' -Headers $headers -TimeoutSec 60
        }
        foreach ($branch in $script:published.php.PSObject.Properties.Value) {
            foreach ($build in $branch.PSObject.Properties.Value) {
                if ($build -is [pscustomobject] -and $build.PSObject.Properties.Name -contains 'zip' -and $build.zip.path -eq $name) {
                    return $build.zip.sha256.ToLowerInvariant()
                }
            }
        }
        return $null
    }
    if ($url -match '^https://github\.com/([^/]+/[^/]+)/releases/download/([^/]+)/') {
        $key = "$($Matches[1])@$($Matches[2])"
        if (-not $script:published.ContainsKey($key)) {
            $script:published[$key] = Invoke-RestMethod "https://api.github.com/repos/$($Matches[1])/releases/tags/$($Matches[2])" -Headers $headers -TimeoutSec 60
        }
        $asset = $script:published[$key].assets | Where-Object name -EQ $name
        if ($asset -and $asset.PSObject.Properties.Name -contains 'digest' -and $asset.digest -like 'sha256:*') {
            return $asset.digest.Substring(7).ToLowerInvariant()
        }
    }
    $null
}

# A build's archives as a list (a build is one archive or several).
function Get-Archives($build) { if ($build -is [array]) { @($build) } else { @($build) } }

# The new build: each archive's URL with the version (and branch folder)
# swapped, downloaded and hashed. $null if upstream doesn't have it.
function New-Build($build, [string]$from, [string]$to) {
    $fromBranch = Get-Branch $from; $toBranch = Get-Branch $to
    $archives = foreach ($a in (Get-Archives $build)) {
        $url = $a.url.Replace($from, $to)
        if ($fromBranch -ne $toBranch) { $url = $url.Replace("-$fromBranch/", "-$toBranch/") }
        if (-not $url.StartsWith('https://')) { throw "Not HTTPS: $url" }
        try { $null = Invoke-WebRequest $url -Method Head -Headers $headers -TimeoutSec 60 }
        catch { Write-Warning "  not upstream: $url"; return $null }
        if ($DryRun) {
            [pscustomobject]@{ url = $url; sha256 = '(dry run)' }
            continue
        }
        $sha = Get-PublishedSha $url
        if ($sha -match '^[0-9a-f]{64}$') {
            Write-Host "  published sha256 for $url"
            [pscustomobject]@{ url = $url; sha256 = $sha }
            continue
        }
        New-Item -ItemType Directory -Force $work | Out-Null
        $file = Join-Path $work ([IO.Path]::GetFileName(([uri]$url).AbsolutePath))
        Write-Host "  downloading $url"
        # Big downloads: a dropped connection is tried again.
        Invoke-WebRequest $url -OutFile $file -Headers $headers -TimeoutSec 3600 -MaximumRetryCount 4 -RetryIntervalSec 5
        $sha = (Get-FileHash $file -Algorithm SHA256).Hash.ToLowerInvariant()
        Remove-Item $file -Force
        [pscustomobject]@{ url = $url; sha256 = $sha }
    }
    $archives = @($archives)
    if ($archives.Count -eq 0 -or $archives -contains $null) { return $null }
    if ($build -is [array]) { , $archives } else { $archives[0] }
}

function Get-Release($entry, [string]$version) { $entry.versions | Where-Object version -EQ $version }

# Builds $version for $platforms from the newest release of each platform in
# $templates (a list of versions), adding or extending its release.
function Add-Builds($entry, [string]$version, [string[]]$platforms, [scriptblock]$templateFor) {
    $made = @()
    foreach ($p in $platforms) {
        $tpl = & $templateFor $p
        if (-not $tpl) { continue }
        $build = New-Build $tpl.builds.$p $tpl.version $version
        if ($null -eq $build) { continue }
        $release = Get-Release $entry $version
        if (-not $release) {
            $release = [pscustomobject]@{ version = $version; builds = [pscustomobject]@{} }
            $entry.versions = @($entry.versions) + $release
        }
        $release.builds | Add-Member -NotePropertyName $p -NotePropertyValue $build -Force
        $made += [pscustomobject]@{ platform = $p; from = $tpl.version }
    }
    $made
}

# Writes the catalog in its own style: tabs, a newline at the end.
function Save-Catalog {
    if ($DryRun) { return }
    $json = $catalog | ConvertTo-Json -Depth 20
    $json = [regex]::Replace($json, '(?m)^((?:  )+)', { param($m) "`t" * ($m.Groups[1].Value.Length / 2) })
    [IO.File]::WriteAllText($catalogPath, $json + "`n")
}

function Sort-Releases($entry) {
    $entry.versions = @($entry.versions | Sort-Object -Property @{ Expression = {
                ($_.version.Split('.') | ForEach-Object { '{0:D6}' -f [long]$_ }) -join '.'
            }; Descending = $true })
}

try {
    if ($Add) {
        $name, $version = $Add.Split('=', 2)
        $entry = $catalog.$name
        if (-not $entry -or $version -notmatch '^\d+(\.\d+)*$') { throw "-Add wants stack=version, e.g. mysql=9.7.4.1" }
        $all = @($entry.versions | ForEach-Object { $_.builds.PSObject.Properties.Name }) | Sort-Object -Unique
        $targets = if ($Platform) { $Platform } else { $all }
        Write-Host "$name ${version}:"
        # Each platform's URLs come from its newest release in the catalog.
        $made = Add-Builds $entry $version $targets {
            param($p)
            $entry.versions | Where-Object { $_.builds.PSObject.Properties.Name -contains $p -and $_.version -ne $version } |
                Sort-Object { ($_.version.Split('.') | ForEach-Object { '{0:D6}' -f [long]$_ }) -join '.' } | Select-Object -Last 1
        }
        foreach ($m in $made) { Write-Host "  + $($m.platform) (from $($m.from))" }
        if ($made) {
            $changed = $true
            if ($Default) { $entry.default = $version }
            Sort-Releases $entry
        }
    }
    else {
        foreach ($name in ($catalog.PSObject.Properties.Name | Where-Object { $_ -ne 'schema' })) {
            if ($Stack -and $Stack -notcontains $name) { continue }
            $entry = $catalog.$name
            $sources = @(if ($entry.PSObject.Properties.Name -contains 'upstream') { $entry.upstream })
            if (-not $sources) { Write-Host "${name}: no upstream source"; continue }
            foreach ($source in $sources) {
                $oses = @(if ($source.PSObject.Properties.Name -contains 'os') { $source.os })
                $branches = -not ($source.PSObject.Properties.Name -contains 'branches') -or $source.branches
                $script:parts = if ($source.PSObject.Properties.Name -contains 'branch_parts') { $source.branch_parts } else { 2 }
                $upstream = Read-Upstream $source
                # The releases whose builds come from this source.
                $mine = { param($r) @($r.builds.PSObject.Properties.Name | Where-Object { -not $oses -or $oses -contains (Get-OsOf $_) }) }
                $listed = @($entry.versions | Where-Object { @(& $mine $_).Count -gt 0 } | ForEach-Object version)
                $osLabel = if ($oses) { " ($($oses -join ', '))" } else { '' }
                foreach ($branch in ($listed | ForEach-Object { Get-Branch $_ } | Sort-Object -Unique)) {
                    $have = Get-Newest @($listed | Where-Object { (Get-Branch $_) -eq $branch })
                    $up = Get-Newest @($upstream | Where-Object { (Get-Branch $_) -eq $branch })
                    if (-not $up -or (Compare-Version $up $have) -le 0) { Write-Host "$name $branch$osLabel`: $have is the newest"; continue }
                    Write-Host "$name $branch$osLabel`: $have -> $up"
                    $old = Get-Release $entry $have
                    $platforms = @(& $mine $old)
                    $made = Add-Builds $entry $up $platforms { param($p) $old }
                    foreach ($m in $made) {
                        Write-Host "  + $($m.platform)"
                        $old.builds.PSObject.Properties.Remove($m.platform)
                    }
                    if (-not $made) { continue }
                    $changed = $true
                    if (@($old.builds.PSObject.Properties).Count -eq 0) {
                        $entry.versions = @($entry.versions | Where-Object version -NE $have)
                        if ($entry.default -eq $have) { $entry.default = $up }
                    }
                    elseif ($entry.default -eq $have -and ($made.platform -contains 'windows-x86_64')) {
                        $entry.default = $up
                    }
                    Sort-Releases $entry
                    # Kept at once: a long run that stops later loses nothing.
                    Save-Catalog
                }
                $top = Get-Newest $upstream
                $tracked = @($listed | ForEach-Object { Get-Branch $_ } | Sort-Object -Unique)
                if ($branches -and $top -and -not ($tracked | Where-Object { (Compare-Version $_ (Get-Branch $top)) -ge 0 })) {
                    Write-Host "$name$osLabel`: new branch $(Get-Branch $top) ($top): add it with -Add $name=$top" -ForegroundColor Yellow
                }
            }
        }
    }

    if ($changed -and -not $DryRun) {
        Save-Catalog
        Write-Host "Updated $catalogPath. Next: cargo test -p wsv-core catalog, then rebuild and release." -ForegroundColor Green
    }
    elseif (-not $changed) { Write-Host 'Nothing to update.' }
}
finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
