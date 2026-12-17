# Shot2Doc: build plan

**Shot2Doc** is a Windows desktop app that turns a set of about 20 phone screenshots of a document into one clean, editable Word file. It runs fully offline.

## 1. Goal and scope

**The user's job:** drop in screenshots, check the marked problems in a preview, export a `.docx`.

**Typical input:** phone screenshots of Google Docs, in Slovenian, often in dark mode, with the phone and app interface visible around the page. Some may be screenshots of screenshots, with two status bars. PNG, JPEG and WebP.

**Target PC:** Windows, 32 GB RAM, RTX 2070 Super (8 GB). The app must also work on CPU only.

**In version 1**

- Import, ordering, OCR, joining into one document
- Headings, bullets, paragraphs, highlighted words, cropped pictures
- Preview editor with issue marks
- Light and dark themes, in Slovenian and English
- Word export and a Windows installer

**Not in version 1**

- Language models or any automatic rewriting of text
- Handwriting, and angled camera photos of paper
- Rebuilding tables as Word tables (a table is kept as a cropped picture and marked)
- Cloud services, accounts, telemetry

## 2. Rules that must always hold

1. **Never invent or silently change text.** Spelling suggestions are only suggestions.
2. **Never drop content silently.** If something is removed or uncertain, the user can see it and restore it.
3. **Every block remembers its source:** which screenshot and which rectangle.
4. **Pictures are cropped from the screenshot,** never redrawn or generated.
5. **No network access at runtime.** Models and the dictionary ship with the app.
6. **Original image files are never modified.**

## 3. Technology

| Part | Choice | Notes |
|---|---|---|
| App shell | Tauri 2 | Rust backend, web interface |
| Interface | React, TypeScript, Vite | TipTap (ProseMirror) for the editor |
| OCR | PP-OCRv6 small, detection and recognition, ONNX | See section 4 |
| Inference | ONNX Runtime through the `ort` crate | CPU first, DirectML as an option with CPU fallback |
| Image work | `image` and `imageproc` crates | Avoid an OpenCV dependency |
| Spell check | Slovenian Hunspell dictionary (`sl_SI`) with the `spellbook` crate | `spellbook` calls itself alpha, so wrap it behind a trait |
| Word export | `docx-rs`, or `rdocx` if it fits better | Choose after a short spike, section 5.9 |

Before writing the OCR code from scratch, evaluate the `oar-ocr` crate, which runs PaddleOCR-style pipelines in Rust and has a DirectML feature. Use it only if it loads these exact PP-OCRv6 files and matches the reference output in section 4. Pin all versions, and check current documentation instead of relying on memory.

**Licences:** RapidOCR is Apache-2.0 and includes a `MODEL_LICENSES.md`, so keep both notices. The Slovenian dictionary is GPL/LGPL: ship it as a separate, replaceable file with its licence text.

## 4. OCR model facts

Source: the Python wheel `rapidocr` 3.10.1 from PyPI, which contains the model files in `rapidocr/models/`.

| File | Size | SHA-256 |
|---|---|---|
| `PP-OCRv6_det_small.onnx` | 9.9 MB | `090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f` |
| `PP-OCRv6_rec_small.onnx` | 21.2 MB | `6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884` |

**Detection**

- Input `x`: `[N, 3, H, W]`, normalised as `(value / 255 - 0.5) / 0.5`
- RapidOCR settings: shortest side at least 736, threshold 0.3, box threshold 0.5, unclip ratio 1.6, dilation on
- RapidOCR also limits the longest side to 2000 px, which shrinks tall screenshots. Test higher limits or overlapping tiles and keep whichever is more accurate.

**Recognition**

- Input `x`: `[N, 3, 48, W]`, with the same normalisation. Pad the width within a batch.
- Output: `[N, T, 18710]`, decoded with CTC
- The character list is in the ONNX metadata under `character`, one per line. Follow RapidOCR's decoder for the CTC blank and the added space class.
- The list includes č, š, ž, Č, Š, Ž and →
- **Restricted character decode set (setting, on by default):** When decoding, allow only Slovenian and basic Latin letters, `ć`, `đ`, digits, punctuation, common symbols and arrows (`→`, etc.). This is not autocorrect: if the unrestricted argmax reading differs, keep it as an alternative and mark the word when the choice is close.

