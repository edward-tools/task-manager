# Builds the release executables and the MSI package. ASCII only (Windows PowerShell 5.1).
#
#   tools\build-release.ps1                          -> target\release-out
#   tools\build-release.ps1 -OutDir X:\somewhere
#   tools\build-release.ps1 -MsiVersion 1.0.1        -> test package for upgrade testing
#                                                       (MSI version only, sources untouched)
#
# Signing hook: set TM_SIGN_COMMAND to a program (exe, cmd or ps1) that signs the one file
# given as its argument and returns a non-zero exit code on failure. Executables are signed
# before packing, the MSI file after. No certificate or password belongs in this repository.
# Without TM_SIGN_COMMAND nothing is signed.
param(
    [string]$OutDir,
    [string]$MsiVersion,
    [int]$Jobs = 6
)
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = (Get-Command cargo).Source }

function Invoke-Checked([string]$program, [string[]]$arguments) {
    & $program @arguments
    if ($LASTEXITCODE -ne 0) { throw "failed (exit $LASTEXITCODE): $program $arguments" }
}

function Invoke-Sign([string]$file) {
    if (-not $env:TM_SIGN_COMMAND) { return }
    $global:LASTEXITCODE = 0
    & $env:TM_SIGN_COMMAND $file
    if (-not $? -or $LASTEXITCODE -ne 0) { throw "signing failed: $file" }
}

$manifest = Get-Content -Raw (Join-Path $root 'Cargo.toml')
if ($manifest -notmatch '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') {
    throw 'workspace.package version not found in Cargo.toml'
}
$sourceVersion = $Matches[1]
if (-not $MsiVersion) { $MsiVersion = $sourceVersion }
$isTest = $MsiVersion -ne $sourceVersion
if (-not $OutDir) {
    $name = 'target\release-out'
    if ($isTest) { $name = "target\release-out-$MsiVersion" }
    $OutDir = Join-Path $root $name
}
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)

# Both user documents must be there before building: the manual (one Chinese-named HTML
# file in docs\, found by pattern) and the licence page made from this Cargo.lock.
& (Join-Path $PSScriptRoot 'licenses.ps1') -Check
$manual = @(Get-ChildItem -LiteralPath (Join-Path $root 'docs') -Filter '*.html' |
    Where-Object Name -notin 'THIRD-PARTY-LICENSES.html', 'user-guide.html')
if ($manual.Count -ne 1) { throw 'expected exactly one Chinese user manual in docs\' }
# A release carries both languages. mkmsi alone treats the English one as optional.
$english = Join-Path $root 'docs\user-guide.html'
if (-not (Test-Path -LiteralPath $english)) { throw 'the English user manual docs\user-guide.html is missing' }
foreach ($name in 'SKILL.md', 'AGENT-GUIDE.md') {
    if (-not (Test-Path -LiteralPath (Join-Path $root "agent\en\$name"))) {
        throw "the English agent document agent\en\$name is missing"
    }
}

Push-Location $root
try {
    $commit = (& git rev-parse HEAD)
    if ($LASTEXITCODE -ne 0) { throw 'git rev-parse failed' }
    $dirty = [bool](& git status --porcelain)

    # Keep the build machine's home and source folders out of the executables. This variable
    # replaces the rustflags in .cargo/config.toml, so the static CRT flag is repeated here.
    $env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static',
        "--remap-path-prefix=$env:USERPROFILE=home", "--remap-path-prefix=$root=tm") -join [char]0x1f

    Write-Host '[1/4] cargo build --release' -ForegroundColor Cyan
    Invoke-Checked $cargo @('build', '--release', '--locked', '-j', "$Jobs")
    Invoke-Checked $cargo @('build', '--release', '--locked', '-j', "$Jobs",
        '--manifest-path', 'tools\mkmsi\Cargo.toml')
    $mkmsi = Join-Path $root 'tools\mkmsi\target\release\mkmsi.exe'

    Write-Host '[2/4] stage and sign executables' -ForegroundColor Cyan
    # Sign copies, so cargo's own output stays as it was built.
    $stage = Join-Path $root 'target\package-stage'
    New-Item -ItemType Directory -Force $stage | Out-Null
    foreach ($exe in 'tm.exe', 'tm-admin.exe', 'tm-dump.exe', 'tm-ai.exe') {
        Copy-Item -Force (Join-Path $root "target\release\$exe") (Join-Path $stage $exe)
        Invoke-Sign (Join-Path $stage $exe)
    }
    # tm.exe and tm-ai.exe must not import memory access or dump functions. Import names are
    # plain ASCII in the file, so a text search is a strict check.
    foreach ($exe in 'tm.exe', 'tm-ai.exe') {
        $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Join-Path $stage $exe)))
        foreach ($name in 'MiniDumpWriteDump', 'ReadProcessMemory', 'WriteProcessMemory', 'CreateRemoteThread') {
            if ($text.Contains($name)) { throw "$exe contains $name" }
        }
    }
    foreach ($exe in 'tm.exe', 'tm-admin.exe', 'tm-dump.exe', 'tm-ai.exe') {
        $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Join-Path $stage $exe)))
        if ($text.IndexOf($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "$exe contains the build machine's home path"
        }
    }
    # AI tool notes. Read by name from the source folder; mkmsi holds
    # the list, so the Chinese file name never appears in this ASCII script.
    $agent = Join-Path $root 'agent'
    # User documents, installed to docs\ (mkmsi gives the manual its installed name).
    $documents = @('--manual', $manual[0].FullName, '--manual-en', $english,
        '--licenses', (Join-Path $root 'docs\THIRD-PARTY-LICENSES.html'))

    Write-Host '[3/4] build MSI package' -ForegroundColor Cyan
    New-Item -ItemType Directory -Force $OutDir | Out-Null
    Invoke-Checked $mkmsi (@('build', '--version', $MsiVersion, '--exe-dir', $stage,
        '--agent-dir', $agent, '--icon', (Join-Path $root 'assets\tm.ico'), '--out', $OutDir
        ) + $documents)
    foreach ($msi in Get-ChildItem -LiteralPath $OutDir -Filter "*TM-$MsiVersion-x64.msi") {
        Invoke-Sign $msi.FullName
    }

    Write-Host '[4/4] release list' -ForegroundColor Cyan
    $listArguments = @('list', '--version', $MsiVersion, '--exe-dir', $stage,
        '--agent-dir', $agent, '--out', $OutDir, '--commit', $commit) + $documents
    if ($dirty) { $listArguments += '--dirty' }
    if ($env:TM_SIGN_COMMAND) { $listArguments += '--signed' }
    if ($isTest) { $listArguments += '--test' }
    Invoke-Checked $mkmsi $listArguments

    if (-not $env:TM_SIGN_COMMAND) {
        Write-Host 'NOT SIGNED (TM_SIGN_COMMAND is not set).' -ForegroundColor Yellow
    }
    if ($dirty) {
        Write-Host 'Working tree has uncommitted changes; the list says so.' -ForegroundColor Yellow
    }
    Write-Host "Output: $OutDir"
}
finally {
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
    Pop-Location
}
