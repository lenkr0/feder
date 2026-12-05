<#
.SYNOPSIS
    Installs Feder silently with a setup file, checks the installation and
    removes it again (CI; works on a developer machine as well).

.DESCRIPTION
    Installs to a temporary folder with a space in its name, without
    autostart and without starting Feder. Checks the files, the entry under
    "Installed apps" (HKCU), the Start menu shortcut, then uninstalls
    silently and checks that everything is gone. Also updates a portable
    copy the way Feder's updater does (--update) and checks that it stays
    portable. Refuses to run if Feder is
    already installed, because the test uses the same registry entry and
    Start menu shortcut.

.EXAMPLE
    .\scripts\installer-test.ps1 -Setup dist\Feder-Setup-0.1.1.exe
#>
param(
    [Parameter(Mandatory)] [string] $Setup
)
$ErrorActionPreference = 'Stop'
$Setup = (Resolve-Path $Setup).Path
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Feder'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Feder.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if (Test-Path $key) { throw 'Feder is installed on this machine; uninstall it before running the test' }

$base = Join-Path ([IO.Path]::GetTempPath()) "feder-installer-test-$PID"
$dir = Join-Path $base 'Feder Test'
$failures = @()
function Check([bool] $ok, [string] $what) {
    if ($ok) { Write-Host "ok    $what" } else { Write-Host "FAIL  $what"; $script:failures += $what }
}
function Invoke-Quiet([string] $exe, [string[]] $arguments) {
    $p = Start-Process -FilePath $exe -ArgumentList $arguments -Wait -PassThru
    return $p.ExitCode
}

try {
    $code = Invoke-Quiet $Setup @('/S', "--dir=`"$dir`"", '--no-autostart', '--no-start')
    Check ($code -eq 0) "silent install exits with 0 (got $code)"
    foreach ($file in 'feder-tray.exe', 'feder-config.exe', 'feder-probe.exe', 'feder.ico', 'LICENSE', 'THIRD_PARTY.md', 'uninstall.exe') {
        Check (Test-Path (Join-Path $dir $file)) "installed $file"
    }
    $entry = Get-ItemProperty $key -ErrorAction SilentlyContinue
    Check ($null -ne $entry) 'entry under Installed apps'
    if ($entry) {
        Check ($entry.DisplayName -eq 'Feder') "DisplayName = $($entry.DisplayName)"
        Check ($entry.DisplayVersion -match '^\d+\.\d+\.\d+') "DisplayVersion = $($entry.DisplayVersion)"
        Check ($entry.InstallLocation -eq $dir) "InstallLocation = $($entry.InstallLocation)"
        Check ($entry.UninstallString -eq "`"$dir\uninstall.exe`"") "UninstallString = $($entry.UninstallString)"
        Check ($entry.QuietUninstallString -eq "`"$dir\uninstall.exe`" /S") 'QuietUninstallString'
        Check ($entry.EstimatedSize -gt 0) "EstimatedSize = $($entry.EstimatedSize) KB"
    }
    Check (Test-Path $link) 'Start menu shortcut'
    if (Test-Path $link) {
        $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
        Check ($shortcut.TargetPath -eq (Join-Path $dir 'feder-config.exe')) "shortcut target = $($shortcut.TargetPath)"
        Check ($shortcut.Arguments -eq '--start-tray') "shortcut arguments = $($shortcut.Arguments)"
        Check ($shortcut.IconLocation -like '*feder.ico*') "shortcut icon = $($shortcut.IconLocation)"
    }
    $autostart = (Get-ItemProperty $run -ErrorAction SilentlyContinue).Feder
    Check (-not ($autostart -like "*$dir*")) 'no autostart with --no-autostart'

    # A second run updates in place (same folder from the registry).
    $code = Invoke-Quiet $Setup @('/S', '--no-autostart', '--no-start')
    Check ($code -eq 0) "silent update exits with 0 (got $code)"
    Check ((Get-ItemProperty $key).InstallLocation -eq $dir) 'update keeps the folder'

    # Feder's updater on the installed copy.
    $code = Invoke-Quiet $Setup @('/S', '--update', "--dir=`"$dir`"", '--no-start')
    Check ($code -eq 0) "updater mode on the installation exits with 0 (got $code)"
    Check ((Get-ItemProperty $key).InstallLocation -eq $dir) 'updater mode keeps the installation'

    # Feder's updater on a portable copy: files replaced, nothing registered.
    $portable = Join-Path $base 'Portable Feder'
    New-Item -ItemType Directory -Force $portable | Out-Null
    [IO.File]::WriteAllText((Join-Path $portable 'feder-tray.exe'), 'old')
    [IO.File]::WriteAllText((Join-Path $portable 'README.md'), 'mine')
    $code = Invoke-Quiet $Setup @('/S', '--update', "--dir=`"$portable`"", '--no-start')
    Check ($code -eq 0) "portable update exits with 0 (got $code)"
    Check ((Get-Item (Join-Path $portable 'feder-tray.exe')).Length -gt 1024) 'portable feder-tray.exe replaced'
    Check (Test-Path (Join-Path $portable 'feder-config.exe')) 'portable feder-config.exe written'
    Check (-not (Test-Path (Join-Path $portable 'uninstall.exe'))) 'portable copy gets no uninstaller'
    Check (-not (Test-Path (Join-Path $portable 'feder.ico'))) 'portable copy gets no icon file'
    Check ([IO.File]::ReadAllText((Join-Path $portable 'README.md')) -eq 'mine') 'portable copy keeps other files'
    Check ((Get-ItemProperty $key).InstallLocation -eq $dir) 'portable update leaves the installation entry alone'
    $code = Invoke-Quiet $Setup @('/S', '--update', "--dir=`"$base\nothing here`"", '--no-start')
    Check ($code -ne 0) "updater mode refuses a folder without Feder (got $code)"

    $code = Invoke-Quiet (Join-Path $dir 'uninstall.exe') @('/S')
    Check ($code -eq 0) "silent uninstall exits with 0 (got $code)"
    # The uninstaller deletes itself and the folder shortly after exiting.
    $deadline = (Get-Date).AddSeconds(15)
    while ((Test-Path $dir) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 250 }
    Check (-not (Test-Path $dir)) 'folder removed'
    Check (-not (Test-Path $key)) 'entry under Installed apps removed'
    Check (-not (Test-Path $link)) 'Start menu shortcut removed'
}
finally {
    # Leave nothing behind, also after a failure.
    if (Test-Path $key) {
        $location = (Get-ItemProperty $key).InstallLocation
        if ($location -eq $dir) { Remove-Item -Recurse -Force $key }
    }
    if ((Test-Path $link) -and ((New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath -like "$dir*")) {
        Remove-Item -Force $link
    }
    Remove-Item -Recurse -Force $base -ErrorAction SilentlyContinue
}

if ($failures.Count -gt 0) { throw "$($failures.Count) installer check(s) failed" }
Write-Host 'installer test passed'
