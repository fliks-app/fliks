<#
.SYNOPSIS
    Fetch the Windows binaries bundled into the Fliks server app, for this machine's architecture.

.DESCRIPTION
    Downloads PostgreSQL, sha256-checked: EDB binaries into ..\Vendored\pgsql on x64, MSYS2's
    packages into ..\Vendored\pgsql-arm64 on ARM64.
    ffmpeg and the other media tools come from the engine's tools pack
    (engine.lock), fetched by build-app.ps1. Idempotent: skips a component
    already present.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$vendored = Join-Path $root 'Vendored'
New-Item -ItemType Directory -Force -Path $vendored | Out-Null

# ── Versions ──
# EDB "binaries" zip (no installer) — verify the build suffix at
# https://www.enterprisedb.com/download-postgresql-binaries
$PgVersion = '18.0-1'
# sha256 of that zip (EDB publishes none; computed from the download over HTTPS).
$PgSha256 = '4a1ea6e6ecbde1747103c7b5bc0674cc415b9aa8ef7b7bad3a4ee38c37c051b1'

# ARM64: EDB publishes no binaries. MSYS2's PostgreSQL, with the dependency versions it was built
# with (its .BUILDINFO): MSYS2 is a rolling release, so the whole set is pinned.
$PgArmPackages = [ordered]@{
    'postgresql-18.7-2' = '2cdefab31b363e6812a8dcc7724b5a2371cb161f0830e464b0854613f4ef82f1'
    'gettext-runtime-1.0-1' = 'b5364a7c78cc4b73273a4a28e07e3c6d9cc8ec0ce269527409d944ab1c8f5a70'
    'icu-78.3-4' = '6e83c08f0c13c3d0215c1061899b003d47f8ee82c258d5f1fa4700ca215845a6'
    'libc++-23.1.5-1' = '1b97980cdb09ea06478e4c790b47c2eef63f9105e298cfe588ed7bac1768c02a'
    'libiconv-1.19.1-1' = '71091b7681d3e94820422793a8c23b612d52b1a858615d95acbb389cd3dd7206'
    'libunwind-23.1.5-1' = '9de9c433c558849141e5b97d806cb8afa26d715621590efa507d0aa15a14defa'
    'libwinpthread-14.0.0.r598.ge3d18511f-1' = 'fc3af1aaa693a3c63d2b3e02709c5644070e5525b5ec48814d01d9ef9333f44c'
    'libxml2-2.15.4-3' = 'e9834f865456b02022614f412c25aa998895ea241ff5977a609c260c5920fe94'
    'lz4-1.11.1-1' = '5952821b1e9b3f130dc476c1825d3b7d990290571dae1a473671f5e64d98015e'
    'openssl-4.1.0-1' = '3117cdcbf162d092bf01239675f0b9596dbac37b84c4f6374e6ab5283230201f'
    'readline-8.3.003-1' = '98fbc894cff6f587ddcd573d3130062fd61e5e4fbb1b28bc228b2124911d0111'
    'termcap-1.3.1-8' = 'f1163ca67a3580167fd334f5d5cb74cbba6146475817926919998a47ff0cda02'
    'xz-5.8.4-1' = '3a9cad5162492a7c2e3dd215cc20e3432f68ffa453e130954cd9fa9bbecf349a'
    'zlib-1.4-2' = 'ff28742649461c300f8817cc106252ad817aab9611f391c8112ba73f30dafa70'
    'zstd-1.5.7-2' = 'f1444d0e664c6e60b324453ca3158ea159b1e880ba57ea229fbdc58e7ba5d9d2'
}

$arm = $env:PROCESSOR_ARCHITECTURE -eq 'ARM64'
$pgsql = Join-Path $vendored $(if ($arm) { 'pgsql-arm64' } else { 'pgsql' })

$ProgressPreference = 'SilentlyContinue'

# tar.exe (bsdtar, in Windows 10+) extracts zips far faster than Expand-Archive.
function Get-Archive([string]$url, [string]$sha256, [string]$dest, [string[]]$Exclude = @()) {
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
    New-Item -ItemType Directory -Force -Path $tmp, $dest | Out-Null
    $zip = Join-Path $tmp 'archive.zip'
    Write-Host "    [fetch] $url"
    Invoke-WebRequest -Uri $url -OutFile $zip
    if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $sha256) { throw "sha256 mismatch for $url" }
    tar -xf $zip -C $dest ($Exclude | ForEach-Object { "--exclude=$_" })
    if ($LASTEXITCODE -ne 0) { throw "tar failed on $url ($LASTEXITCODE)" }
    Remove-Item -Recurse -Force $tmp
}

