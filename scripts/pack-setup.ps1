<#
.SYNOPSIS
    Builds Feder-Setup.exe: the setup program with the Feder files appended.

.DESCRIPTION
    Takes feder-tray.exe, feder-config.exe, feder-probe.exe and
    feder-setup.exe from a build folder (target\release or target\debug),
    adds the icon, LICENSE and THIRD_PARTY.md and lets feder-setup.exe pack
    them (feder-setup --pack <folder> <target.exe>).

.EXAMPLE
    .\scripts\pack-setup.ps1 -BuildDir target\release -Out dist\Feder-Setup-0.1.1.exe
#>
param(
    [Parameter(Mandatory)] [string] $BuildDir,
    [Parameter(Mandatory)] [string] $Out
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$BuildDir = (Resolve-Path $BuildDir).Path
$setup = Join-Path $BuildDir 'feder-setup.exe'
if (-not (Test-Path $setup)) { throw "feder-setup.exe not found in $BuildDir - build -p feder-setup first" }

# The files the installation gets (top level only, no folders).
$stage = Join-Path ([IO.Path]::GetTempPath()) "feder-setup-stage-$PID"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
try {
    foreach ($exe in 'feder-tray.exe', 'feder-config.exe', 'feder-probe.exe') {
        $file = Join-Path $BuildDir $exe
        if (-not (Test-Path $file)) { throw "$exe not found in $BuildDir" }
        Copy-Item $file $stage
    }
    Copy-Item (Join-Path $root 'crates\feder-setup\assets\feder.ico') $stage
    Copy-Item (Join-Path $root 'LICENSE') $stage
    Copy-Item (Join-Path $root 'THIRD_PARTY.md') $stage

    $Out = [IO.Path]::GetFullPath($Out)
    New-Item -ItemType Directory -Force (Split-Path -Parent $Out) | Out-Null
    # feder-setup is a GUI program: the pipe makes PowerShell wait for it.
    & $setup --pack $stage $Out | Write-Host
    if ($LASTEXITCODE -ne 0) { throw "feder-setup --pack failed ($LASTEXITCODE)" }
    if (-not (Test-Path $Out)) { throw "$Out was not written" }
}
finally {
    Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
}
