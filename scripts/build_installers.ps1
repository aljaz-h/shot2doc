$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

try {
    # 1. Stage DirectML runtime DLLs + optional Medium models + licenses
    $global:LASTEXITCODE = 0
    & "$PSScriptRoot\stage_offline_bundle.ps1" -IncludeMedium
    if ($LASTEXITCODE -ne 0) { throw "Failed to stage offline bundle dependencies" }

    $editionNsh = Join-Path $root "src-tauri\nsis\edition.nsh"
    $tauriCmd = Join-Path $root "ui\node_modules\.bin\tauri.cmd"
    $nsisOutDir = Join-Path $root "target\release\bundle\nsis"
    $baseExe = Join-Path $nsisOutDir "Shot2Doc_0.3.0_x64-setup.exe"
    $smallExe = Join-Path $nsisOutDir "Shot2Doc_0.3.0_x64-small-setup.exe"
    $mediumExe = Join-Path $nsisOutDir "Shot2Doc_0.3.0_x64-medium-setup.exe"
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)

    # 2. Build Small Edition installer (contains PP-OCRv6 small only)
    Write-Host "`n=== Building Shot2Doc 0.3.0 (Small Edition) ==="
    [System.IO.File]::WriteAllText($editionNsh, "!define SHOT2DOC_EDITION `"Small`"`n", $utf8NoBom)
    & $tauriCmd build --bundles nsis
    if ($LASTEXITCODE -ne 0) { throw "Small installer build failed" }
    Copy-Item $baseExe $smallExe -Force

    # 3. Build Medium Edition installer (contains both PP-OCRv6 small and PP-OCRv6 medium)
    Write-Host "`n=== Building Shot2Doc 0.3.0 (Medium Edition) ==="
    [System.IO.File]::WriteAllText($editionNsh, "!define SHOT2DOC_EDITION `"Medium`"`n", $utf8NoBom)
    & $tauriCmd build --config src-tauri\tauri.medium.conf.json --bundles nsis
    if ($LASTEXITCODE -ne 0) { throw "Medium installer build failed" }
    Copy-Item $baseExe $mediumExe -Force

    # Restore default edition define to Small
    [System.IO.File]::WriteAllText($editionNsh, "!define SHOT2DOC_EDITION `"Small`"`n", $utf8NoBom)

    Write-Host "`nBuilt both offline installers:"
    Get-Item $smallExe, $mediumExe | Select-Object FullName, Length
}
finally {
    Pop-Location
}
