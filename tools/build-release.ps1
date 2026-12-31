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
# The release notes name who reported what; an unfilled placeholder must not ship.
$texts = @(Get-ChildItem -LiteralPath $root -Filter 'CHANGELOG*.md') +
    @(Get-ChildItem -LiteralPath (Join-Path $root 'docs') -File) +
    @(Get-ChildItem -LiteralPath (Join-Path $root 'agent') -File -Recurse)
if (Test-Path -LiteralPath (Join-Path $root 'spec')) {
    $texts += @(Get-ChildItem -LiteralPath (Join-Path $root 'spec') -File -Filter '*IT*.md')
}
foreach ($file in $texts) {
    if ((Get-Content -Raw -LiteralPath $file.FullName -Encoding UTF8) -match '\{\{REPORTER\}\}') {
        throw "fill in {{REPORTER}} first: $($file.FullName)"
    }
}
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
    Remove-Item Env:TM_ADMIN_SHA256 -ErrorAction SilentlyContinue
    Remove-Item Env:TM_DUMP_SHA256 -ErrorAction SilentlyContinue
    # Elevated code is checked against the published file before it runs, so the order is
    # tm-dump, then tm-admin (carries the tm-dump hash), then tm.exe (carries both). Each one
    # is copied to the stage folder and signed right after its build; that copy is packed.
    $stage = Join-Path $root 'target\package-stage'
    New-Item -ItemType Directory -Force $stage | Out-Null
    function Publish-Stage([string]$exe) {
        Copy-Item -Force (Join-Path $root "target\release\$exe") (Join-Path $stage $exe)
        Invoke-Sign (Join-Path $stage $exe)
    }
    function Get-StageHash([string]$exe) {
        (Get-FileHash -LiteralPath (Join-Path $stage $exe) -Algorithm SHA256).Hash.ToLower()
    }
    Invoke-Checked $cargo @('build', '--release', '--locked', '-j', "$Jobs", '-p', 'tm-dump')
    Publish-Stage 'tm-dump.exe'
    $env:TM_DUMP_SHA256 = Get-StageHash 'tm-dump.exe'
    Invoke-Checked $cargo @('build', '--release', '--locked', '-j', "$Jobs", '-p', 'tm-admin')
    Publish-Stage 'tm-admin.exe'
    $env:TM_ADMIN_SHA256 = Get-StageHash 'tm-admin.exe'
    Invoke-Checked $cargo @('build', '--release', '--locked', '-j', "$Jobs")
    Invoke-Checked $cargo @('build', '--release', '--locked', '-j', "$Jobs",
        '--manifest-path', 'tools\mkmsi\Cargo.toml')
    $mkmsi = Join-Path $root 'tools\mkmsi\target\release\mkmsi.exe'

    Write-Host '[2/4] stage and sign executables' -ForegroundColor Cyan
    # Sign copies, so cargo's own output stays as it was built.
    Publish-Stage 'tm.exe'
    Publish-Stage 'tm-ai.exe'
    # The hashes built into the executables are the hashes of the files that get packed.
    foreach ($check in @(
            @('tm.exe', 'tm-admin'), @('tm.exe', 'tm-dump'), @('tm-admin.exe', 'tm-dump'))) {
        $holder, $name = $check
        $packed = Get-StageHash "$name.exe"
        $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Join-Path $stage $holder)))
        if (-not $text.Contains("$name-sha256=$packed")) {
            throw "the $name.exe hash built into $holder does not match the $name.exe being packed"
        }
    }
    # tm.exe and tm-ai.exe must not import memory access or dump functions. Import names are
    # plain ASCII in the file, so a text search is a strict check.
    foreach ($exe in 'tm.exe', 'tm-ai.exe') {
        $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Join-Path $stage $exe)))
        foreach ($name in 'MiniDumpWriteDump', 'ReadProcessMemory', 'WriteProcessMemory', 'CreateRemoteThread') {
            if ($text.Contains($name)) { throw "$exe contains $name" }
        }
    }
    # All four load their imports from System32 only: the PE load configuration says so
    # (DependentLoadFlags = 0x800). That flag does not cover what those DLLs import in turn,
    # so anything loaded before main must be a KnownDLL (or comctl32, redirected by the
    # manifest); everything else is delay-loaded, after main has restricted the search path.
    $atStartup = 'advapi32.dll', 'combase.dll', 'comctl32.dll', 'gdi32.dll', 'imm32.dll',
        'kernel32.dll', 'ntdll.dll', 'ole32.dll', 'oleaut32.dll', 'psapi.dll', 'setupapi.dll',
        'shell32.dll', 'user32.dll'
    foreach ($exe in 'tm.exe', 'tm-admin.exe', 'tm-dump.exe', 'tm-ai.exe') {
        $b = [IO.File]::ReadAllBytes((Join-Path $stage $exe))
        $pe = [BitConverter]::ToInt32($b, 0x3c)
        $sections = [BitConverter]::ToUInt16($b, $pe + 6)
        $optional = $pe + 24
        $table = $optional + [BitConverter]::ToUInt16($b, $pe + 20)
        $rva = [BitConverter]::ToUInt32($b, $optional + 192)
        $flags = 0
        for ($i = 0; $i -lt $sections; $i++) {
            $s = $table + 40 * $i
            $size = [BitConverter]::ToUInt32($b, $s + 8)
            $start = [BitConverter]::ToUInt32($b, $s + 12)
            if ($rva -ge $start -and $rva -lt $start + $size) {
                $at = $rva - $start + [BitConverter]::ToUInt32($b, $s + 20)
                $flags = [BitConverter]::ToUInt16($b, $at + 0x4e)
            }
        }
        if ($flags -ne 0x800) { throw "$exe was not linked with /DEPENDENTLOADFLAG:0x800" }
        function Get-Offset([uint32]$address) {
            for ($i = 0; $i -lt $sections; $i++) {
                $s = $table + 40 * $i
                $size = [BitConverter]::ToUInt32($b, $s + 8)
                $start = [BitConverter]::ToUInt32($b, $s + 12)
                if ($address -ge $start -and $address -lt $start + $size) {
                    return $address - $start + [BitConverter]::ToUInt32($b, $s + 20)
                }
            }
            throw "$exe has a bad import table"
        }
        # The import directory is the second data directory; 20 bytes per DLL, name at +12.
        $at = Get-Offset ([BitConverter]::ToUInt32($b, $optional + 120))
        $count = 0
        while (($name = [BitConverter]::ToUInt32($b, $at + 12)) -ne 0) {
            $start = Get-Offset $name
            $end = [Array]::IndexOf($b, [byte]0, [int]$start)
            $dll = [Text.Encoding]::ASCII.GetString($b, $start, $end - $start).ToLower()
            if (-not $dll.StartsWith('api-ms-') -and $atStartup -notcontains $dll) {
                throw "$exe loads $dll at startup: add it to the DELAYLOAD list in its build.rs"
            }
            $at += 20
            $count++
        }
        if ($count -eq 0) { throw "${exe}: no imports found, the check did not run" }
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
    Remove-Item Env:TM_ADMIN_SHA256 -ErrorAction SilentlyContinue
    Remove-Item Env:TM_DUMP_SHA256 -ErrorAction SilentlyContinue
    Pop-Location
}
