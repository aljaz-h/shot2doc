# Shot2Doc Progress Log

## Milestone 1 — OCR in Rust (Done)
- Extracted and SHA-256 verified `PP-OCRv6_det_small.onnx` and `PP-OCRv6_rec_small.onnx` from `rapidocr==3.10.1` into `models/` (with `LICENSE` and `MODEL_LICENSES.md`).
- Built pure-Rust DBNet post-processing (`det.rs`) + batch CTC decoder (`rec.rs`) over `ort =2.0.0-rc.15` (`load-dynamic`), with zero Tauri dependency in `crates/core`.
- Evaluated `oar-ocr` (`0.12.0`) and `glint-ocr`: chose direct `ort` + `load-dynamic` so per-character CTC probabilities and horizontal character spans (`CharSpan`) are available for word-level highlighting and spellcheck.
- Verified on `Pasted image 2026-12-17 182448.png`: `drugo.` read correctly (`0.996+`), 99.68% similarity to Python RapidOCR, 1.67–2.05 s/image across all 10 real screenshots.

## Milestone 2 — Clean and structured + FIX FIRST (Done)
- Downloaded Slovenian Hunspell dictionary (`sl_SI.aff`, `sl_SI.dic`, `README_sl_SI.txt` — GNU GPL/LGPL) into `dictionaries/`, wrapped behind `SpellChecker` trait (`spell.rs`) using `spellbook 0.4.2` with ISO-8859-2 -> UTF-8 loading.
- Implemented automatic page crop suggestion (`layout.rs`) using cross-image sticky band detection (`stitch-screenshots` idea adapted to >=70% agreement + column-wise status-bar tolerance) + per-image background scanning, dark-mode median luminance inversion, floating UI/nav occlusion detection, and diagram placeholder detection (`VOGRALIKOVA VERIGA`).
- Implemented manual crop precedence (`manual_crop` always wins over `suggested_crop`, `"Use for all screenshots"` applies only to matching `(width, height)`, single-image re-crop keeps user-edited blocks).
- Implemented restricted Slovenian character set decoding (`charset.rs`) keeping unrestricted alternatives and suppressing yellow marks when the restricted word is valid in `sl_SI`.
- Implemented structure rebuilding (`structure.rs`): baseline row clustering, cut-off detection (occlusion, crop edge, behind-bar text preserved unless manually cropped), bullet inference from indent & gutter dots, wrapped-line & hyphen joining, headings, and `. lowercase` issue marking without silent edits.

## Milestone 3 — Joining and Word Export (Done)
- Implemented conservative overlap seam joining (`join.rs`) with digit-difference protection (`extract_digits`), never auto-removing user-edited blocks, undoable seams (`toggle_join_seam_undo`), wrapped edge-block prefix/suffix joining, and `PossibleGap` detection.
- Implemented natural sort, duplicate screenshot detection (`order.rs` combining perceptual dHash + text/digit agreement), and overlap-graph ordering (exact Held-Karp DP for <=15 pages, greedy + 2-opt beyond).
- Implemented word-level highlight & emphasis color inspection (`highlight.rs`) and pure-Rust `docx-rs` Word export (`export_docx.rs`) with `sl-SI` defaults, styles, bullets, highlights, and original-pixel pictures.
- Verified shuffled ordering (`100%` identical blocks), duplicate detection (`1` duplicate, `0` repeats), missing middle (`PossibleGap` at omitted `182501` seam only), and 20-image light-mode synthetic benchmark (`30.83 s`, `0` duplicates, `17/19` seams matched, `2` conservative gap flags, `37` yellow/green highlights).

## Milestone 4 — The Desktop App (Done)
- Built Tauri 2 + React + TypeScript desktop app (`src-tauri/` and `ui/`) with bundled offline `Figtree` font, `icons/`, Light & Dark themes (`Follow the Windows theme` ON by default), and `sl`/`en` translations (`Follow Windows` / `Slovenščina` / `English`).
- Implemented background OCR with progress/cancel, manual/suggested ordering, interactive Add crop + Check picture crop modals, 3-column Check screen with NO suggestion preselected, contextual Split/Merge/Move/Delete, `"Keep everywhere in this document"` / `"Always accept this word"`, atomic `autosave.json` crash recovery, and Word save flow (`Save in:` -> `Saved in`).
- Visually inspected all 20 captured `1280x860` UI screens across Light/Dark & English/Slovenian, fixing card button clipping, dark-mode halo highlight false positives, and Slovenian banner localization.

