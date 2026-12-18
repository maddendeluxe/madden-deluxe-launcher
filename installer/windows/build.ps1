# Build the Madden 09 Deluxe Launcher's Windows installer.
#
#   .\build.ps1 -Version 1.2.3
#   .\build.ps1 -Version 1.2.3 -Channel beta
#   .\build.ps1 -Version 1.2.3 -Binaries C:\path\to\cross-built\release
#
# Stages a payload (the launcher, mdlctl, SDL3, the WebView2 loader when the
# build needs one, and xdelta3 with its licence and source), then compiles
# mdl-launcher.iss. The installer carries no game files, no emulator and no
# textures: the launcher's own setup takes the player's disc image, downloads
# PenguinScreen2 and installs the team's texture pack.

param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    # "stable" is what players get. "beta" installs side by side with its own
    # AppId, name, folder and data root. See the channel notes in mdl-launcher.iss.
    [ValidateSet("stable", "beta")]
    [string]$Channel = "stable",
    # A folder holding already-built mdl-launcher.exe and mdlctl.exe (and
    # WebView2Loader.dll, which a windows-gnu build needs beside the launcher),
    # for example a cross build from Linux. Empty: build them here with cargo.
    [string]$Binaries = "",
    # SDL3.dll and SDL3-LICENSE.txt, as installer\sdl3\build-sdl3.sh --windows
    # writes them. The launcher reads controllers through SDL3.
    [string]$Sdl3Dir = (Join-Path $PSScriptRoot "..\..\target\sdl3"),
    # The two files fetch-xdelta3.ps1 downloads: the official xdelta3 3.1.0
    # x86_64 exe zip and its GPLv2 source tarball. The launcher runs xdelta3 to
    # build Deluxe from the player's stock disc, and Windows has none of its own.
    [string]$Xdelta3Dir = (Join-Path $PSScriptRoot "..\..\target\xdelta3"),
    # Leave the WebView2 bootstrapper out. The installer then only warns when
    # the runtime is missing, instead of installing it.
    [switch]$NoWebView2,
    # Carry the whole WebView2 runtime (about 247 MB) rather than the 1.7 MB
    # downloader, for a machine with no usable connection.
    [switch]$OfflineWebView2,
    [string]$Iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
)

$ErrorActionPreference = "Stop"
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$payload = Join-Path $root "target\installer-payload"
$scratch = Join-Path $root "target\installer-out"
$dist = Join-Path $root "dist"
$AppName = if ($Channel -eq "beta") { "Madden 09 Deluxe Beta" } else { "Madden 09 Deluxe" }

if (-not (Test-Path -LiteralPath $Iscc -PathType Leaf)) { throw "Inno Setup 6 not found at $Iscc. Pass -Iscc <path to ISCC.exe>. Nothing was built." }

# -----------------------------------------------------------------------------
# The launcher's own programs
# -----------------------------------------------------------------------------

if ($Binaries) {
    $bin = (Resolve-Path -LiteralPath $Binaries).Path
    Write-Host "Using the programs in $bin"
} else {
    Write-Host "Building release programs (stamped $Version)"
    Push-Location $root
    # The version the programs report, read at compile time by mdl-ui.
    $env:MDL_BUILD_VERSION = $Version
    cargo build --release -p mdl-ui -p mdl-cli
    if ($LASTEXITCODE -ne 0) { Pop-Location; throw "cargo build failed. Nothing was built." }
    Pop-Location
    $bin = Join-Path $root "target\release"
}
foreach ($name in @("mdl-launcher.exe", "mdlctl.exe")) {
    if (-not (Test-Path -LiteralPath (Join-Path $bin $name) -PathType Leaf)) { throw "No $name in $bin. Nothing was built." }
}
foreach ($name in @("SDL3.dll", "SDL3-LICENSE.txt")) {
    if (-not (Test-Path -LiteralPath (Join-Path $Sdl3Dir $name) -PathType Leaf)) { throw "No $name in $Sdl3Dir. Build it with installer\sdl3\build-sdl3.sh --windows, or pass -Sdl3Dir. Nothing was built." }
}

# A fresh payload every time. Renamed aside first, deleted second: a rename
# fails before touching anything when a file inside is in use (a launcher
# started from it), where a recursive delete would empty half the folder.
if (Test-Path -LiteralPath $payload) {
    $aside = "{0}.old-{1}" -f $payload, (Get-Date -Format "yyyyMMdd-HHmmss")
    Rename-Item -LiteralPath $payload -NewName (Split-Path $aside -Leaf)
    Remove-Item -LiteralPath $aside -Recurse -Force
}
New-Item -ItemType Directory -Force $payload | Out-Null

