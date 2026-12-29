# Windows. Default exports PNGs off-screen. -Cost shows the click-through pill for 20 s.
param([switch]$Cost, [string]$Shots = 'D:\sst-build\w4-shots')
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..\..").Path
$saved = @{}
foreach ($key in 'CARGO_BUILD_JOBS','CARGO_TARGET_DIR','SST_TEST_APP_ID','SST_TEST_AI_URL','SST_OVERLAY_SHOTS','PATH') {
    $saved[$key] = [Environment]::GetEnvironmentVariable($key)
}
$env:CARGO_BUILD_JOBS = '5'
$env:CARGO_TARGET_DIR = Join-Path $root 'target'
$env:SST_TEST_APP_ID = 'com.simplesaytype.e2e'
$env:SST_TEST_AI_URL = 'http://127.0.0.1:8978'
$env:SST_OVERLAY_SHOTS = $Shots
$env:PATH = "$env:USERPROFILE\.cargo\bin;C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin;$env:PATH"

Push-Location (Join-Path $root 'client\src-tauri')
try {
    if ($Cost) {
        # Optimize the overlay without rebuilding the entire dependency tree in release mode.
        cargo test --locked --offline --config profile.test.package.simple-say-type.opt-level=2 overlay_native::evidence::cost -- --ignored --exact --nocapture
    } else {
        cargo test --locked --offline overlay_native::evidence::shots -- --ignored --exact --nocapture
    }
    if ($LASTEXITCODE -ne 0) { throw "Overlay test failed ($LASTEXITCODE)" }
} finally {
    Pop-Location
    foreach ($key in $saved.Keys) { [Environment]::SetEnvironmentVariable($key, $saved[$key]) }
}
