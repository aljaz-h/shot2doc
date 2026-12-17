use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::Instant,
};

use image::RgbImage;
use serde::{Deserialize, Serialize};

use crate::{
    highlight::apply_highlights_and_colors,
    join::join_ordered_pages,
    layout::{
        apply_crop_to_same_size, detect_dark_mode, detect_diagrams, detect_occlusions,
        effective_crop, suggest_page_crops,
    },
    model::{Block, ImageEntry, ImageStatus, Issue, JoinSeam, ProjectSettings, Rect},
    ocr::{OcrEngine, OcrError},
    order::{DuplicatePair, OrderSuggestion, detect_duplicates, suggest_order},
    spell::{SpellChecker, check_document_spelling},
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullPipelineOutput {
    pub images: Vec<ImageEntry>,
    pub pages: Vec<ParsedImageOutput>,
    pub duplicates: Vec<DuplicatePair>,
    pub order_suggestion: OrderSuggestion,
    pub applied_order: Vec<usize>,
    pub seams: Vec<JoinSeam>,
    pub blocks: Vec<Block>,
    pub issues: Vec<Issue>,
    pub total_ms: f64,
}

/// Processes one or more image files through Milestone 2:
/// automatic crop suggestion (overridden by optional `manual_crop`), dark-mode detection,
/// interface/occlusion removal, diagram detection, OCR, highlights, and per-page structure rebuilding.
pub fn parse_image_files(
    engine: &OcrEngine,
    paths: &[&Path],
    manual_crop: Option<Rect>,
    spell: Option<&dyn SpellChecker>,
) -> Result<ParsedSetOutput, OcrError> {
    let (entries, pages, _raw_imgs) =
        parse_loaded_images(engine, paths, manual_crop, spell, false)?;

    let mut all_blocks = Vec::new();
    let mut all_issues = Vec::new();
    for p in &pages {
        all_blocks.extend(p.page.blocks.clone());
        all_issues.extend(p.page.issues.clone());
    }

    Ok(ParsedSetOutput {
        images: entries,
        pages,
        blocks: all_blocks,
        issues: all_issues,
    })
}

/// Runs the full Milestone 3 pipeline on an image set:
/// per-image OCR + cleaning + highlight detection, duplicate detection, optional smart
/// reordering from overlaps, conservative joining across seams, and Slovenian spellcheck.
pub fn process_and_join_files(
    engine: &OcrEngine,
    paths: &[&Path],
    manual_crop: Option<Rect>,
    settings: &ProjectSettings,
    spell: Option<&dyn SpellChecker>,
    personal_dict: &HashSet<String>,
    auto_order: bool,
    skip_duplicates: bool,
) -> Result<(FullPipelineOutput, HashMap<String, RgbImage>), OcrError> {
    let total_t0 = Instant::now();
    let (entries, mut pages, raw_imgs) =
        parse_loaded_images(engine, paths, manual_crop, spell, settings.keep_original_text_colors)?;

    let img_refs: Vec<&RgbImage> = raw_imgs.iter().collect();
    let page_blocks_all: Vec<Vec<Block>> = pages.iter().map(|p| p.page.blocks.clone()).collect();
    let duplicates = detect_duplicates(&img_refs, &page_blocks_all);

    let mut dup_skip_set = HashSet::new();
    if skip_duplicates {
        for d in &duplicates {
            dup_skip_set.insert(d.duplicate_index);
        }
    }

    // Active (non-skipped) indices
    let active_indices: Vec<usize> = (0..pages.len())
        .filter(|i| !dup_skip_set.contains(i))
        .collect();
    let active_page_blocks: Vec<Vec<Block>> = active_indices
        .iter()
        .map(|&i| pages[i].page.blocks.clone())
        .collect();

    let order_suggestion = suggest_order(&active_page_blocks);
    let applied_order: Vec<usize> = if auto_order && order_suggestion.improved {
        order_suggestion
            .suggested_indices
            .iter()
            .map(|&rel| active_indices[rel])
            .collect()
    } else {
        active_indices.clone()
    };

    // Re-collect per-page blocks & issues in `applied_order`
    let ordered_ids: Vec<String> = applied_order
        .iter()
        .map(|&i| entries[i].id.clone())
        .collect();
    let ordered_blocks: Vec<Vec<Block>> = applied_order
        .iter()
        .map(|&i| pages[i].page.blocks.clone())
        .collect();

    let join_res = join_ordered_pages(&ordered_ids, &ordered_blocks, &[], spell);
    let mut joined_blocks = join_res.blocks;

    // Collect issues belonging to surviving joined blocks + gap issues
    let mut block_issue_map: HashMap<String, Vec<Issue>> = HashMap::new();
    for &i in &applied_order {
        for iss in &pages[i].page.issues {
            block_issue_map
                .entry(iss.block_id.clone())
                .or_default()
                .push(iss.clone());
        }
    }

    let mut all_issues: Vec<Issue> = Vec::new();
    for blk in &joined_blocks {
        if let Some(list) = block_issue_map.get(&blk.id) {
            all_issues.extend(list.iter().cloned());
        }
    }
    all_issues.extend(join_res.gap_issues);

    if let Some(sp) = spell {
        check_document_spelling(&joined_blocks, &mut all_issues, sp, personal_dict);
    }

    let mut images_map = HashMap::with_capacity(entries.len());
    for (entry, im) in entries.iter().zip(raw_imgs.into_iter()) {
        images_map.insert(entry.id.clone(), im);
    }

    // Re-ensure Picture blocks stay cleanly structured
    for blk in &mut joined_blocks {
        if blk.kind == crate::model::BlockKind::Picture {
            blk.runs.clear();
        }
    }
    // Keep pages in original order in snapshot (updating status)
    for idx in &dup_skip_set {
        if let Some(p) = pages.get_mut(*idx) {
            p.entry.status = ImageStatus::Done;
        }
    }

    let total_ms = total_t0.elapsed().as_secs_f64() * 1000.0;
    Ok((
        FullPipelineOutput {
            images: entries,
            pages,
            duplicates,
            order_suggestion,
            applied_order,
            seams: join_res.seams,
            blocks: joined_blocks,
            issues: all_issues,
            total_ms,
        },
        images_map,
    ))
}

fn parse_loaded_images(
    engine: &OcrEngine,
    paths: &[&Path],
    manual_crop: Option<Rect>,
    spell: Option<&dyn SpellChecker>,
    keep_original_colors: bool,
) -> Result<(Vec<ImageEntry>, Vec<ParsedImageOutput>, Vec<RgbImage>), OcrError> {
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
    let mut raw_imgs = Vec::with_capacity(loaded.len());

    for (idx, (_, _, im)) in loaded.into_iter().enumerate() {
        let crop = active_crops[idx];
        let is_manual = entries[idx].manual_crop.is_some();
        let dark = detect_dark_mode(&im, crop);
        let diags = detect_diagrams(&im, crop, &occlusions[idx]);

        entries[idx].dark_mode = dark;
        entries[idx].occlusions = occlusions[idx].clone();
        entries[idx].page_rect = Some(crop);
        entries[idx].status = ImageStatus::Reading;

        let ocr_res = engine.recognize_image(&im, &entries[idx].id, &entries[idx].path, dark)?;
        let mut structured = structure_page(
            &entries[idx],
            &im,
            &ocr_res.lines,
            crop,
            is_manual,
            &occlusions[idx],
            &diags,
            idx == 0,
            spell,
        );
        apply_highlights_and_colors(
            &mut structured.blocks,
            &structured.lines,
            &im,
            keep_original_colors,
            &mut structured.issues,
        );
        entries[idx].status = ImageStatus::Done;

        pages.push(ParsedImageOutput {
            entry: entries[idx].clone(),
            diagram_rects: structured.diagram_rects.clone(),
            ocr_ms: ocr_res.elapsed_ms,
            page: structured.into(),
        });
        raw_imgs.push(im);
    }

    Ok((entries, pages, raw_imgs))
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
