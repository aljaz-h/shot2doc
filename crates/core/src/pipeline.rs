use std::path::Path;

use image::RgbImage;
use serde::{Deserialize, Serialize};

use crate::{
    layout::{
        apply_crop_to_same_size, detect_dark_mode, detect_diagrams, detect_occlusions,
        effective_crop, suggest_page_crops,
    },
    model::{Block, ImageEntry, ImageStatus, Issue, Rect},
    ocr::{OcrEngine, OcrError},
    spell::SpellChecker,
    structure::{StructuredPage, merge_reparsed_blocks_preserving_edits, structure_page},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedImageOutput {
    pub entry: ImageEntry,
    pub diagram_rects: Vec<Rect>,
    pub ocr_ms: f64,
    pub page: StructuredPageSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructuredPageSnapshot {
    pub image_id: String,
    pub line_count: usize,
    pub lines: Vec<crate::model::Line>,
    pub blocks: Vec<Block>,
    pub issues: Vec<Issue>,
}

impl From<StructuredPage> for StructuredPageSnapshot {
    fn from(p: StructuredPage) -> Self {
        Self {
            image_id: p.image_id,
            line_count: p.lines.len(),
            lines: p.lines,
            blocks: p.blocks,
            issues: p.issues,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedSetOutput {
    pub images: Vec<ImageEntry>,
    pub pages: Vec<ParsedImageOutput>,
    pub blocks: Vec<Block>,
    pub issues: Vec<Issue>,
}

/// Processes one or more image files through Milestone 2:
/// automatic crop suggestion (overridden by optional `manual_crop`), dark-mode detection,
/// interface/occlusion removal, diagram detection, OCR, and per-page structure rebuilding.
pub fn parse_image_files(
    engine: &OcrEngine,
    paths: &[&Path],
    manual_crop: Option<Rect>,
    spell: Option<&dyn SpellChecker>,
) -> Result<ParsedSetOutput, OcrError> {
    let mut loaded: Vec<(String, String, RgbImage)> = Vec::with_capacity(paths.len());
    for p in paths {
        let dyn_img = image::open(p)
            .map_err(|e| OcrError::Image(format!("{}: {e}", p.display())))?;
        let rgb = dyn_img.to_rgb8();
        let id = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("image")
            .to_string();
        loaded.push((id, p.display().to_string(), rgb));
    }

    let img_refs: Vec<&RgbImage> = loaded.iter().map(|(_, _, im)| im).collect();
    let suggested_crops = suggest_page_crops(&img_refs);

    let mut entries: Vec<ImageEntry> = loaded
        .iter()
        .enumerate()
        .map(|(idx, (id, path_str, im))| ImageEntry {
            id: id.clone(),
            path: path_str.clone(),
            order: idx,
            width: im.width(),
            height: im.height(),
            suggested_crop: Some(suggested_crops[idx]),
            manual_crop: None,
            page_rect: Some(suggested_crops[idx]),
            occlusions: Vec::new(),
            dark_mode: false,
            status: ImageStatus::Ready,
        })
        .collect();

    if let Some(crop) = manual_crop {
        if !entries.is_empty() {
            apply_crop_to_same_size(&mut entries, 0, crop);
        }
    }

    let active_crops: Vec<Rect> = entries.iter().map(effective_crop).collect();
    let occlusions = detect_occlusions(&img_refs, &active_crops);

    let mut pages = Vec::with_capacity(loaded.len());
    let mut all_blocks = Vec::new();
    let mut all_issues = Vec::new();

    for (idx, (_, _, im)) in loaded.iter().enumerate() {
        let crop = active_crops[idx];
        let is_manual = entries[idx].manual_crop.is_some();
        let dark = detect_dark_mode(im, crop);
        let diags = detect_diagrams(im, crop, &occlusions[idx]);

        entries[idx].dark_mode = dark;
        entries[idx].occlusions = occlusions[idx].clone();
        entries[idx].page_rect = Some(crop);
        entries[idx].status = ImageStatus::Reading;

        let ocr_res = engine.recognize_image(im, &entries[idx].id, &entries[idx].path, dark)?;
        let structured = structure_page(
            &entries[idx],
            im,
            &ocr_res.lines,
            crop,
            is_manual,
            &occlusions[idx],
            &diags,
            idx == 0,
            spell,
        );
        entries[idx].status = ImageStatus::Done;

        all_blocks.extend(structured.blocks.clone());
        all_issues.extend(structured.issues.clone());

        pages.push(ParsedImageOutput {
            entry: entries[idx].clone(),
            diagram_rects: structured.diagram_rects.clone(),
            ocr_ms: ocr_res.elapsed_ms,
            page: structured.into(),
        });
    }

    Ok(ParsedSetOutput {
        images: entries,
        pages,
        blocks: all_blocks,
        issues: all_issues,
    })
}

/// Re-reads only the specified image after a manual crop adjustment, keeping any user-edited
/// blocks in `existing_blocks`.
pub fn reparse_single_image_with_crop(
    engine: &OcrEngine,
    entry: &mut ImageEntry,
    orig_img: &RgbImage,
    new_manual_crop: Rect,
    existing_blocks: &[Block],
    is_first_page: bool,
    spell: Option<&dyn SpellChecker>,
) -> Result<(StructuredPage, Vec<Block>), OcrError> {
    entry.manual_crop = Some(new_manual_crop);
    entry.page_rect = Some(new_manual_crop);
    let dark = detect_dark_mode(orig_img, new_manual_crop);
    entry.dark_mode = dark;

    let occlusions = detect_occlusions(&[orig_img], &[new_manual_crop]);
    entry.occlusions = occlusions[0].clone();
    let diags = detect_diagrams(orig_img, new_manual_crop, &entry.occlusions);

    let ocr_res = engine.recognize_image(orig_img, &entry.id, &entry.path, dark)?;
    let structured = structure_page(
        entry,
        orig_img,
        &ocr_res.lines,
        new_manual_crop,
        true,
        &entry.occlusions,
        &diags,
        is_first_page,
        spell,
    );
    entry.status = ImageStatus::Done;

    let merged = merge_reparsed_blocks_preserving_edits(
        existing_blocks,
        &entry.id,
        structured.blocks.clone(),
    );
    Ok((structured, merged))
}
