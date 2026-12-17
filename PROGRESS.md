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
- **Test results:**
  - `cargo test --workspace`: **18 passed, 0 failed** at M2 close.
  - `182448.png` real CER against approved expected text (`2307` chars): **0.607%** (14 edits) unrestricted -> **0.433%** (10 edits) with restricted charset; 36/36 blocks (1 Title, 1 Subtitle, 8 Headings, 26 Bullets), zero chrome, both cut-off lines marked, `kontaminacija. kolonizacija` marked `unsure`, 0 false charset marks.
  - `182451.png`: `VOGRALIKOVA VERIGA` heading kept above `[picture]` diagram placeholder.
  - `182501.png`: `opazovanje` sub-bullets inferred properly; `182508.png` behind-bar text (`mokre roke po razkuževanju`) kept and marked `cut_off`; manual crop test omits outside text while preserving inside occlusions.

## Milestone 3 — Joining and Word Export (Done)
- Implemented conservative overlap seam joining (`join.rs`) with digit-difference protection (`extract_digits`), never auto-removing user-edited blocks, undoable seams (`toggle_join_seam_undo`), wrapped edge-block prefix/suffix joining, and `PossibleGap` detection.
- Implemented natural sort, duplicate screenshot detection (`order.rs` combining perceptual dHash + text/digit agreement), and overlap-graph ordering (exact Held-Karp DP for <=15 pages, greedy + 2-opt beyond).
- Implemented word-level highlight & emphasis color inspection (`highlight.rs`) sampling interior text bands and mapping to Word highlight colors, plus `docx-rs` Word export (`export_docx.rs`) with `sl-SI` language, real `Title`/`Subtitle`/`Heading1`/`Heading2`/`Heading3` styles, `•` or `→` bullet lists, word highlights, and cropped PNG pictures.
- **Test results:**
  - **10 real screenshots (`Infekcija_m3.docx`)**: `324` blocks, `9/9` seams matched (`overlap = 5..21`, `conf = 0.964..0.996`), `0` duplicates, `0` repeated lines (`>= 12` chars), `1` picture (`VOGRALIKOVA VERIGA`), `93` issues (`91` `unsure`, `2` `cut_off`), **`29.59 s`–`30.08 s`** total wall-clock time.
  - **Approved `182448` ground-truth CER**: `12/2307` (`0.520%`) against single-shot truncated text and `6/2313` (**`0.259%`**) on the joined slice where overlap completes `klinični znaki in`.
  - **Shuffled 10 (`m3_shuffled.json`)**: Auto-order recovered exact `[3, 1, 8, 6, 4, 9, 0, 5, 7, 2]` sequence with **100% identical** 324 joined blocks (`29.69 s`).
  - **Duplicate (`m3_dup.json`)**: Detected duplicate (`182448` x2 + `182451`), `0` repeated lines (`9.85 s`).
  - **Missing middle (`m3_gap.json`, omitting `182501`)**: `7/8` seams matched cleanly; ONLY `182458 -> 182505` flagged `PossibleGap` (`27.34 s`).
  - **20-image light-mode synthetic benchmark (`synthetic_20.docx`)**: `214` blocks, `0` duplicates, `17/19` seams matched (`2` seams flagged `PossibleGap` conservatively around dense diagram/split wraps), `37` highlights detected (`17 yellow`, `20 green`), `0` false repeats, **`30.83 s`** total wall-clock time.
  - **Real Microsoft Word verification**: Both `target\Infekcija_m3.docx` (`324` paras, `70` headings/titles, `248` bullets, `1` inline shape) and `target\synthetic_20.docx` (`214` paras, `10` headings/titles, `185` bullets, `3` inline shapes) opened cleanly with `OpenAndRepair=$false` and zero warnings.

