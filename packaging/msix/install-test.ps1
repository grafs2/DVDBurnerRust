<#
.SYNOPSIS
  Installs the DVDBurnie test MSIX on a private test PC.

.DESCRIPTION
  Run from the DVDBurnie-Test folder (right-click > "Mit PowerShell ausfuehren",
  confirm the admin prompt). Steps:
  1. Imports DVDBurnie-Test.cer into LocalMachine\TrustedPeople (needs admin,
     only once per PC - the script asks for elevation itself)
  2. Installs or updates the .msix in this folder
  -Uninstall removes the app and the test certificate again.
#>
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$dir = $PSScriptRoot

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    $arg = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`""
    if ($Uninstall) { $arg += ' -Uninstall' }
    Start-Process powershell -Verb RunAs -ArgumentList $arg
    return
}

try {
    $cer = Get-ChildItem $dir -Filter *.cer | Select-Object -First 1
    $thumb = if ($cer) { (New-Object Security.Cryptography.X509Certificates.X509Certificate2 $cer.FullName).Thumbprint }

    if ($Uninstall) {
        Get-AppxPackage DVDBurnie.DVDBurnie | Remove-AppxPackage
        if ($thumb -and (Test-Path "Cert:\LocalMachine\TrustedPeople\$thumb")) {
            Remove-Item "Cert:\LocalMachine\TrustedPeople\$thumb"
        }
        Write-Host 'DVDBurnie und Testzertifikat entfernt.' -ForegroundColor Green
    } else {
        if (-not $cer) { throw 'DVDBurnie-Test.cer fehlt in diesem Ordner' }
        if (-not (Test-Path "Cert:\LocalMachine\TrustedPeople\$thumb")) {
            Import-Certificate -FilePath $cer.FullName -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
            Write-Host 'Testzertifikat als vertrauenswuerdig eingetragen.'
        }
        $msix = Get-ChildItem $dir -Filter *.msix | Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if (-not $msix) { throw 'Keine .msix-Datei in diesem Ordner' }
        # Older test builds were called DVDBurner (package DVDBurnerRust.DVDBurner).
        Get-AppxPackage DVDBurnerRust.DVDBurner | Remove-AppxPackage
        Add-AppxPackage -Path $msix.FullName -ForceApplicationShutdown -ForceUpdateFromAnyVersion
        $pkg = Get-AppxPackage DVDBurnie.DVDBurnie
        Write-Host "Installiert: DVDBurnie $($pkg.Version) - im Startmenue unter 'DVDBurnie'." -ForegroundColor Green
    }
} catch {
    Write-Host "Fehler: $($_.Exception.Message)" -ForegroundColor Red
}
Read-Host 'Enter zum Schliessen'