**Angle classifier: do not use it.** Screenshots are upright. In testing, it caused the word `drugo.` to be flipped and read as `dpruugo.`. Turning it off fixed this.

### What testing on a real screenshot showed

Tested with RapidOCR in Python on one 1184 x 2576 dark-mode Slovenian screenshot. Nearly all lines were correct, in about 6 seconds on a 2-core CPU with no GPU.

| On the page | Read as | What it means |
|---|---|---|
| `flora` | `fiora` (line score 0.98) | Confidence alone misses errors, so a dictionary is needed |
| `temperatura` | `températura` | Flag accented letters that Slovenian text rarely uses |
| `pridejo` | `pridejò` | Same |
| `koži` | `kożi` without inversion | Invert dark mode before OCR |
| `ali` | `all` in some runs | The dictionary should flag it |
| `gostitelja.` (bottom half hidden) | `aostitelia.` (line score 0.97) | Cut-off text can score high, so detect it by position |

Use RapidOCR in Python as a **reference only**, to check the Rust output. Do not ship Python.

## 5. Processing pipeline

### 5.1 Import and order

- Drag and drop, file picker, folder, and Ctrl+V
- First order: natural sort on file name, then modified time
- After OCR: suggest a better order from overlapping text. Show it as a suggestion, and let the user drag thumbnails.
- Detect exact and near-duplicate images and offer to skip them

### 5.2 Find the page and remove the interface

- Find the document page area from page borders, background changes and text layout
- Compare screenshots in the set: elements that stay in the same screen position across most of them are interface, such as the clock, battery, toolbar, tab bar and floating pencil button
- With only one screenshot, use layout rules and a lower confidence
- Save covered areas as **occlusion rectangles**, for 5.6
- Page breaks inside a screenshot (a thin line or gap between pages) are not content

**Crop on the Add screen**
- The app suggests a crop that removes the phone interface. The user can adjust it by dragging, or reset it.
- **Use for all screenshots** applies the crop to images of the same size; images of other sizes keep their own suggestion.
- The user's manual crop always wins over the automatic suggestion.
- Original files never change. The crop is saved in the project and can be changed later.
- Changing a crop reads only that screenshot again and keeps the user's text edits.
- Text cut by the crop edge is marked as cut off. Floating buttons inside the crop are still detected.

### 5.3 Prepare the image

- Detect dark mode from the median brightness of the page area, and use an inverted copy for OCR
- Keep the original for picture crops and colour analysis
- No deskewing or shadow removal

### 5.4 Read the text

- Detect lines, recognise them in batches, and keep text, box, line score and per-character scores
- Process screenshots in the background with progress and cancel. One failed image must not stop the rest.

### 5.5 Rebuild the structure

- **Lines:** sort by position. Join fragments on the same baseline, including a → detected separately from its text.
- **Bullets:** leading →, •, -, – or similar, and the indent level. A missed arrow is inferred from indent if neighbouring lines have one.
- **Wrapped lines:** join a line to the previous one when it aligns with the text indent, has no bullet, and has normal line spacing. Handle end-of-line hyphens.
- **Headings:** use relative text height, bold weight, capitals, colour, centring and the space above. Set levels by grouping styles across the whole set, not per image.
- **Highlighted words:** see section 6

### 5.6 Find cut-off text

Mark a line as cut off when:

- its box touches or runs under an occlusion rectangle
- it touches the edge of the visible page area
- its height is clearly smaller than similar lines, which suggests it is half hidden

### 5.7 Join the screenshots

- Match the end of one screenshot to the start of the next with fuzzy line alignment, tolerant of OCR mistakes
- Require several matching lines, or one long distinctive line, before merging. Short repeated lines and headings are not enough.
- For each overlapping line, keep the best copy: complete beats cut off, then higher confidence and fewer unknown words
- Keep the rejected copies as alternatives in the issue panel
- If no overlap is found, add a **possible gap** mark. Do not guess.
- **Joining rules:**
  - Two lines with different digits never count as the same line.
  - Never remove repeated lines automatically where the user has edited the text.
  - Every join can be undone.

### 5.8 Pictures

- Look for regions in the page area that are not covered by text boxes and have enough visual detail
- Text inside a picture stays in the picture and is not repeated in the document
- Crop from the original pixels, and place the picture between the right paragraphs
- Remove duplicates across overlaps. If a picture is split across two screenshots, stitch it only when the overlap matches exactly; otherwise keep both parts and mark them.
- The user can adjust a crop, delete it, or draw a new one on the source screenshot