Copy-Item -LiteralPath (Join-Path $bin "mdl-launcher.exe") -Destination $payload
Copy-Item -LiteralPath (Join-Path $bin "mdlctl.exe") -Destination $payload
$loader = Join-Path $bin "WebView2Loader.dll"
if (Test-Path -LiteralPath $loader -PathType Leaf) {
    Copy-Item -LiteralPath $loader -Destination $payload
    Write-Host "WebView2Loader.dll: staged beside the launcher"
} else {
    Write-Host "WebView2Loader.dll: none beside the programs (an MSVC build links it in)"
}
Copy-Item -LiteralPath (Join-Path $Sdl3Dir "SDL3.dll") -Destination $payload
$sdlLic = Join-Path $payload "licenses\SDL3"
New-Item -ItemType Directory -Force $sdlLic | Out-Null
Copy-Item -LiteralPath (Join-Path $Sdl3Dir "SDL3-LICENSE.txt") -Destination (Join-Path $sdlLic "LICENSE.txt")
Write-Host "SDL3: staged beside the launcher (licence in licenses\SDL3)"
$dbLic = Join-Path $payload "licenses\SDL_GameControllerDB"
New-Item -ItemType Directory -Force -Path $dbLic | Out-Null
Copy-Item -LiteralPath (Join-Path $root "assets\sdl\LICENSE.txt") -Destination (Join-Path $dbLic "LICENSE.txt")
Write-Host "SDL controller database licence: staged in licenses\SDL_GameControllerDB (zlib)"
# The Rust crates built into the programs: their licence texts in one file.
# A cross build brings it beside the programs (installer/third-party-licences.sh,
# as the GitHub build runs it); a build here writes it from Cargo's registry.
$rustLic = Join-Path $payload "licenses\rust-crates"
New-Item -ItemType Directory -Force -Path $rustLic | Out-Null
$given = Join-Path $bin "THIRD-PARTY-RUST.txt"
if (Test-Path -LiteralPath $given -PathType Leaf) {
    Copy-Item -LiteralPath $given -Destination (Join-Path $rustLic "THIRD-PARTY.txt")
} else {
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
    $reg = Join-Path $cargoHome "registry\src"
    Push-Location $root
    $lines = cargo tree --locked -e normal -p mdl-ui -p mdl-cli --prefix none --format "{p}|{l}"
    if ($LASTEXITCODE -ne 0) { Pop-Location; throw "cargo tree failed. Nothing was built." }
    Pop-Location
    $crates = $lines | ForEach-Object { ($_ -replace ' \(\*\)', '') -replace ' \(proc-macro\)', '' } |
        Where-Object { $_.Trim() -and $_ -notmatch ' \([A-Za-z]:\\|^mdl-' } | Sort-Object -Unique
    $text = New-Object System.Text.StringBuilder
    [void]$text.AppendLine("Third-party Rust crates built into the Madden 09 Deluxe Launcher's programs (Windows)")
    [void]$text.AppendLine("Each section is one crate: its name, version and licence, then the licence files it ships.")
    foreach ($c in $crates) {
        $pkg, $licence = $c -split '\|', 2
        $name = $pkg -replace ' v.*$', ''; $ver = $pkg -replace '^.* v', ''
        [void]$text.AppendLine(""); [void]$text.AppendLine("=" * 80)
        [void]$text.AppendLine("$name $ver  (licence: $licence)"); [void]$text.AppendLine("=" * 80)
        $dir = Get-ChildItem -LiteralPath $reg -Directory -ErrorAction SilentlyContinue |
            ForEach-Object { Join-Path $_.FullName "$name-$ver" } | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
        $files = if ($dir) { Get-ChildItem -LiteralPath $dir -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)' } | Sort-Object Name } else { @() }
        if ($files) { foreach ($f in $files) { [void]$text.AppendLine("--- $($f.Name)"); [void]$text.AppendLine((Get-Content -Raw -LiteralPath $f.FullName)) } }
        else { [void]$text.AppendLine("(this crate ships no licence file; its licence is the expression above)") }
    }
    Set-Content -LiteralPath (Join-Path $rustLic "THIRD-PARTY.txt") -Value $text.ToString() -Encoding UTF8
}
Write-Host "Rust crate licences: staged in licenses\rust-crates"
$ownLic = Join-Path $payload "licenses\madden-deluxe-launcher"
New-Item -ItemType Directory -Force $ownLic | Out-Null
Copy-Item -LiteralPath (Join-Path $root "LICENSE") -Destination (Join-Path $ownLic "LICENSE.txt")
Write-Host "Launcher licence: staged in licenses\madden-deluxe-launcher (GPL-2.0-or-later)"

