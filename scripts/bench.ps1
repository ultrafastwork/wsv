#Requires -Version 7
<#
.SYNOPSIS
    Benchmark the wsv CLI with hyperfine.

.DESCRIPTION
    Builds the release binary, then times read-only commands. Nothing is
    started or stopped: the numbers reflect the stack's current state, so run
    it once with the stack up and once with it down (see the budgets in
    .agents/plans/RUST_REWRITE_PLAN.md and the last numbers in README.md).

.PARAMETER Installed
    Also time the globally installed wsv (from `cargo install`), to compare a
    fresh build against it.

.PARAMETER Export
    Write a Markdown table of the results to this file.

.EXAMPLE
    pwsh scripts/bench.ps1
    pwsh scripts/bench.ps1 -Installed -Export bench.md
#>
param(
    [switch]$Installed,
    [string]$Export
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

if (-not (Get-Command hyperfine -ErrorAction SilentlyContinue)) {
    throw 'hyperfine not found. Install it with: scoop install hyperfine (or cargo install hyperfine)'
}

cargo build --release -p wsv-cli
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

# The build folder may live elsewhere (build.target-dir, CARGO_TARGET_DIR).
$targetDir = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
# hyperfine -N splits commands shell-style, so backslashes must go
$wsv = (Join-Path $targetDir 'release/wsv.exe').Replace('\', '/')
$size = (Get-Item $wsv).Length
Write-Host ("Release binary: {0:N0} bytes ({1:N2} MiB)" -f $size, ($size / 1MB))

$global = $null
if ($Installed) {
    $cmd = Get-Command wsv -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $cmd) { throw 'No installed wsv on PATH. Install it with: cargo install --path crates/wsv-cli --locked' }
    $global = $cmd.Source.Replace('\', '/')
}

# Read-only commands only. `-i` lets `status` exit non-zero (3) when services are down.
$commands = @('--version', '--help', 'stack status', 'stack list', 'site list')

$hf = @('--warmup', '5', '-N', '-i', '--style', 'basic')
foreach ($c in $commands) {
    $hf += @('-n', "wsv $c", "$wsv $c")
    if ($global) { $hf += @('-n', "installed: wsv $c", "$global $c") }
}
if ($Export) { $hf += @('--export-markdown', $Export) }

hyperfine @hf