### 5.9 Word export

- Real Word styles: Title, Heading 1 to 3, Normal, and real Word lists
- Default bullet is •, with a setting to keep →
- Pictures embedded and scaled to the page width, with the aspect ratio kept
- Language set to Slovenian (`sl-SI`), A4 page
- No issue marks in the export. If any are unresolved, show the count and let the user go back or export anyway.
- First do a small spike: create a file with headings, nested bullets, highlighting and a picture using the chosen crate, then open it in Word

## 6. Colours and highlighting

The default is **clean black text**. Text colours from the screenshot are dropped, because whole headings and paragraphs are coloured in the source and that is not emphasis.

**Kept:**

- Words with a **background highlight**, exported as Word highlighting
- Words whose **text colour differs from the rest of their own line**, kept in bold by default and marked so the user can choose

**How to detect a highlight:** within each line box, compare the local background with the page background on the original image. Map the area to words using the character positions, then pick the nearest Word highlight colour. Dark mode can shift colours, so let the user change them.

A setting, **Keep original text colours**, is off by default. When on, adjust colours that would be unreadable on white.

## 7. Preview and editor

This is the **Check** step. Section 13 covers the look and wording.

**Layout:** screenshot thumbnails on the left, the editable document in the centre, and the source screenshot on the right. Clicking text in the document highlights its box on the screenshot, and the reverse.

| Mark | Meaning | Triggers |
|---|---|---|
| Yellow | Unsure | Low score, word not in the dictionary, unusual accents, OCR copies disagree |
| Red | Cut off | Section 5.6 |
| Blue | Possible gap or uncertain join | No overlap, or a weak match |
| Grey | Check layout | Uncertain heading, picture, table or highlight |

Each mark also has an icon and a text label, so it does not depend on colour.

**For each issue:** the zoomed source crop, a short reason, suggestions, and Accept, Fix and Ignore. **Add to dictionary** and **Ignore everywhere** are offered for words.

**Keyboard:** next and previous issue, accept, undo, redo.

**Editing:** text, heading level, bullet and indent, bold, highlight, merge and split paragraphs, move and delete blocks, picture crop.

**Too many marks make the feature useless.** Do not flag numbers, abbreviations or single symbols by default, and group repeated unknown words into one issue. Tune thresholds on real screenshots.

**Projects:** autosave locally, reopen after a crash, and keep user edits when another screenshot is added or one image is processed again.

## 8. Data model

Names can change, but the information must be kept.

```text
Project   { id, name, settings, images[], blocks[], issues[] }
Image     { id, path, order, size, page_rect, occlusions[], dark_mode, status }
Line      { id, image_id, box, text, score, char_scores[], cut_off }
Block     { id, kind: title|heading|paragraph|bullet|picture, level,
            runs[], source_refs[], alternatives[], edited_by_user }
Run       { text, bold, italic, highlight, color }
SourceRef { image_id, box }
Issue     { id, block_id, range, kind, reason, suggestions[], state }
```

Keep the pipeline in a Rust library with no Tauri dependency, plus a small command-line tool that turns a folder into JSON and a `.docx`. This makes testing possible without the interface.

```text
crates/core     pipeline, data model, export
crates/cli      command-line runner for tests
src-tauri       Tauri commands, background jobs, storage
ui              React interface
fixtures        test images and expected text
models          ONNX files and licences
dictionaries    sl_SI files and licence
```

## 9. Build order

Finish and test each milestone before starting the next.

### Milestone 1: OCR in Rust
Load the models, read one screenshot and output JSON.
**Done when:** on the sample screenshot, the output matches RapidOCR (angle classifier off, inverted image) apart from minor differences that are explained, and `drugo.` is read correctly.

### Milestone 2: Clean and structured
Page crop (including manual crop in core and CLI), interface removal, dark mode, bullets, wrapped lines, headings, cut-off detection, restricted character decoding, and diagram area placeholder detection.
**Done when:** the sample gives a title, subtitle, 8 section headings and their bullets, with no clock, battery or `Zavihek 1`. The line hidden by the pencil button and the half-hidden last line are marked as cut off. Diagram areas are suppressed from text and left as picture placeholders.