# -----------------------------------------------------------------------------
# xdelta3, beside the launcher, where the import looks first
# (game_import::xdelta_program), with its GPLv2 licence and its exact source
# under licenses\xdelta3. Both inputs are checked against the same pins as
# fetch-xdelta3.ps1, and the exe inside the zip against its own.
# -----------------------------------------------------------------------------

$xdPins = @{
    "xdelta3-3.1.0-x86_64.exe.zip" = "b10e0d1df3e212e5a2d37d5c088d2f72ecec760bc3c26caeca51499c3118b93a"
    "xdelta3-3.1.0.tar.gz"         = "114543336ab6cee3764e3c03202701ef79d7e5e8e4863fe64811e4d9e61884dc"
    "xdelta3-3.1.0-x86_64.exe"     = "6855c01cf4a1662ba421e6f95370cf9afa2b3ab6c148473c63efe60d634dfb9a"
}
foreach ($name in @("xdelta3-3.1.0-x86_64.exe.zip", "xdelta3-3.1.0.tar.gz")) {
    $f = Join-Path $Xdelta3Dir $name
    if (-not (Test-Path -LiteralPath $f -PathType Leaf)) { throw "No $name in $Xdelta3Dir. Run installer\windows\fetch-xdelta3.ps1 first. Nothing was built." }
    $got = (Get-FileHash -LiteralPath $f -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($got -ne $xdPins[$name]) { throw "$name has SHA-256 $got, not the pinned $($xdPins[$name]). Nothing was built." }
}
$xdTmp = Join-Path $root "target\xdelta3-unpacked"
Remove-Item -Recurse -Force -LiteralPath $xdTmp -ErrorAction SilentlyContinue
Expand-Archive -LiteralPath (Join-Path $Xdelta3Dir "xdelta3-3.1.0-x86_64.exe.zip") -DestinationPath $xdTmp
$xdExe = Join-Path $xdTmp "xdelta3-3.1.0-x86_64.exe"
$got = (Get-FileHash -LiteralPath $xdExe -Algorithm SHA256).Hash.ToLowerInvariant()
if ($got -ne $xdPins["xdelta3-3.1.0-x86_64.exe"]) { throw "The xdelta3 exe in the zip has SHA-256 $got, not the pinned one. Nothing was built." }
Copy-Item -LiteralPath $xdExe -Destination (Join-Path $payload "xdelta3.exe")
$xdLic = Join-Path $payload "licenses\xdelta3"
New-Item -ItemType Directory -Force $xdLic | Out-Null
Copy-Item -LiteralPath (Join-Path $Xdelta3Dir "xdelta3-3.1.0.tar.gz") -Destination $xdLic
tar -xzf (Join-Path $Xdelta3Dir "xdelta3-3.1.0.tar.gz") -C $xdTmp "xdelta3-3.1.0/COPYING"
if ($LASTEXITCODE -ne 0) { throw "COPYING could not be read from the xdelta3 source tarball. Nothing was built." }
Copy-Item -LiteralPath (Join-Path $xdTmp "xdelta3-3.1.0\COPYING") -Destination (Join-Path $xdLic "COPYING")
Set-Content -LiteralPath (Join-Path $xdLic "README.txt") -Encoding ASCII -Value @(
    "xdelta3.exe beside the launcher is xdelta3 3.1.0 (x86_64), unmodified, from",
    "https://github.com/jmacd/xdelta-gpl/releases/tag/v3.1.0",
    "It is licensed under the GNU General Public License version 2 (COPYING).",
    "Its complete source is xdelta3-3.1.0.tar.gz in this folder.",
    "The launcher runs it as a separate program to build Madden 09 Deluxe from your stock disc."
)
Remove-Item -Recurse -Force -LiteralPath $xdTmp
Write-Host "xdelta3: staged beside the launcher (3.1.0, GPLv2; licence and source in licenses\xdelta3)"

# The channel marker the launcher reads at start. Only a beta carries one: the
# absence of the file IS the stable channel.
if ($Channel -eq "beta") {
    Set-Content (Join-Path $payload "channel") "beta" -Encoding ASCII -NoNewline
    Write-Host "Channel: beta (marker staged; the launcher uses its own data folder)"
} else {
    Write-Host "Channel: stable"
}

# -----------------------------------------------------------------------------
# The WebView2 bootstrapper
# -----------------------------------------------------------------------------
#
# WebView2 draws the launcher's window. A fresh Windows image may not have it,
# and without it the window opens blank. The bootstrapper is fetched once into
# target\redist and its signature is checked before it ships: it is the one
# file in the payload the launcher's authors did not build, and it runs with
# the installer's rights.
$redistArg = $null
$webView2Arg = $null
if (-not $NoWebView2) {
    $redist = Join-Path $root "target\redist"
    $wv = if ($OfflineWebView2) {
        @{ Name = "MicrosoftEdgeWebView2RuntimeInstallerX64.exe"; Url = "https://go.microsoft.com/fwlink/?linkid=2124701"; What = "runtime" }
    } else {
        @{ Name = "MicrosoftEdgeWebView2Setup.exe"; Url = "https://go.microsoft.com/fwlink/p/?LinkId=2124703"; What = "bootstrapper" }
    }
    $wvPath = Join-Path $redist $wv.Name
    if (-not (Test-Path $wvPath)) {
        New-Item -ItemType Directory -Force $redist | Out-Null
        Write-Host "Downloading the WebView2 $($wv.What) from Microsoft"
        Invoke-WebRequest -Uri $wv.Url -OutFile $wvPath -UseBasicParsing
    }
    $sig = Get-AuthenticodeSignature $wvPath
    if ($sig.Status -ne "Valid" -or $sig.SignerCertificate.Subject -notmatch "O=Microsoft Corporation") {
        Remove-Item $wvPath -Force
        throw "The WebView2 $($wv.What) is not validly signed by Microsoft (status $($sig.Status)). Deleted. Nothing was built."
    }
    Write-Host ("WebView2 {0}: {1:N1} MB, signed by {2}" -f `
        $wv.What, ((Get-Item $wvPath).Length / 1MB), $sig.SignerCertificate.Subject.Split(",")[0])
    $redistArg = "/DRedist=$redist"
    $webView2Arg = "/DWebView2File=$($wv.Name)"
} else {
    Write-Host "WebView2 left out. The installer will warn if the runtime is missing."
}

# -----------------------------------------------------------------------------
# Compile
# -----------------------------------------------------------------------------

if (Test-Path -LiteralPath $scratch) { Remove-Item -LiteralPath $scratch -Recurse -Force }
New-Item -ItemType Directory -Force $scratch | Out-Null
$isccArgs = @("/Qp", "/DAppVersion=$Version", "/DChannel=$Channel", "/DPayload=$payload", "/DOutDir=$scratch")
if ($redistArg) { $isccArgs += $redistArg }
if ($webView2Arg) { $isccArgs += $webView2Arg }
$isccArgs += (Join-Path $PSScriptRoot "mdl-launcher.iss")

# Run through Start-Process with the streams sent to files. NOT
# `& $Iscc ... 2>&1`: in Windows PowerShell, redirecting a native command's
# stderr wraps every line in an ErrorRecord, which under ErrorActionPreference
# Stop fails the call whatever the exit code was. Quoted here, because
# Start-Process joins the list with spaces and quotes nothing.
$outLog = Join-Path $root "target\iscc.out.log"
$errLog = Join-Path $root "target\iscc.err.log"
$quoted = $isccArgs | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } }
$run = Start-Process -FilePath $Iscc -ArgumentList $quoted -Wait -PassThru -NoNewWindow `
    -RedirectStandardOutput $outLog -RedirectStandardError $errLog
$log = @()
foreach ($f in $outLog, $errLog) { if (Test-Path $f) { $log += Get-Content $f } }
if ($run.ExitCode -ne 0) { throw "ISCC failed (exit $($run.ExitCode)):`n" + ($log -join "`n") }

$name = ("$AppName Launcher Setup $Version.exe") -replace " ", "-"
$built = Join-Path $scratch $name
if (-not (Test-Path -LiteralPath $built -PathType Leaf)) { throw "ISCC reported success but $name is not in $scratch. Nothing was built." }
New-Item -ItemType Directory -Force $dist | Out-Null
$target = Join-Path $dist $name
Copy-Item -LiteralPath $built -Destination $target -Force
Remove-Item -LiteralPath $scratch -Recurse -Force
$hash = (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath "$target.sha256" -Encoding ASCII -NoNewline -Value "$hash  $name"
Write-Host ("Built {0}  {1:N1} MB  sha256 {2}" -f $name, ((Get-Item -LiteralPath $target).Length / 1MB), $hash)
