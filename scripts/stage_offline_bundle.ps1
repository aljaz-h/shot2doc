param(
    [switch]$IncludeMedium
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
Add-Type -AssemblyName System.IO.Compression.FileSystem

$root = Split-Path -Parent $PSScriptRoot
$bundleDeps = Join-Path $root "src-tauri\bundle_deps"
$mediumDeps = Join-Path $bundleDeps "medium_models"
$licensesDir = Join-Path $root "licenses"
$dlCache = Join-Path $root "target\dl_cache"

New-Item -ItemType Directory -Force -Path $bundleDeps, $licensesDir, $dlCache | Out-Null

# 1. Stage Microsoft.ML.OnnxRuntime.DirectML (1.24.4) + Microsoft.AI.DirectML (1.15.4)
$ortNupkg = Join-Path $dlCache "microsoft.ml.onnxruntime.directml.1.24.4.nupkg"
if (-not (Test-Path $ortNupkg)) {
    Write-Host "Downloading Microsoft.ML.OnnxRuntime.DirectML 1.24.4..."
    Invoke-WebRequest -Uri "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.24.4/microsoft.ml.onnxruntime.directml.1.24.4.nupkg" -OutFile $ortNupkg -UseBasicParsing
}
$zOrt = [System.IO.Compression.ZipFile]::OpenRead($ortNupkg)
foreach ($e in $zOrt.Entries) {
    if ($e.FullName -eq "runtimes/win-x64/native/onnxruntime.dll" -or
        $e.FullName -eq "runtimes/win-x64/native/onnxruntime_providers_shared.dll") {
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($e, (Join-Path $bundleDeps $e.Name), $true)
    }
    elseif ($e.FullName -eq "LICENSE.txt" -or $e.FullName -eq "LICENSE") {
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($e, (Join-Path $licensesDir "ONNXRUNTIME_LICENSE.txt"), $true)
    }
}
$zOrt.Dispose()

$dmlNupkg = Join-Path $dlCache "microsoft.ai.directml.1.15.4.nupkg"
if (-not (Test-Path $dmlNupkg)) {
    Write-Host "Downloading Microsoft.AI.DirectML 1.15.4..."
    Invoke-WebRequest -Uri "https://api.nuget.org/v3-flatcontainer/microsoft.ai.directml/1.15.4/microsoft.ai.directml.1.15.4.nupkg" -OutFile $dmlNupkg -UseBasicParsing
}
$zDml = [System.IO.Compression.ZipFile]::OpenRead($dmlNupkg)
foreach ($e in $zDml.Entries) {
    if ($e.FullName -eq "bin/x64-win/DirectML.dll") {
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($e, (Join-Path $bundleDeps "DirectML.dll"), $true)
    }
    elseif ($e.FullName -eq "LICENSE.txt") {
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($e, (Join-Path $licensesDir "DIRECTML_LICENSE.txt"), $true)
    }
}
$zDml.Dispose()

# 2. Download official Microsoft VC++ Redistributable x64 for offline bundling
$vcPath = Join-Path $bundleDeps "vc_redist.x64.exe"
if (-not (Test-Path $vcPath) -or ((Get-Item $vcPath).Length -lt 5000000)) {
    Write-Host "Downloading Microsoft Visual C++ Redistributable (x64)..."
    Invoke-WebRequest -Uri "https://aka.ms/vs/17/release/vc_redist.x64.exe" -OutFile $vcPath -UseBasicParsing
}

# 3. Sync third-party license files into licenses/
Copy-Item (Join-Path $root "models\LICENSE") (Join-Path $licensesDir "PP-OCRv6_LICENSE.txt") -Force
Copy-Item (Join-Path $root "models\MODEL_LICENSES.md") (Join-Path $licensesDir "MODEL_LICENSES.md") -Force
Copy-Item (Join-Path $root "dictionaries\README_sl_SI.txt") (Join-Path $licensesDir "SL_SI_DICTIONARY_README.txt") -Force
$figLic = Join-Path $root "ui\node_modules\@fontsource-variable\figtree\LICENSE"
if (Test-Path $figLic) {
    Copy-Item $figLic (Join-Path $licensesDir "FIGTREE_OFL_LICENSE.txt") -Force
}

# 4. Optional Medium OCR models (Apache-2.0) for the Medium installer edition
if ($IncludeMedium) {
    New-Item -ItemType Directory -Force -Path $mediumDeps | Out-Null
    $models = @(
        @{
            File = "PP-OCRv6_det_medium.onnx"
            Url = "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/det/PP-OCRv6_det_medium.onnx"
            Sha256 = "92078b7355007ccfffcd4c8cd441a3afd4538904d06881b29a155e1e679907c2"
            BenchAlias = (Join-Path $root "target\bench_gpu\models_medium\PP-OCRv6_det_small.onnx")
        },
        @{
            File = "PP-OCRv6_rec_medium.onnx"
            Url = "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/rec/PP-OCRv6_rec_medium.onnx"
            Sha256 = "eef444829dbbe18d7fea59a3f6eb75647518d2b3a9568d27c92e42940204894b"
            BenchAlias = (Join-Path $root "target\bench_gpu\models_medium\PP-OCRv6_rec_small.onnx")
        }
    )

    foreach ($m in $models) {
        $dst = Join-Path $mediumDeps $m.File
        if (-not (Test-Path $dst) -and (Test-Path $m.BenchAlias)) {
            Copy-Item $m.BenchAlias $dst -Force
        }
        if (-not (Test-Path $dst)) {
            Write-Host "Downloading $($m.File)..."
            Invoke-WebRequest -Uri $m.Url -OutFile $dst -UseBasicParsing
        }
        $actualHash = (Get-FileHash $dst -Algorithm SHA256).Hash.ToLower()
        if ($actualHash -ne $m.Sha256) {
            Remove-Item $dst -Force -ErrorAction SilentlyContinue
            throw "SHA-256 mismatch for $($m.File): expected $($m.Sha256), got $actualHash"
        }
    }
}

Write-Host "Staged offline bundle dependencies successfully:"
Get-ChildItem $bundleDeps | Select-Object Name, Length
if ($IncludeMedium -and (Test-Path $mediumDeps)) {
    Get-ChildItem $mediumDeps | Select-Object Name, Length
}
