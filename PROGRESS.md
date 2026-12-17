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
- **Test results (`cargo test --workspace`: 29 passed, 0 failed):**
  - **10 real screenshots (`Infekcija_m3.docx`)**: `324` blocks, `9/9` seams matched (`overlap = 5..21`, `conf = 0.964..0.996`), `0` duplicates, `0` repeated lines (`>= 12` chars), `1` picture (`VOGRALIKOVA VERIGA`), `93` issues (`91` `unsure`, `2` `cut_off`), **`30.08 s`** total wall-clock time.
  - **Approved `182448` ground-truth CER**: `12/2307` (`0.520%`) against single-shot truncated text and `6/2313` (**`0.259%`**) on the joined slice where overlap completes `klinični znaki in`.
  - **Shuffled 10 (`m3_shuffled.json`)**: Auto-order recovered exact `[3, 1, 8, 6, 4, 9, 0, 5, 7, 2]` sequence with **100% identical** 324 joined blocks (`29.69 s`).
  - **Duplicate (`m3_dup.json`)**: Detected duplicate (`182448` x2 + `182451`), `0` repeated lines (`9.85 s`).
  - **Missing middle (`m3_gap.json`, omitting `182501`)**: `7/8` seams matched cleanly; ONLY `182458 -> 182505` flagged `PossibleGap` (`27.34 s`).
  - **20-image light-mode synthetic benchmark (`synthetic_20.docx`)**: `214` blocks, `0` duplicates, `17/19` seams matched (`2` seams flagged `PossibleGap` conservatively around dense diagram/split wraps), `37` highlights detected (`17 yellow`, `20 green`), `0` false repeats, **`30.83 s`** total wall-clock time.
  - **Real Microsoft Word verification**: Both `target\Infekcija_m3.docx` (`324` paras, `70` headings/titles, `248` bullets, `1` inline shape) and `target\synthetic_20.docx` (`214` paras, `10` headings/titles, `185` bullets, `3` inline shapes) opened cleanly with `OpenAndRepair=$false` and zero warnings.

## Decisions made
- Used `ort` (`=2.0.0-rc.15`, `load-dynamic`) with explicit DLL resolution (never falling back to `System32\onnxruntime.dll`).
- Converted `sl_SI` ISO-8859-2 bytes to UTF-8 in memory while keeping the original `dictionaries/sl_SI.*` files untouched on disk as separate replaceable files.
- When automatic crop is used, real text behind top/bottom bars is kept with `cut_off = true`; when the user supplies a manual crop, text outside it is left out.
- Used `docx-rs` (`0.4.22`) for pure-Rust `.docx` generation instead of Python `python-docx`.
- Required text similarity + digit agreement alongside perceptual `dhash_64` in `detect_duplicates` so light-mode white pages with distinct numbers never false-trigger as duplicates.

## Known problems
- `182501.png` has a heavily dimmed line (`ENANTEM`, pixel max ~26/255) behind the top status bar that DBNet misses at default contrast; when joined with `182458.png` in Milestone 3, the clear copy from `182458.png` supplies it.
- Real OCR typos like `all` (`ali`), `sluzničo.` (`sluznico.`), `staino` (`stalno`), `jetma` (`jetrna`), `DISROZICUA`, `efiorescenca` remain flagged as `Unsure` for user review in the Check screen (Milestone 4).
- On dense synthetic 20-image light-mode pages, occasional multi-word highlight boxes touch neighboring space widths in PP-OCRv6 (`beseda: mikroorganizemv`) and 2 seams near a bar chart split flagged `PossibleGap` (conservative flag rather than silent drop).
