# Shot2Doc Progress Log

## Milestone 1 — OCR in Rust (Done)
- Extracted and SHA-256 verified `PP-OCRv6_det_small.onnx` and `PP-OCRv6_rec_small.onnx` from `rapidocr==3.10.1` into `models/` (with `LICENSE` and `MODEL_LICENSES.md`).
- Built pure-Rust DBNet post-processing (`det.rs`) + batch CTC decoder (`rec.rs`) over `ort =2.0.0-rc.15` (`load-dynamic`), with zero Tauri dependency in `crates/core`.
- Evaluated `oar-ocr` (`0.12.0`) and `glint-ocr`: chose direct `ort` + `load-dynamic` so per-character CTC probabilities and horizontal character spans (`CharSpan`) are available for word-level highlighting and spellcheck.
- Verified on `Pasted image 2026-12-17 182448.png`: `drugo.` read correctly (`0.996+`), 99.68% similarity to Python RapidOCR, 1.67–2.05 s/image across all 10 real screenshots.

## Milestone 2 — Clean and structured + FIX FIRST (Done)
- Downloaded Slovenian Hunspell dictionary (`sl_SI.aff`, `sl_SI.dic`, `README_sl_SI.txt` — GNU GPL/LGPL) into `dictionaries/`, wrapped behind `SpellChecker` trait (`spell.rs`) using `spellbook 0.4.2` with ISO-8859-2 -> UTF-8 loading.
- Implemented automatic page crop suggestion (`layout.rs`) using cross-image sticky band detection (`stitch-screenshots` idea adapted to >=70% agreement) + per-image background scanning, dark-mode median luminance inversion, floating UI/nav occlusion detection, and diagram placeholder detection (`VOGRALIKOVA VERIGA`).
- Implemented manual crop precedence (`manual_crop` always wins over `suggested_crop`, `"Use for all screenshots"` applies only to matching `(width, height)`, single-image re-crop keeps user-edited blocks).
- Implemented restricted Slovenian character set decoding (`charset.rs`) keeping unrestricted alternatives and suppressing yellow marks when the restricted word is valid in `sl_SI`.
- Implemented structure rebuilding (`structure.rs`): baseline row clustering, cut-off detection (occlusion, crop edge, behind-bar text preserved unless manually cropped), bullet inference from indent & gutter dots, wrapped-line & hyphen joining, headings, and `. lowercase` issue marking without silent edits.
- **Test results:**
  - `cargo test --workspace`: **18 passed, 0 failed**.
  - `182448.png` real CER against approved expected text (`2307` chars): **0.607%** (14 edits) unrestricted -> **0.433%** (10 edits) with restricted charset; 36/36 blocks (1 Title, 1 Subtitle, 8 Headings, 26 Bullets), zero chrome, both cut-off lines marked, `kontaminacija. kolonizacija` marked `unsure`, 0 false charset marks.
  - `182451.png`: `VOGRALIKOVA VERIGA` heading kept above `[picture]` diagram placeholder.
  - `182501.png`: `opazovanje` sub-bullets inferred properly; `182508.png` behind-bar text (`mokre roke po razkuževanju`) kept and marked `cut_off`; manual crop test omits outside text while preserving inside occlusions.

## Decisions made
- Used `ort` (`=2.0.0-rc.15`, `load-dynamic`) with explicit DLL resolution (never falling back to `System32\onnxruntime.dll`).
- Converted `sl_SI` ISO-8859-2 bytes to UTF-8 in memory while keeping the original `dictionaries/sl_SI.*` files untouched on disk as separate replaceable files.
- When automatic crop is used, real text behind top/bottom bars is kept with `cut_off = true`; when the user supplies a manual crop, text outside it is left out.

## Known problems
- `182501.png` has a heavily dimmed line (`ENANTEM`, pixel max ~26/255) behind the top status bar that DBNet misses at default contrast; when joined with `182458.png` in Milestone 3, the clear copy from `182458.png` supplies it.
- Real OCR typos like `all` (`ali`), `sluzničo.` (`sluznico.`), `staino` (`stalno`), `jetma` (`jetrna`), `DISROZICUA`, `efiorescenca` remain for Milestone 3 spellcheck flagging and overlap resolution.