### Milestone 3: Join and export
Ordering, overlap merging, gap marks, highlighting and Word export through the command-line tool.
**Done when:** a set of about 20 overlapping screenshots gives one `.docx` with no repeated or missing lines, and removing a middle screenshot produces a gap mark.

### Milestone 4: The app
The Add (including manual crop UI after design approval), Check and Save steps, progress, the three-pane preview, issue marks, editing, autosave, export, both themes and both languages.
**Done when:** a user can go from 20 images to a corrected Word file without the command line, edits survive a restart, the design rules in section 13 are met, and someone who is not good with computers can finish the job without help.

### Milestone 5: Pictures and release
Picture detection and crop editing, DirectML option, installer, third-party licence page.
**Done when:** pictures land in the right place without duplicates, and the installer works on a clean Windows PC with no internet connection.

## 10. Testing

- **Real fixtures:** the user's own screenshots with hand-checked text. Keep them out of any public repository.
- **Synthetic fixtures:** render known Slovenian documents as phone-style screenshots with controlled overlaps, dark mode, buttons, highlights and pictures. The correct answer is then known exactly.
- **Measure and report:** character error rate, missing lines, repeated lines, heading and bullet accuracy, real errors that were marked, and false marks per page.
- **Starting targets on clean screenshots:** character error rate under 1%, and zero lines lost or repeated without a mark. Adjust the first one after measuring. Never relax the second.
- **Edge cases:** one image, wrong order, duplicates, no overlap, mixed light and dark mode, repeated headings, a corrupted file, file paths with č, š and ž, a cancelled job.
- **Export:** open in Microsoft Word and confirm there is no repair warning.

## 11. Main risks

| Risk | Response |
|---|---|
| Wrong joins delete real text | Strict matching, visible joins, rejected copies kept |
| Interface removal cuts real content | Compare across screenshots, adjustable crop, always show the original |
| Too many yellow marks | Group repeats, personal dictionary, tune on real data |
| Dictionary misses medical words | Add to dictionary, and never autocorrect |
| DirectML problems | CPU is the default and the fallback |
| Pictures missed or wrongly cropped | Grey marks and manual crop tools |

## 12. Later ideas

- An optional local vision model (such as PaddleOCR-VL through llama.cpp) to rebuild tables, or as a second opinion that only adds marks
- Tables as real Word tables
- PDF input
- Other languages

## 13. Name and design

The app is called **Shot2Doc**. It should be minimal and easy for people who are not good with computers.

### Colours

| Use | Light | Dark |
|---|---|---|
| Background | `#F7F7F5` | `#161817` |
| Panels | `#FFFFFF` | `#202322` |
| Text | `#1C1F1E` | `#ECEEED` |
| Secondary text | `#5C6361` | `#A3ABA8` |
| Main button | `#0F766E` with `#FFFFFF` text | `#2DD4BF` with `#161817` text |
| Yellow mark: unsure | `#FFE89A` | `#5C4A00` |
| Red mark: cut off | `#FFD0CC` | `#6B2320` |
| Blue mark: possible gap | `#CFE3FF` | `#1E3F6B` |
| Grey mark: check layout | `#E1E4E2` | `#3A403E` |

- Follow the Windows theme by default, with a simple switch.
- The document preview is white paper in both themes, and marks on it always use the light colours. The dark mark colours are for the problem list and panels.
- Teal is only for the main button, links and the current selection.
- Check text contrast against WCAG AA in both themes.

### Screens

Three steps, always visible at the top:

| Step | What the user does | Main button |
|---|---|---|
| Add | Drops in screenshots and checks their order | Add screenshots, then Continue |
| Check | Goes through the marked problems | Next problem, then Continue |
| Save | Reviews any problems left and exports | Save as Word |

- Only one main button is shown at a time.
- The empty first screen is one large drop area with one sentence of help.
- On narrow windows, the Check step shows the document and the source screenshot, with the thumbnails collapsed.

### Wording and ease of use

- Plain words only. Never show OCR, confidence, model or DirectML outside an Advanced settings page.
- Every icon has a text label. Body text is at least 16 px, and buttons are at least 44 px high.
- Show progress as "5 of 12 problems left".
- Explain each problem in one short sentence, such as "The end of this line is hidden behind a button."
- Undo is always visible. Ask before deleting anything that cannot be undone.
- Errors say what happened and what to do next.
- The interface is in Slovenian and English and follows the Windows language, with a setting to change it.