## Milestone 5 — Pictures, DirectML Fallback & Offline Installer (Done)
- **Pictures (`VOGRALIKOVA VERIGA`)**: Extracted `word/media/rIdImage1.png` (`46,491` bytes, `[88, 537, 208x190]`) from `Infekcija.docx` and visually confirmed the entire diagram + all 5 labels (`Vir okužbe`, `Poti prenosa`, `Vstopno mesto`, `Količina in virulenca klic`, `Dispozicija organizma`) sit intact directly beneath the `VOGRALIKOVA VERIGA` heading with 0 duplicate fragments.
- **DirectML optional + CPU default/fallback**: Added `directml` feature to `ort` (`Cargo.toml`), `OcrConfig::use_directml` (defaults `false` = CPU), automatic graceful fallback to CPU in `engine.rs`, `--directml` flag on `shot2doc-cli export`, and unit test + CLI verification on `182448.png` (`2.61 s`).
- **Offline Windows Installer (`Shot2Doc_0.1.0_x64-setup.exe`, `342.84 MiB`)**:
  - Bundled `models/` (`PP-OCRv6_det_small.onnx`, `PP-OCRv6_rec_small.onnx`), `dictionaries/` (`sl_SI.aff`, `sl_SI.dic`), `Figtree` variable font, `onnxruntime.dll` + `onnxruntime_providers_shared.dll`, `redist/vc_redist.x64.exe` (installed silently via `src-tauri/nsis/hooks.nsh`), embedded Microsoft WebView2 Evergreen Offline Installer (`webviewInstallMode: { type: "offlineInstaller" }`), and `licenses/*` (7 files).
- **Installed-build & final verification (`cargo test --workspace`: 35 passed, 0 failed):**
  - Silently installed `Shot2Doc_0.1.0_x64-setup.exe` into `target\m5_installed_test\Shot2Doc` (`exit=0`); verified all bundled assets present.
  - Exported `target\deliverables\Infekcija.docx` from the **installed** `models/`, `dictionaries/`, and `onnxruntime.dll` (`ORT_DYLIB_PATH=""`, working dir `%TEMP%`) in **`29.05 s`**: `324` blocks, `9/9` seams matched, `0` duplicates, `0` lines lost/repeated, `1` picture, `93` issues (`91` `unsure`, `2` `cut_off`).
  - Verified **`target\deliverables\Infekcija.docx`** opens cleanly in real Microsoft Word COM (`OpenAndRepair=$false`, `324` paras, `70` headings/titles, `248` bullets, `1` inline shape).
  - **Approved `182448` accuracy**: Single-shot CER `12/2307` (`0.520%`), joined slice CER `6/2313` (**`0.259%`**); real textual errors marked (`all`, `sluzničo`, `kontaminacija.`), 1 punctuation comma typo missed (`simptomov,`), `4` false medical-word marks on `182448` (`~6.0` false marks/screenshot across all 10 screenshots).
  - **Zero-network check**: `Observed TCP connections = 0` via `Get-NetTCPConnection` during full OCR + Word export; `ort` telemetry disabled (`with_telemetry(false)`); zero external runtime URLs in `ui/dist` or `tauri.conf.json`.

## Decisions made
- Enabled `ort` `directml` feature with `use_directml: false` by default and automatic fallback to CPU whenever DirectML session creation fails (e.g., when paired with CPU-only `onnxruntime.dll` or unsupported GPU).
- Staged `onnxruntime.dll`, `onnxruntime_providers_shared.dll`, and `vc_redist.x64.exe` via `scripts/stage_offline_bundle.ps1` into gitignored `src-tauri/bundle_deps/` and installed `vc_redist.x64.exe /install /quiet /norestart` via NSIS postinstall hook (`src-tauri/nsis/hooks.nsh`).
- Embedded Microsoft's standalone WebView2 offline installer directly inside `Shot2Doc_0.1.0_x64-setup.exe` (`webviewInstallMode: { type: "offlineInstaller" }`).

## Known problems / Untested
- **Live GUI WebView2 window on clean / user desktop**: Launching `shot2doc-app.exe` inside the automation sandbox shell failed at WebView2 HWND creation (`0x80070578 Invalid window handle`) because the sandbox shell runs inside an isolated virtual desktop (`exebox-...`) separate from `Default`. Interactive GUI launch and clean air-gapped PC install without pre-installed WebView2 / VC++ 2015–2022 runtime remain for the user's test checklist.
- **DirectML GPU DLL**: `src-tauri/bundle_deps/onnxruntime.dll` bundles ONNX Runtime `1.32.0` CPU binaries (`onnxruntime-directml` GPU execution falls back cleanly to CPU when enabled unless a DirectML provider DLL is present).
- ~`6.0` false dictionary marks per screenshot remain on specialized medical terminology absent from LibreOffice's general `sl_SI` dictionary (resolvable via `"Always accept this word"` / `"Keep everywhere in this document"`).

