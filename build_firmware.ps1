# Compiles the universal SLWF-08 firmware once so it can be bundled into standalone executables.
$ErrorActionPreference = "Stop"

$scriptsDir = python -c "import sysconfig; print(sysconfig.get_path('scripts', 'nt_user'))"
$globalScriptsDir = python -c "import sysconfig; print(sysconfig.get_path('scripts'))"
$env:PATH = "$scriptsDir;$globalScriptsDir;$env:PATH"

if (-not (Get-Command esphome -ErrorAction SilentlyContinue)) {
    Write-Host "Installing ESPHome CLI..." -ForegroundColor Cyan
    python -m pip install esphome
}

Write-Host "Compiling esphome\slwf-08-universal.yaml..." -ForegroundColor Cyan
esphome compile esphome\slwf-08-universal.yaml

$bin = "esphome\.esphome\build\slwf-08-lg-cec\.pioenvs\slwf-08-lg-cec\firmware.bin"
if (-not (Test-Path $bin)) {
    throw "Expected firmware binary not found at: $bin"
}

New-Item -ItemType Directory -Force -Path "firmware" | Out-Null
Copy-Item $bin "firmware\slwf-08-universal.bin" -Force
Write-Host "`nFirmware ready at: firmware\slwf-08-universal.bin" -ForegroundColor Green
