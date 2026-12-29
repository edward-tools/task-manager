# Writes docs\THIRD-PARTY-LICENSES.html: every package compiled into the Windows programs,
# with version and licence text. ASCII only (Windows PowerShell 5.1).
#
#   tools\licenses.ps1          -> regenerate (run after third-party packages change, then commit)
#   tools\licenses.ps1 -Check   -> fail if the file is missing, was made from other third-party
#                                  packages, or its text was changed afterwards
#
# Generating needs python and cargo-about inside this work tree (nothing is installed globally):
#   $env:CARGO_TARGET_DIR = 'target\tools\build'
#   cargo install cargo-about --version 0.9.3 --locked --features cli --root target\tools
param([switch]$Check)
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'docs\THIRD-PARTY-LICENSES.html'

function Get-Sha256([string]$text) {
    $sha = [Security.Cryptography.SHA256]::Create()
    -join ($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($text)) | ForEach-Object { $_.ToString('x2') })
}

# Third-party packages only: entries of Cargo.lock that have a "source". Our own crates have
# none, so changing the version of this program does not change the hash.
function Get-PackageHash {
    $lock = [IO.File]::ReadAllText((Join-Path $root 'Cargo.lock')).Replace("`r", '')
    $lines = foreach ($block in ($lock -split '\[\[package\]\]')) {
        if ($block -notmatch '(?m)^source = "([^"]+)"') { continue }
        $source = $Matches[1]
        if ($block -notmatch '(?m)^name = "([^"]+)"') { continue }
        $name = $Matches[1]
        if ($block -notmatch '(?m)^version = "([^"]+)"') { continue }
        "$name $($Matches[1]) $source"
    }
    $sorted = [string[]]@($lines)
    [Array]::Sort($sorted, [StringComparer]::Ordinal)
    Get-Sha256 ($sorted -join "`n")
}

$packages = "<!-- third-party packages sha256: $(Get-PackageHash) -->"
$bodyPattern = '<!-- body sha256: ([0-9a-f]{64}) -->'

# The body hash covers the whole page except the two mark lines. Line endings do not matter.
function Get-BodyHash([string]$page) {
    $kept = $page.Replace("`r", '') -split "`n" |
        Where-Object { $_ -notmatch '^(<!--MARKS-->|<!-- (body|third-party packages) sha256: )' }
    Get-Sha256 ($kept -join "`n")
}

if ($Check) {
    if (-not (Test-Path -LiteralPath $out)) { throw "missing $out : run tools\licenses.ps1" }
    $page = [IO.File]::ReadAllText($out)
    if (-not $page.Contains($packages)) {
        throw "$out was made from other third-party packages : run tools\licenses.ps1 and commit the result"
    }
    if ($page -notmatch $bodyPattern -or $Matches[1] -ne (Get-BodyHash $page)) {
        throw "$out was changed after it was generated : run tools\licenses.ps1 and commit the result"
    }
    return
}

$about = Join-Path $root 'target\tools\bin\cargo-about.exe'
if (-not (Test-Path $about)) { throw "missing $about (see the top of this script)" }
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (Test-Path $cargoBin) { $env:PATH = "$cargoBin;$env:PATH" }

Push-Location $root
try {
    $json = Join-Path $root 'target\licenses.json'
    $temp = Join-Path $root 'target\licenses.html'
    & $about generate --workspace --locked --offline --fail -c 'tools\licenses\about.toml' `
        --format json -o $json
    if ($LASTEXITCODE -ne 0) { throw "cargo about failed (exit $LASTEXITCODE)" }
    & python (Join-Path $PSScriptRoot 'licenses.py') $json $temp
    if ($LASTEXITCODE -ne 0) { throw 'licenses.py failed' }

    $page = [IO.File]::ReadAllText($temp, [Text.Encoding]::UTF8).Replace("`r", '')
    $marks = "$packages`n<!-- body sha256: $(Get-BodyHash $page) -->"
    $page = $page.Replace('<!--MARKS-->', $marks)
    New-Item -ItemType Directory -Force (Split-Path -Parent $out) | Out-Null
    [IO.File]::WriteAllText($out, $page, (New-Object Text.UTF8Encoding($false)))
    Write-Host "Wrote $out"
}
finally {
    Pop-Location
}