Write-Host "==> Fetching vendored binaries to $vendored"

# ── PostgreSQL (EDB binaries) ──
if (Test-Path (Join-Path $pgsql 'bin\postgres.exe')) {
    Write-Host '    [skip] PostgreSQL already present'
} elseif ($arm) {
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
    foreach ($p in $PgArmPackages.GetEnumerator()) {
        $dest = Join-Path $tmp $(if ($p.Key -like 'postgresql-*') { 'pg' } else { 'deps' })
        Get-Archive "https://repo.msys2.org/mingw/clangarm64/mingw-w64-clang-aarch64-$($p.Key)-any.pkg.tar.zst" $p.Value $dest
    }
    $from = Join-Path $tmp 'pg\clangarm64'
    $deps = Join-Path $tmp 'deps\clangarm64'
    New-Item -ItemType Directory -Force "$pgsql\bin", "$pgsql\lib", "$pgsql\share\licenses" | Out-Null
    Copy-Item "$from\bin\*.exe", "$from\bin\*.dll", "$deps\bin\*.dll" "$pgsql\bin"
    Copy-Item "$from\lib\postgresql" "$pgsql\lib" -Recurse
    Copy-Item "$from\share\postgresql" "$pgsql\share" -Recurse
    Copy-Item "$deps\share\licenses\*" "$pgsql\share\licenses" -Recurse
    # Development files, and the script languages whose interpreters are not shipped.
    Remove-Item -Recurse -Force "$pgsql\lib\postgresql\pgxs", "$pgsql\lib\postgresql\*plpython*", "$pgsql\lib\postgresql\*pltcl*", "$pgsql\lib\postgresql\*plperl*"
    Remove-Item -Recurse -Force $tmp
    Write-Host "    [done] PostgreSQL ($($PgArmPackages.Keys | Select-Object -First 1))"
} else {
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
    # Archive root is `pgsql/`. pgAdmin alone is ~19k files / 700 MB the server never runs.
    Get-Archive "https://get.enterprisedb.com/postgresql/postgresql-$PgVersion-windows-x64-binaries.zip" $PgSha256 $tmp `
        -Exclude 'pgsql/pgAdmin*', 'pgsql/doc', 'pgsql/include', 'pgsql/StackBuilder'
    Copy-Item (Join-Path $tmp 'pgsql') $pgsql -Recurse -Force
    Remove-Item -Recurse -Force $tmp
    Write-Host "    [done] PostgreSQL $PgVersion"
}

# ── VC++ 2015-2022 runtime, app-local next to the exes that link it ──
# The PG18 EDB binaries are built with a recent VS toolset; on a host
# whose system MSVCP140.dll is older they crash (0xC0000005 ACCESS_VIOLATION —
# seen at initdb). Windows searches the exe's own directory before System32, so
# bundling the runtime beside each exe makes it load the correct version.
$vcDlls = @(
    'MSVCP140.dll', 'MSVCP140_1.dll', 'MSVCP140_2.dll', 'MSVCP140_atomic_wait.dll',
    'VCRUNTIME140.dll', 'CONCRT140.dll'
)
# x64 only: ARM64 binaries never import it, and ARM64 Windows ships just the x64 one.
if (-not $arm) { $vcDlls += 'VCRUNTIME140_1.dll' }
foreach ($dll in $vcDlls) {
    $src = Join-Path $env:SystemRoot "System32\$dll"
    $dst = Join-Path $pgsql "bin\$dll"
    if ((Test-Path $src) -and -not (Test-Path $dst)) { Copy-Item $src $dst -Force }
}
$mp = Join-Path $pgsql 'bin\MSVCP140.dll'
if (Test-Path $mp) {
    Write-Host "    [done] VC++ runtime bundled ($((Get-Item $mp).VersionInfo.FileVersion))"
} else {
    Write-Warning 'MSVCP140.dll not bundled; postgres may crash on hosts with an old VC++ runtime'
}

Write-Host ''
Write-Host "==> Vendored binaries ready in $vendored"
& (Join-Path $pgsql 'bin\postgres.exe') --version
