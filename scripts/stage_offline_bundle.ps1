$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$bundleDeps = Join-Path $root "src-tauri\bundle_deps"
$licensesDir = Join-Path $root "licenses"

New-Item -ItemType Directory -Force -Path $bundleDeps, $licensesDir | Out-Null

# 1. Stage ONNX Runtime DLLs from .venv
$ortCapi = Join-Path $root ".venv\Lib\site-packages\onnxruntime\capi"
Copy-Item (Join-Path $ortCapi "onnxruntime.dll") (Join-Path $bundleDeps "onnxruntime.dll") -Force
Copy-Item (Join-Path $ortCapi "onnxruntime_providers_shared.dll") (Join-Path $bundleDeps "onnxruntime_providers_shared.dll") -Force

# 2. Download official Microsoft VC++ Redistributable x64 for offline bundling
$vcPath = Join-Path $bundleDeps "vc_redist.x64.exe"
if (-not (Test-Path $vcPath) -or ((Get-Item $vcPath).Length -lt 5000000)) {
    Write-Host "Downloading Microsoft Visual C++ Redistributable (x64)..."
    Invoke-WebRequest -Uri "https://aka.ms/vs/17/release/vc_redist.x64.exe" -OutFile $vcPath -UseBasicParsing
}

# 3. Sync third-party license files into licenses/
Copy-Item (Join-Path $root "models\LICENSE") (Join-Path $licensesDir "PP-OCRv6_LICENSE.txt") -Force
Copy-Item (Join-Path $root "models\MODEL_LICENSES.md") (Join-Path $licensesDir "MODEL_LICENSES.md") -Force
Copy-Item (Join-Path $root ".venv\Lib\site-packages\onnxruntime\LICENSE") (Join-Path $licensesDir "ONNXRUNTIME_LICENSE.txt") -Force
Copy-Item (Join-Path $root "dictionaries\README_sl_SI.txt") (Join-Path $licensesDir "SL_SI_DICTIONARY_README.txt") -Force
$figLic = Join-Path $root "ui\node_modules\@fontsource-variable\figtree\LICENSE"
if (Test-Path $figLic) {
    Copy-Item $figLic (Join-Path $licensesDir "FIGTREE_OFL_LICENSE.txt") -Force
}

Write-Host "Staged offline bundle dependencies successfully:"
Get-ChildItem $bundleDeps | Select-Object Name, Length
Get-ChildItem $licensesDir | Select-Object Name, Length