## UI Polish Follow-Up (Done)
- Switched top-bar theme toggle and Settings buttons to accessible icon-only controls (`TopBar.tsx`, `app.css`).
- Added custom Light/Dark themed scrollbars (`scrollbar-color`, `scrollbar-width`, and `@supports not (scrollbar-color: auto)` WebKit fallbacks) across all panels and dialogs (`ui/index.html`, `tokens.css`).
- Focused CheckView's top pixel snippet around the flagged word using `OcrLine.char_spans` (`issueFocus.ts`), framed the exact crop region on the bottom `"Where it came from"` context band, and added click-to-enlarge native `<dialog>` lightbox views for full line width and full screenshot (`ImageLightboxDialog.tsx`).
- Added `"Saved!"` checkmark button animation and confirmation banner (`SaveView.tsx`, `app.css`) with localized `en`/`sl` strings (`i18n.ts`).
- Verified visually via Chrome CDP across Light/Dark & `en`/`sl`, verified `cargo test --workspace` (`35 passed; 0 failed`), and rebuilt `target\release\bundle\nsis\Shot2Doc_0.1.0_x64-setup.exe` (`342.65 MiB`).

## v0.2.0 — Installer Version Label, Finish-Page Launch Fix & Pre-Install System Check (Done)
- Added app version pill badge and version string inside Settings (`SettingsModal.tsx`, `api.ts`, `i18n.ts`).
- Added `LaunchShot2Doc` (`NSIS_HOOK_PREFINISHPAGE` in `src-tauri/nsis/hooks.nsh`) falling back to `Exec` if `nsis_tauri_utils::RunAsUser` silently fails when Windows Secondary Logon (`seclogon`) is disabled.
- Added pre-install **System Check** wizard page (`src-tauri/nsis/system-check.nsh` wired into `src-tauri/nsis/installer.nsi` + `tauri.conf.json`): checks 64-bit Windows 10/11, CPU model/threads/AVX2, RAM, free disk space (`>= 600 MB`), and WebView2 presence before copying files, displaying an estimated speed tier (`Fast` / `Good` / `Slow`) and blocking only hard incompatibilities.
- Bumped version to `0.2.0` (`Cargo.toml`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `ui/package.json`, `ui/src/api.ts`), verified `cargo test --workspace` (`35 passed; 0 failed`), built `target\release\bundle\nsis\Shot2Doc_0.2.0_x64-setup.exe` (`342.66 MiB`), and verified silent install (`InstallExitCode=0`).
- **Crash, Error & Diagnostics System (`src-tauri/src/diagnostics.rs`, `ErrorBoundary.tsx`, `ErrorReportModal.tsx`):**
  - Added Rust panic hook (`logs/last-crash.txt` + rotating `logs/shot2doc.log`) and privacy-safe `collect_diagnostic_report` (zero user text/paths), fixed the `Failed` OCR retry loop (`next_pending_ocr_index`), and wrapped OCR execution in `catch_unwind` to log + surface errors instead of dropping them.
  - Added React `ErrorBoundary`, global `error`/`unhandledrejection` + backend crash/error modal with **Copy error details** and **Open logs folder**, Save error copy button, and Settings **Troubleshooting & logs** actions.
  - Verified `cargo test --workspace` (**37 passed, 0 failed**) and rebuilt `target\release\bundle\nsis\Shot2Doc_0.2.0_x64-setup.exe` (`342.69 MiB`).

## v0.3.0 — DirectML GPU + CPU Fallback & Dual Small / Medium Installers (Done)
- Bundled `Microsoft.ML.OnnxRuntime.DirectML` `1.24.4` + `Microsoft.AI.DirectML` `1.15.4` (`licenses/DIRECTML_LICENSE.txt`, updated `licenses/THIRD_PARTY_LICENSES.md`) via `scripts/stage_offline_bundle.ps1`.
- Enabled DirectML auto-detection by default (`use_directml: true` in `AppSettings::default()`, automatic silent fallback to CPU on systems without a compatible DirectX 12 GPU), added `OcrModelVariant` (`Small` | `Medium`) + active execution provider tracking (`engine.rs`, `ocr/mod.rs`, CLI `--model`), and exposed **Small (recommended)** / **Medium (GPU)** + engine readout inside `SettingsModal.tsx`.
- Built dual offline NSIS installers via `scripts/build_installers.ps1` with Welcome/System-Check edition labels (`edition.nsh`, `installer.nsi`) and DirectX 12 GPU adapter detection (`system-check.nsh`):
  - `target\release\bundle\nsis\Shot2Doc_0.3.0_x64-small-setup.exe` (`350.08 MiB`) — bundles `PP-OCRv6 small` only.
  - `target\release\bundle\nsis\Shot2Doc_0.3.0_x64-medium-setup.exe` (`447.64 MiB`) — bundles both `PP-OCRv6 small` and `PP-OCRv6 medium`.
- Verified `cargo test --workspace` (**38 passed, 0 failed**), silent installs of both installers (`ExitCode=0`), and live DirectML GPU execution (`Loaded Small OCR model (DirectML GPU)` in `1.77 s` and `Loaded Medium OCR model (DirectML GPU)` in `2.02 s` on `182448.png`).
