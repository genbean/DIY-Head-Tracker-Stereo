# Builds the release, stages every file the program needs, and compiles the installer.
#   powershell -ExecutionPolicy Bypass -File software\installer\build.ps1
# Output: software\dist\StereoHeadTracker-Setup-<version>.exe and software\dist\StereoHeadTracker-<version>-portable.zip
# Needs: Rust (MSVC) with the RP2040 target (rustup target add thumbv6m-none-eabi),
#        Visual Studio Build Tools (for the VC++ runtime files), Inno Setup 6.

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
Write-Host "Stereo Head Tracker $version"

# 1. build
# Keep the build machine's folders out of the binaries: library source paths (in panic messages)
# are written relative to the user profile, and the exe records only the .pdb's file name.
$private = "'--remap-path-prefix=$($env:USERPROFILE)=~','-Clink-arg=/PDBALTPATH:%_PDB%'"
cargo build --release --bin StereoHeadTracker --bin TrackIR --bin make_boards --bin make_uf2 --config "build.rustflags=[$private]"
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
$rel = Join-Path $root 'target\release'
# the DLLs games load, with the C runtime linked in (games may not have it)
cargo build --release --manifest-path game-dlls\Cargo.toml --config "target.x86_64-pc-windows-msvc.rustflags=['-C','target-feature=+crt-static',$private]"
if ($LASTEXITCODE -ne 0) { throw 'game DLL build failed' }
$dlls = Join-Path $root 'game-dlls\target\release'
# the USB key device's firmware, rebuilt so the shipped file always matches the source
cargo build --release --manifest-path usb-keys\firmware\Cargo.toml --target thumbv6m-none-eabi
if ($LASTEXITCODE -ne 0) { throw 'USB key device firmware build failed (rustup target add thumbv6m-none-eabi?)' }

# 2. stage
$dist = Join-Path $root 'dist'
$stage = Join-Path $dist 'stage'
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage, "$stage\models", "$stage\licenses", "$stage\usb-keys" | Out-Null
Copy-Item "$rel\StereoHeadTracker.exe", "$rel\DirectML.dll", "$rel\TrackIR.exe" $stage
Copy-Item "$dlls\NPClient64.dll", "$dlls\freetrackclient64.dll" $stage
& "$rel\make_uf2.exe" 'usb-keys\firmware\target\thumbv6m-none-eabi\release\usb-keys-firmware' "$stage\usb-keys\stereo-ht-keys.uf2"
if ($LASTEXITCODE -ne 0) { throw 'make_uf2 failed' }

# Visual C++ runtime, app-local
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$crt = $null
if (Test-Path $vswhere) {
    $vs = & $vswhere -latest -products * -property installationPath
    $crt = Get-ChildItem -Path (Join-Path $vs 'VC\Redist\MSVC') -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending |
        ForEach-Object { Get-ChildItem -Path (Join-Path $_.FullName 'x64') -Directory -Filter 'Microsoft.VC14*.CRT' -ErrorAction SilentlyContinue } |
        Select-Object -First 1
}
if (-not $crt) { throw 'Visual C++ redistributable files not found (install Visual Studio Build Tools)' }
foreach ($f in 'vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll', 'msvcp140_1.dll') {
    Copy-Item (Join-Path $crt.FullName $f) $stage
}
Write-Host "VC++ runtime from $($crt.FullName)"

# models, checked against SHA256SUMS
Copy-Item models\*.onnx, models\README.md, models\SHA256SUMS "$stage\models"
foreach ($line in Get-Content models\SHA256SUMS) {
    if ($line -match '^([0-9a-f]{64})\s+\*?(.+)$') {
        $h = (Get-FileHash -Algorithm SHA256 (Join-Path "$stage\models" $Matches[2])).Hash.ToLower()
        if ($h -ne $Matches[1]) { throw "checksum mismatch: $($Matches[2])" }
    }
}
Write-Host 'models verified'

# printable boards, licences, readme
& "$rel\make_boards.exe" "$stage\boards"
if ($LASTEXITCODE -ne 0) { throw 'make_boards failed' }
Copy-Item installer\licenses\* "$stage\licenses"
Copy-Item ..\LICENSE "$stage\licenses\LICENSE-MIT-StereoHeadTracker.txt"
Copy-Item installer\README.txt $stage

# 3. installer
$iscc = @(
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 (ISCC.exe) not found' }
& $iscc "/DAppVersion=$version" "/DStageDir=$stage" (Join-Path $root 'installer\StereoHeadTracker.iss')
if ($LASTEXITCODE -ne 0) { throw 'ISCC failed' }

# 4. portable zip
$zip = Join-Path $dist "StereoHeadTracker-$version-portable.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage\*" -DestinationPath $zip

Get-ChildItem $dist -File | Select-Object Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
