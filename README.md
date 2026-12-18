<div align="center">
  <img src="icons/shot2doc-icon.svg" alt="Shot2Doc icon" width="72" />
  <h1>Shot2Doc</h1>
  <p><strong>Turn overlapping phone screenshots into one clean, editable Word file — 100% offline.</strong></p>
  <p>
    <a href="https://github.com/aljaz-h/shot2doc/releases/latest"><strong>Download for Windows (x64 Installer)</strong></a>
  </p>
</div>

## What it is

**Shot2Doc** is an offline Windows desktop app (built with Rust, Tauri 2, and React) designed to turn phone screenshots of notes or documents — including Slovenian text (`č`, `š`, `ž`) in dark or light mode — into a single structured `.docx` document without sending anything to the cloud.

## What it does

- **Cleans phone UI automatically** — suggests a page crop that removes status bars, headers, and floating buttons, with full manual crop adjustment at any time.
- **Sorts and deduplicates** — detects duplicate captures and puts shuffled screenshots in reading order using overlapping text.
- **Keeps structure & visuals** — rebuilds titles, headings, bullet lists, wrapped paragraphs, text highlights, and cropped diagrams from original screenshot pixels.
- **Focused verification workspace** — lets you review spelling, cut-off edges, and possible page gaps one by one alongside a word-focused pixel zoom and click-to-enlarge screenshot viewer.
- **Light & Dark themes, EN & SL** — adapts to Windows or switches cleanly between Light/Dark mode and English/Slovenian.
- **Zero-internet installer** — bundles OCR models, the Slovenian Hunspell dictionary, Figtree font, ONNX Runtime, Visual C++ runtime, and Microsoft's offline WebView2 runtime.

## Screenshots

| Add screenshots (Light) | Check & fix problems (Dark) | Save as Word (Dark) |
| :---: | :---: | :---: |
| ![Add screenshots view](docs/screenshots/add-light.png) | ![Check and review view](docs/screenshots/check-dark.png) | ![Save as Word view](docs/screenshots/save-dark.png) |

## How it works

1. **Clean & crop:** Repeated top/bottom phone chrome and floating controls are separated from document content and diagrams, respecting manual user crops.
2. **Offline OCR in Rust:** Text detection (`PP-OCRv6_det_small.onnx`) and recognition (`PP-OCRv6_rec_small.onnx`) run locally on CPU (with optional DirectML fallback) via ONNX Runtime (`ort`), recording per-character coordinates and scores.
3. **Join & spellcheck:** Adjacent pages are stitched across overlapping lines without dropping digit changes or user edits, then checked against the offline Slovenian dictionary (`sl_SI`).
4. **Word export:** Exports native Word headings, list styles, yellow/green highlights, and deduplicated diagram images directly to a `.docx` file.

## Download

Grab the standalone installer (`Shot2Doc_<version>_x64-setup.exe`) from [**GitHub Releases**](https://github.com/aljaz-h/shot2doc/releases/latest) and run it — no internet connection required after downloading.

## Build from source

Prerequisites: Rust toolchain, Node.js, Windows SDK / WebView2, and ONNX Runtime / VC++ redistributable staged into `src-tauri/bundle_deps/` via [`scripts/stage_offline_bundle.ps1`](scripts/stage_offline_bundle.ps1).

```powershell
# Frontend bundle
npm --prefix ui install
npm --prefix ui run build

# Run workspace tests
cargo test --workspace

# Build offline Windows NSIS installer
./ui/node_modules/.bin/tauri.cmd build --bundles nsis
```

## License

Licensed under the **Apache License 2.0** (see [`licenses/SHOT2DOC_LICENSE.txt`](licenses/SHOT2DOC_LICENSE.txt)). Third-party notices for bundled models, dictionary, font, and runtimes are in [`licenses/`](licenses/).
