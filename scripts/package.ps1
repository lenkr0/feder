<#
.SYNOPSIS
    Packages a Feder release: Feder-Setup-<version>.exe, a ZIP with all
    executables and documents, SHA256 checksums and release notes taken
    from CHANGELOG.md.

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

# The setup: installs for the current user, Start menu, Installed apps.
$setup = Join-Path $dist "Feder-Setup-$Version.exe"
& (Join-Path $PSScriptRoot 'pack-setup.ps1') -BuildDir $release -Out $setup

# Checksums for the setup, the ZIP and each executable inside it.
$sums = @()
foreach ($file in @($setup, $zip) + ($exes | ForEach-Object { Join-Path $stage $_ })) {
    $hash = (Get-FileHash -Algorithm SHA256 $file).Hash.ToLowerInvariant()
    $sums += "$hash  $(Split-Path -Leaf $file)"
}
$sums | Set-Content -Encoding ascii (Join-Path $dist 'SHA256SUMS.txt')

# Release notes: the CHANGELOG section of this version.
$lines = Get-Content (Join-Path $root 'CHANGELOG.md') -Encoding utf8
$notes = @()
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
if ($notes.Count -eq 0) { throw "CHANGELOG.md has no section for $Version" }
$notes += ''
$notes += '**Checksums (SHA256):** see `SHA256SUMS.txt`.'
$notes += ''
$notes += 'The executables are not code-signed yet; Windows SmartScreen may warn on first start ("More info" -> "Run anyway").'
$notes | Set-Content -Encoding utf8 (Join-Path $dist 'release-notes.md')

# The exes also go into dist on their own: the updater loads them one by one.
foreach ($exe in $exes) { Copy-Item (Join-Path $stage $exe) $dist }
Remove-Item -Recurse -Force $stage
Get-ChildItem $dist | Select-Object Name, @{ n = 'KB'; e = { [int]($_.Length / 1KB) } } | Format-Table -AutoSize
