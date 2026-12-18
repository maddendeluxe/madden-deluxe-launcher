# Fetch the xdelta3 the Windows launcher ships, into target\xdelta3 (or -Into), and check both files against their
# pinned SHA-256. build.ps1 stages it beside mdl-launcher.exe. Windows has no xdelta3 of its own, and the launcher
# runs it to build Deluxe from the player's stock disc (without it the first-run stops at "Could not start xdelta3: program not found").
#
# xdelta3 3.1.0 is GPLv2 (its README; COPYING in the source tarball). It ships as a separate program beside the
# launcher, with its licence and its exact source tarball (build.ps1 stages both under licenses\xdelta3).
param([string]$Into = (Join-Path $PSScriptRoot "..\..\target\xdelta3"))
$ErrorActionPreference = "Stop"
$Release = "https://github.com/jmacd/xdelta-gpl/releases/download/v3.1.0"
$Files = [ordered]@{
    "xdelta3-3.1.0-x86_64.exe.zip" = "b10e0d1df3e212e5a2d37d5c088d2f72ecec760bc3c26caeca51499c3118b93a"
    "xdelta3-3.1.0.tar.gz"         = "114543336ab6cee3764e3c03202701ef79d7e5e8e4863fe64811e4d9e61884dc"
}
New-Item -ItemType Directory -Force $Into | Out-Null
foreach ($name in $Files.Keys) {
    $dest = Join-Path $Into $name
    if (-not (Test-Path -LiteralPath $dest)) { Invoke-WebRequest -UseBasicParsing "$Release/$name" -OutFile $dest }
    $got = (Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($got -ne $Files[$name]) { Remove-Item -LiteralPath $dest; throw "$name has SHA-256 $got, not the pinned $($Files[$name]). Removed; nothing kept." }
    Write-Host "xdelta3: $name OK ($got)"
}
