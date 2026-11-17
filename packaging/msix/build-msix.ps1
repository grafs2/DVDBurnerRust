<#
.SYNOPSIS
  Builds a signed test MSIX package of the DVDBurnie GUI (backlog CHG-001).

.DESCRIPTION
  1. cargo build --release -p burner-gui (skip with -NoBuild)
  2. Assembles target\msix\layout: dvdburnie.exe, Assets, AppxManifest.xml,
     LICENSE, THIRD_PARTY_NOTICES.md and tools\ - exactly the files listed in
     packaging\tools-manifest.json, each checked against its SHA256
  3. makeappx pack -> target\msix\DVDBurnie_<version>_x64.msix
  4. Signs it with a self-signed test certificate. The certificate is created
     on first use (CurrentUser\My, no admin needed) and kept in
     packaging\msix\.cert\ (gitignored) so the test PC trusts it only once.
  5. Copies everything needed for installation into target\msix\DVDBurnie-Test\
     (msix, .cer, install-test.ps1, LIES-MICH.txt) - copy that folder to the
     test PC and run install-test.ps1 there as administrator.

  The app is GPL-3.0-or-later, so the GPL ffmpeg build (with x264) may be
  shipped; THIRD_PARTY_NOTICES.md carries licenses and source references.
  Update the manifest with: python packaging\make_tools_manifest.py .

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File packaging\msix\build-msix.ps1
#>
param(
    [string]$Version = '0.1.0.0',
    [string]$Subject = 'CN=DVDBurnerRust Test',
    [switch]$NoBuild
)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
$here = $PSScriptRoot
$out = Join-Path $root 'target\msix'
$layout = Join-Path $out 'layout'
$certDir = Join-Path $here '.cert'

function Find-SdkTool([string]$name) {
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $hit = Get-ChildItem $kits -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '^\d+\.' } | Sort-Object { [version]$_.Name } -Descending |
        ForEach-Object { Join-Path $_.FullName "x64\$name" } | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $hit) { throw "$name nicht gefunden - Windows SDK installieren" }
    $hit
}

# Self-signed code signing certificate; Subject must equal the manifest Publisher.
function Get-TestCert {
    $pfx = Join-Path $certDir 'DVDBurnie-Test.pfx'
    $cer = Join-Path $certDir 'DVDBurnie-Test.cer'
    $pwdFile = Join-Path $certDir 'password.txt'
    if (-not (Test-Path $pfx)) {
        New-Item -ItemType Directory -Force $certDir | Out-Null
        $cert = New-SelfSignedCertificate -Type Custom -Subject $Subject -KeyUsage DigitalSignature `
            -FriendlyName 'DVDBurnie MSIX Test' -CertStoreLocation 'Cert:\CurrentUser\My' `
            -NotAfter (Get-Date).AddYears(3) `
            -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
        $plain = [guid]::NewGuid().ToString('N')
        Set-Content $pwdFile $plain -NoNewline
        $secure = ConvertTo-SecureString $plain -AsPlainText -Force
        Export-PfxCertificate -Cert $cert -FilePath $pfx -Password $secure | Out-Null
        Export-Certificate -Cert $cert -FilePath $cer | Out-Null
        # The pfx is all we need; keep the user's certificate store clean.
        Remove-Item "Cert:\CurrentUser\My\$($cert.Thumbprint)"
        Write-Host "Neues Testzertifikat: $cer"
    }
    [pscustomobject]@{ Pfx = $pfx; Cer = $cer; Password = (Get-Content $pwdFile -Raw).Trim() }
}

if (-not $NoBuild) {
    Push-Location $root
    try {
        cargo build --release -p burner-gui
        if ($LASTEXITCODE -ne 0) { throw 'cargo build fehlgeschlagen' }
    } finally { Pop-Location }
}
$exe = Join-Path $root 'target\release\dvdburnie.exe'
if (-not (Test-Path $exe)) { throw "$exe fehlt (ohne -NoBuild bauen)" }

# --- layout
if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
New-Item -ItemType Directory -Force $layout, "$layout\tools" | Out-Null
Copy-Item $exe $layout
Copy-Item (Join-Path $here 'Assets') $layout -Recurse
(Get-Content (Join-Path $here 'AppxManifest.xml') -Raw) `
    -replace '__VERSION__', $Version `
    -replace '__PUBLISHER__', [Security.SecurityElement]::Escape($Subject) |
    Set-Content (Join-Path $layout 'AppxManifest.xml') -Encoding utf8

# tools\ exactly as listed in packaging\tools-manifest.json (SHA256-checked)
$tools = Join-Path $root 'tools'
$manifest = Get-Content (Join-Path $root 'packaging\tools-manifest.json') -Raw -Encoding utf8 | ConvertFrom-Json
foreach ($c in $manifest.components) {
    foreach ($f in $c.files) {
        $src = Join-Path $tools $f.path
        if (-not (Test-Path $src)) { throw "tools\$($f.path) fehlt ($($c.name), Herkunft: $($c.origin))" }
        $hash = (Get-FileHash $src -Algorithm SHA256).Hash.ToLower()
        if ($hash -ne $f.sha256) { throw "tools\$($f.path): SHA256 passt nicht zum Manifest ($($c.name) $($c.version))" }
        $dst = Join-Path "$layout\tools" $f.path
        New-Item -ItemType Directory -Force (Split-Path $dst) | Out-Null
        Copy-Item $src $dst
    }
}
Copy-Item (Join-Path $root 'LICENSE') $layout
Copy-Item (Join-Path $root 'app\ui\THIRD_PARTY_NOTICES.md') $layout

# --- pack + sign
$msix = Join-Path $out "DVDBurnie_${Version}_x64.msix"
& (Find-SdkTool 'makeappx.exe') pack /o /d $layout /p $msix | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'makeappx fehlgeschlagen' }
$cert = Get-TestCert
& (Find-SdkTool 'signtool.exe') sign /q /fd SHA256 /f $cert.Pfx /p $cert.Password $msix
if ($LASTEXITCODE -ne 0) { throw 'signtool fehlgeschlagen' }

# --- bundle for the test PC
$bundle = Join-Path $out 'DVDBurnie-Test'
if (Test-Path $bundle) { Remove-Item $bundle -Recurse -Force }
New-Item -ItemType Directory -Force $bundle | Out-Null
Copy-Item $msix, $cert.Cer, (Join-Path $here 'install-test.ps1'), (Join-Path $here 'LIES-MICH.txt') $bundle

$size = '{0:N1} MB' -f ((Get-Item $msix).Length / 1MB)
Write-Host "MSIX (signiert): $msix ($size)"
Write-Host "Ordner fuer den Test-PC: $bundle"