## Milestone 4 — The Desktop App (Done)
- Built the Tauri 2 + React + TypeScript desktop app (`src-tauri/` and `ui/`) with bundled offline `Figtree` font (`@fontsource-variable/figtree`), bundled icons (`icons/`), exact `design/` Light & Dark themes (`Follow the Windows theme` ON by default, top-bar toggle switches it off), and full `en` + `sl` translations (`Follow Windows` / `Slovenščina` / `English`).
- Implemented complete backend workflow (`src-tauri/src/{state,commands,lib,main}.rs`): background OCR thread with progress events and `Stop` cancel flag, auto-reorder only when `!user_reordered` (plus Undo), interactive single-image / same-size crop updates preserving `edited_by_user` blocks, contextual `Split` / `Merge` / `Move` / `Delete` / `Adjust picture crop`, `"Keep everywhere in this document"` & `"Always accept this word"` custom dictionary persistence, atomic `autosave.json` crash recovery, undo/redo stacks, and offline Word export (`Save in: Documents` -> `Saved in Documents`).
- **Visual & Functional Verification (all 34 workspace tests pass: 30 in `shot2doc-core` + 4 in `shot2doc-app`):**
  - Rendered and visually inspected all 20 `1280x860` UI screens in headless Chrome CDP across Light & Dark themes and English & Slovenian (`Add` empty/progress/grid, `CropModal`, `Check` with `Unsure`/`Cut off`/`Possible gap`/`Check layout`, `PictureCropModal`, `Save` before/after, `Settings`, and 4 Slovenian views).
  - Caught and fixed during visual inspection: narrow thumbnail card clipping `"Remove"` / `"Odstrani"` (widened `.thumb-grid` min column width to `176px`), dark-mode anti-alias `[23, 23, 55]` halo false-triggering yellow highlight in `highlight.rs` (added dark-background luminance delta >= 60 check + unit test), and Slovenian localization of backend issue & duplicate banner reasons.
  - Verified programmatically on the rendered UI that NO suggestion is preselected when a card opens and pressing `Next problem →` without choosing leaves text unchanged, keeps the problem marked (`Open`), and keeps `95 of 95 problems left` unchanged.
  - Verified in backend integration tests that user edits, custom dictionary words, resolved issue memory, and `edited_by_user` blocks survive normal close, forced crash recovery (`autosave.json`), and re-crop, and that `ui/dist` contains zero external network URLs.

## Decisions made
- Used `ort` (`=2.0.0-rc.15`, `load-dynamic`) with explicit DLL resolution (never falling back to `System32\onnxruntime.dll`).
- Converted `sl_SI` ISO-8859-2 bytes to UTF-8 in memory while keeping the original `dictionaries/sl_SI.*` files untouched on disk as separate replaceable files.
- When automatic crop is used, real text behind top/bottom bars is kept with `cut_off = true`; when the user supplies a manual crop, text outside it is left out.
- Used `docx-rs` (`0.4.22`) for pure-Rust `.docx` generation instead of Python `python-docx`.
- Required text similarity + digit agreement alongside perceptual `dhash_64` in `detect_duplicates` so light-mode white pages with distinct numbers never false-trigger as duplicates.
- Used a custom structured-block paper editor synchronized with Tauri `AppState` (preserving `SourceRef`, inline word issue spans, contextual `Split`/`Merge`/`Move`/`Delete`, and atomic crash recovery) instead of TipTap's ProseMirror schema to avoid losing per-word OCR bounding coordinates during rich edits.
- Stored original screenshot previews via Tauri `get_image_preview` base64 PNG command cropped from disk so all thumbnails, zoom snippets, and diagram crops work 100% offline with strict CSP.

## Known problems / Untested in sandbox
- **Live WebView2 HWND test (`shot2doc-app.exe`)**: Launching `shot2doc-app.exe` directly from the automation sandbox shell failed at WebView2 attachment (`HRESULT 0x80070578 Invalid window handle`) because the sandbox shell runs inside an isolated virtual desktop (`exebox-...`) separate from the user's `Default` interactive desktop. Backend WebView2 initialization and live interactive window behavior need testing directly on the user's desktop in Milestone 5.
- `182501.png` has a heavily dimmed line (`ENANTEM`, pixel max ~26/255) behind the top status bar that DBNet misses at default contrast; when joined with `182458.png`, the clear copy from `182458.png` supplies it.
- Real OCR typos remain flagged as `Unsure` for user review in the Check screen.
