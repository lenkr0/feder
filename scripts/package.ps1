<#
.SYNOPSIS
    Packages a Feder release: Feder-Setup-<version>.exe, the portable ZIP
    and release notes taken from CHANGELOG.md. The release workflow adds the
    signed update.txt; nothing else goes into a release (GitHub shows the
    SHA-256 of every file itself).

.DESCRIPTION
    Expects a finished release build (cargo build --release, including
    feder-setup). Honours
    CARGO_TARGET_DIR. Writes everything to .\dist.

.EXAMPLE
    .\scripts\package.ps1 -Version 0.1.0

.EXAMPLE
    .\scripts\package.ps1 -Version 0.1.0 -Unreleased   # dry run before the CHANGELOG has a section
#>
param(
    [Parameter(Mandatory)] [string] $Version,
    [switch] $Unreleased
)
$ErrorActionPreference = 'Stop'
$Version = $Version.TrimStart('v')
$root = Split-Path -Parent $PSScriptRoot

# The tag must match the version in Cargo.toml.
$cargo = Get-Content (Join-Path $root 'Cargo.toml') -Raw
if ($cargo -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'No version in Cargo.toml' }
if ($Matches[1] -ne $Version) { throw "Version $Version does not match Cargo.toml ($($Matches[1]))" }

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$release = Join-Path $target 'release'
$exes = 'feder-tray.exe', 'feder-config.exe', 'feder-probe.exe'
foreach ($exe in $exes + 'feder-setup.exe') {
    if (-not (Test-Path (Join-Path $release $exe))) { throw "$exe not found in $release - run cargo build --release first" }
}

$dist = Join-Path $root 'dist'
$name = "feder-$Version-windows-x64"
$stage = Join-Path $dist $name
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
New-Item -ItemType Directory -Force $stage | Out-Null
foreach ($exe in $exes) { Copy-Item (Join-Path $release $exe) $stage }
foreach ($doc in 'LICENSE', 'README.md', 'README.de.md', 'CHANGELOG.md', 'THIRD_PARTY.md') {
    Copy-Item (Join-Path $root $doc) $stage
}

$zip = Join-Path $dist "$name.zip"
Compress-Archive -Path $stage -DestinationPath $zip

# The setup: installs for the current user, Start menu, Installed apps; it
# is also what Feder's own updater loads.
$setup = Join-Path $dist "Feder-Setup-$Version.exe"
& (Join-Path $PSScriptRoot 'pack-setup.ps1') -BuildDir $release -Out $setup

# Release notes: the CHANGELOG section of this version.
$lines = Get-Content (Join-Path $root 'CHANGELOG.md') -Encoding utf8
$notes = @(
    "**Download:** ``Feder-Setup-$Version.exe`` installs Feder for your user (Start menu, Installed apps, no admin rights). ``$name.zip`` is the portable version. ``update.txt`` is only for Feder's built-in updater.",
    ''
)
$inside = $false
foreach ($line in $lines) {
    if ($line -match '^## \[') {
        if ($inside) { break }
        $section = if ($Unreleased) { 'Unreleased' } else { [regex]::Escape($Version) }
        $inside = $line -match "^## \[$section\]"
        continue
    }
    if ($inside) { $notes += $line }
}
if ($notes.Count -le 2) { throw "CHANGELOG.md has no section for $Version" }
$notes += ''
$notes += 'The executables are not code-signed yet; Windows SmartScreen may warn on first start ("More info" -> "Run anyway").'
$notes | Set-Content -Encoding utf8 (Join-Path $dist 'release-notes.md')

Remove-Item -Recurse -Force $stage
Get-ChildItem $dist | Select-Object Name, @{ n = 'KB'; e = { [int]($_.Length / 1KB) } } | Format-Table -AutoSize
