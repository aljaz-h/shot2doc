use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::Ordering},
};

use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use image::{RgbImage, imageops};
use serde::Deserialize;
use shot2doc_core::{
    export_docx::export_to_docx,
    highlight::apply_highlights_and_colors,
    join::{join_ordered_pages, toggle_join_seam_undo},
    layout::{
        apply_crop_to_same_size, detect_dark_mode, detect_diagrams, detect_occlusions,
        effective_crop, suggest_page_crops,
    },
    model::{
        Block, BlockKind, ImageEntry, ImageStatus, Issue, IssueKind, IssueState, Rect, Run,
        SourceRef,
    },
    order::{detect_duplicates, natural_sort_cmp, suggest_order},
    pipeline::{ParsedImageOutput, reparse_single_image_with_crop},
    spell::check_document_spelling,
    structure::{merge_reparsed_blocks_preserving_edits, structure_page},
};
use tauri::{AppHandle, Emitter, State};

use crate::{
    diagnostics,
    state::{
        AppSettings, AppSnapshot, AppState, UndoFrame, new_empty_project, resolve_documents_dir,
    },
};

type SharedState = Arc<Mutex<AppState>>;

#[derive(Debug, Deserialize)]
pub struct UpdateBlockPayload {
    pub block_id: String,
    pub kind: Option<BlockKind>,
    pub runs: Option<Vec<Run>>,
    pub cut_off: Option<bool>,
}

fn emit_update(app: &AppHandle, snap: &AppSnapshot) {
    let _ = app.emit("project-updated", snap);
}

#[tauri::command]
pub fn get_initial_state(state: State<'_, SharedState>) -> Result<AppSnapshot, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    Ok(st.snapshot())
}

#[tauri::command]
pub fn new_project(app: AppHandle, state: State<'_, SharedState>) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.cancel_ocr.store(true, Ordering::Relaxed);
    st.ocr_running = false;
    st.ocr_done_count = 0;
    st.ocr_total_count = 0;
    st.ocr_current_id = None;
    st.project = new_empty_project(&st.settings);
    st.pages.clear();
    st.raw_images.clear();
    st.duplicates.clear();
    st.dismissed_duplicates.clear();
    st.order_suggestion = None;
    st.user_reordered = false;
    st.auto_reordered_notice = false;
    st.ignored_words.clear();
    st.resolved_issue_memory.clear();
    st.undo_stack.clear();
    st.redo_stack.clear();
    st.active_step = "add".to_string();
    st.last_saved_docx = None;
    st.restored_session = false;
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn set_active_step(
    step: String,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.active_step = step;
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn cancel_ocr(app: AppHandle, state: State<'_, SharedState>) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.cancel_ocr.store(true, Ordering::Relaxed);
    st.ocr_running = false;
    for im in &mut st.project.images {
        if im.status == ImageStatus::Reading {
            im.status = ImageStatus::Ready;
        }
    }
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn add_screenshots(
    paths: Vec<String>,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    if paths.is_empty() {
        let st = state.lock().map_err(|e| e.to_string())?;
        return Ok(st.snapshot());
    }

    let shared = Arc::clone(state.inner());
    {
        let mut st = shared.lock().map_err(|e| e.to_string())?;
        st.push_undo();

        let mut sorted_paths = paths;
        if st.project.images.is_empty() {
            sorted_paths.sort_by(|a, b| {
                let fa = Path::new(a)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(a);
                let fb = Path::new(b)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(b);
                natural_sort_cmp(fa, fb)
            });
        }

        for p_str in sorted_paths {
            let p = Path::new(&p_str);
            let base_id = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("screenshot.png")
                .to_string();
            let mut id = base_id.clone();
            let mut counter = 2usize;
            while st.project.images.iter().any(|e| e.id == id) {
                id = format!("{base_id} ({counter})");
                counter += 1;
            }
            let Ok(dyn_img) = image::open(p) else {
                continue;
            };
            let rgb = dyn_img.to_rgb8();
            let w = rgb.width();
            let h = rgb.height();
            let order = st.project.images.len();
            st.raw_images.insert(id.clone(), rgb);
            st.project.images.push(ImageEntry {
                id,
                path: p_str,
                order,
                width: w,
                height: h,
                suggested_crop: None,
                manual_crop: None,
                page_rect: None,
                occlusions: Vec::new(),
                dark_mode: false,
                status: ImageStatus::Ready,
            });
        }

        refresh_suggested_crops_and_occlusions(&mut st);
        st.auto_reordered_notice = false;
        st.save_autosave();
    }

    spawn_ocr_worker(app, shared.clone());
    let st = shared.lock().map_err(|e| e.to_string())?;
    Ok(st.snapshot())
}

fn refresh_suggested_crops_and_occlusions(st: &mut AppState) {
    let ids: Vec<String> = st.project.images.iter().map(|e| e.id.clone()).collect();
    let mut loaded_imgs = Vec::with_capacity(ids.len());
    for id in &ids {
        if let Ok(im) = st.load_raw_image(id) {
            loaded_imgs.push(im);
        }
    }
    if loaded_imgs.len() != st.project.images.len() || loaded_imgs.is_empty() {
        return;
    }
    let refs: Vec<&RgbImage> = loaded_imgs.iter().collect();
    let suggested = suggest_page_crops(&refs);
    for (idx, entry) in st.project.images.iter_mut().enumerate() {
        entry.suggested_crop = Some(suggested[idx]);
        if entry.manual_crop.is_none() {
            entry.page_rect = Some(suggested[idx]);
        }
    }
    let active_crops: Vec<Rect> = st.project.images.iter().map(effective_crop).collect();
    let occlusions = detect_occlusions(&refs, &active_crops);
    for (idx, entry) in st.project.images.iter_mut().enumerate() {
        entry.occlusions = occlusions[idx].clone();
        entry.dark_mode = detect_dark_mode(&loaded_imgs[idx], active_crops[idx]);
    }
}

pub(crate) fn next_pending_ocr_index(images: &[ImageEntry]) -> Option<usize> {
    images
        .iter()
        .position(|e| matches!(e.status, ImageStatus::Ready | ImageStatus::Reading))
}

fn spawn_ocr_worker(app: AppHandle, shared: SharedState) {
    {
        let mut st = match shared.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if st.ocr_running {
            return;
        }
        let pending_total = st
            .project
            .images
            .iter()
            .filter(|e| matches!(e.status, ImageStatus::Ready | ImageStatus::Reading))
            .count();
        if pending_total == 0 {
            finalize_after_ocr(&mut st);
            st.save_autosave();
            let snap = st.snapshot();
            emit_update(&app, &snap);
            return;
        }
        st.cancel_ocr.store(false, Ordering::Relaxed);
        st.ocr_running = true;
        st.ocr_done_count = st
            .project
            .images
            .iter()
            .filter(|e| e.status == ImageStatus::Done)
            .count();
        st.ocr_total_count = st.project.images.len();
        let snap = st.snapshot();
        emit_update(&app, &snap);
    }

    std::thread::spawn(move || {
        loop {
            let next_job = {
                let mut st = match shared.lock() {
                    Ok(g) => g,
                    Err(_) => return,
                };
                if st.cancel_ocr.load(Ordering::Relaxed) {
                    st.ocr_running = false;
                    st.ocr_current_id = None;
                    st.save_autosave();
                    let snap = st.snapshot();
                    emit_update(&app, &snap);
                    return;
                }
                let next_idx = next_pending_ocr_index(&st.project.images);
                let Some(idx) = next_idx else {
                    st.ocr_running = false;
                    st.ocr_current_id = None;
                    finalize_after_ocr(&mut st);
                    st.save_autosave();
                    let snap = st.snapshot();
                    emit_update(&app, &snap);
                    return;
                };

                st.project.images[idx].status = ImageStatus::Reading;
                let entry = st.project.images[idx].clone();
                st.ocr_current_id = Some(entry.id.clone());
                st.ocr_done_count = st
                    .project
                    .images
                    .iter()
                    .filter(|e| matches!(e.status, ImageStatus::Done | ImageStatus::Failed))
                    .count();
                st.ocr_total_count = st.project.images.len();

                let eng_res = st.get_or_load_ocr();
                let img_res = st.load_raw_image(&entry.id);
                let keep_colors = st.settings.keep_original_text_colors;
                let snap = st.snapshot();
                emit_update(&app, &snap);

                (idx, entry, eng_res, img_res, keep_colors, Arc::clone(&shared))
            };

            let (idx, mut entry, eng_res, img_res, keep_colors, _s) = next_job;
            let ocr_attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                match (eng_res, img_res) {
                    (Ok(engine), Ok(im)) => {
                        let crop = effective_crop(&entry);
                        let is_manual = entry.manual_crop.is_some();
                        let dark = detect_dark_mode(&im, crop);
                        entry.dark_mode = dark;
                        let diags = detect_diagrams(&im, crop, &entry.occlusions);
                        let start_t = std::time::Instant::now();
                        match engine.recognize_image(&im, &entry.id, &entry.path, dark) {
                            Ok(ocr_res) => Ok((
                                im,
                                ocr_res,
                                crop,
                                is_manual,
                                diags,
                                start_t.elapsed().as_secs_f64() * 1000.0,
                            )),
                            Err(e) => Err(e.to_string()),
                        }
                    }
                    (Err(e), _) | (_, Err(e)) => Err(e),
                }
            }));

            let ocr_result = match ocr_attempt {
                Ok(res) => res,
                Err(payload) => {
                    let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                        (*s).to_string()
                    } else if let Some(s) = payload.downcast_ref::<String>() {
                        s.clone()
                    } else {
                        "Unexpected OCR engine panic".to_string()
                    };
                    Err(format!("OCR crashed while reading {}: {msg}", entry.id))
                }
            };

            let mut st = match shared.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            match ocr_result {
                Ok((im, ocr_res, crop, is_manual, diags, elapsed_ms)) => {
                    let spell = st.build_spell_checker();
                    let spell_ref = spell
                        .as_ref()
                        .map(|s| s as &dyn shot2doc_core::spell::SpellChecker);
                    let mut structured = structure_page(
                        &entry,
                        &im,
                        &ocr_res.lines,
                        crop,
                        is_manual,
                        &entry.occlusions,
                        &diags,
                        idx == 0,
                        spell_ref,
                    );
                    apply_highlights_and_colors(
                        &mut structured.blocks,
                        &structured.lines,
                        &im,
                        keep_colors,
                        &mut structured.issues,
                    );
                    entry.status = ImageStatus::Done;
                    if let Some(target_entry) = st.project.images.iter_mut().find(|e| e.id == entry.id) {
                        *target_entry = entry.clone();
                    }
                    st.pages.insert(
                        entry.id.clone(),
                        ParsedImageOutput {
                            entry,
                            diagram_rects: structured.diagram_rects.clone(),
                            ocr_ms: elapsed_ms,
                            page: structured.into(),
                        },
                    );
                }
                Err(err_msg) => {
                    let full_err = format!("Failed to read \"{}\": {}", entry.id, err_msg);
                    diagnostics::append_log(&st.app_data_dir, "ERROR", "ocr", &full_err);
                    st.last_error = Some(full_err);
                    if let Some(target_entry) = st.project.images.iter_mut().find(|e| e.id == entry.id) {
                        target_entry.status = ImageStatus::Failed;
                    }
                }
            }

            st.ocr_done_count = st
                .project
                .images
                .iter()
                .filter(|e| matches!(e.status, ImageStatus::Done | ImageStatus::Failed))
                .count();
            st.ocr_total_count = st.project.images.len();
            st.save_autosave();
            let snap = st.snapshot();
            emit_update(&app, &snap);
        }
    });
}

fn finalize_after_ocr(st: &mut AppState) {
    // 1. Detect duplicates across current image order
    let mut loaded_imgs = Vec::new();
    let mut page_blocks = Vec::new();
    let mut ordered_ids: Vec<String> = st.project.images.iter().map(|e| e.id.clone()).collect();
    let mut valid_ids = Vec::new();
    for id in ordered_ids {
        if let (Ok(im), Some(p)) = (st.load_raw_image(&id), st.pages.get(&id).cloned()) {
            loaded_imgs.push(im);
            page_blocks.push(p.page.blocks);
            valid_ids.push(id);
        }
    }
    ordered_ids = valid_ids;
    let refs: Vec<&RgbImage> = loaded_imgs.iter().collect();
    let raw_dups = detect_duplicates(&refs, &page_blocks);
    st.duplicates = raw_dups
        .into_iter()
        .filter(|d| {
            let a = ordered_ids.get(d.keep_index).cloned().unwrap_or_default();
            let b = ordered_ids.get(d.duplicate_index).cloned().unwrap_or_default();
            !st.dismissed_duplicates.contains(&(a, b))
        })
        .collect();

    // 2. Overlap ordering suggestion & auto-order rule
    let suggestion = suggest_order(&page_blocks);
    if !st.user_reordered && suggestion.improved && suggestion.suggested_indices.len() == st.project.images.len() {
        st.push_undo();
        let old = st.project.images.clone();
        st.project.images = suggestion
            .suggested_indices
            .iter()
            .enumerate()
            .map(|(new_ord, &old_idx)| {
                let mut item = old[old_idx].clone();
                item.order = new_ord;
                item
            })
            .collect();
        st.order_suggestion = None;
        st.auto_reordered_notice = true;
    } else if suggestion.improved {
        st.order_suggestion = Some(suggestion);
    } else {
        st.order_suggestion = None;
    }

    // 3. Rebuild joined document & issues cleanly
    rebuild_joined_document(st);
}

fn rebuild_joined_document(st: &mut AppState) {
    let edited_blocks: Vec<Block> = st
        .project
        .blocks
        .iter()
        .filter(|b| b.edited_by_user)
        .cloned()
        .collect();

    let mut page_ids = Vec::new();
    let mut page_blocks_list = Vec::new();
    let mut page_issues = Vec::new();
    for entry in &st.project.images {
        if let Some(p) = st.pages.get(&entry.id) {
            page_ids.push(entry.id.clone());
            let merged = merge_reparsed_blocks_preserving_edits(
                &edited_blocks,
                &entry.id,
                p.page.blocks.clone(),
            );
            page_blocks_list.push(merged);
            page_issues.extend(p.page.issues.clone());
        }
    }

    let spell = st.build_spell_checker();
    let spell_ref = spell
        .as_ref()
        .map(|s| s as &dyn shot2doc_core::spell::SpellChecker);

    let joined = join_ordered_pages(&page_ids, &page_blocks_list, &st.project.joins, spell_ref);

    let live_ids: HashSet<String> = joined.blocks.iter().map(|b| b.id.clone()).collect();
    let mut issues: Vec<Issue> = page_issues
        .into_iter()
        .filter(|iss| live_ids.contains(&iss.block_id))
        .collect();
    issues.extend(joined.gap_issues);

    if let Some(sp) = &spell {
        let mut personal: HashSet<String> = st.custom_words.clone();
        personal.extend(st.ignored_words.iter().cloned());
        check_document_spelling(&joined.blocks, &mut issues, sp, &personal);
    }

    // Restore any previously remembered user resolutions (Kept/Fixed/Accepted)
    for iss in &mut issues {
        if let Some(state) = st
            .resolved_issue_memory
            .get(&(iss.block_id.clone(), iss.reason.clone()))
        {
            iss.state = *state;
        }
    }

    st.project.blocks = joined.blocks;
    st.project.joins = joined.seams;
    st.project.issues = issues;

    // Derive sensible default document filename from Title block on first build
    if st.project.name == "Infekcija" || st.project.name == "Dokument" {
        if let Some(title) = st.project.blocks.iter().find(|b| b.kind == BlockKind::Title) {
            let txt: String = title.runs.iter().map(|r| r.text.as_str()).collect();
            let clean: String = txt
                .split_whitespace()
                .take(4)
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
                .collect::<String>()
                .trim()
                .to_string();
            if !clean.is_empty() && st.project.name == "Dokument" {
                st.project.name = clean;
            }
        }
    }
}

#[tauri::command]
pub fn reorder_images(
    ordered_ids: Vec<String>,
    manual: bool,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.push_undo();
    let by_id: HashMap<String, ImageEntry> = st
        .project
        .images
        .drain(..)
        .map(|e| (e.id.clone(), e))
        .collect();
    let mut reordered = Vec::with_capacity(ordered_ids.len());
    for (idx, id) in ordered_ids.into_iter().enumerate() {
        if let Some(mut e) = by_id.get(&id).cloned() {
            e.order = idx;
            reordered.push(e);
        }
    }
    for e in by_id.values() {
        if !reordered.iter().any(|x| x.id == e.id) {
            let mut copy = e.clone();
            copy.order = reordered.len();
            reordered.push(copy);
        }
    }
    st.project.images = reordered;
    if manual {
        st.user_reordered = true;
        st.auto_reordered_notice = false;
    }
    finalize_after_ocr(&mut st);
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn apply_suggested_order(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let Some(sugg) = st.order_suggestion.clone() else {
        return Ok(st.snapshot());
    };
    if sugg.suggested_indices.len() != st.project.images.len() {
        return Ok(st.snapshot());
    }
    st.push_undo();
    let old = st.project.images.clone();
    st.project.images = sugg
        .suggested_indices
        .into_iter()
        .enumerate()
        .map(|(ord, old_i)| {
            let mut e = old[old_i].clone();
            e.order = ord;
            e
        })
        .collect();
    st.order_suggestion = None;
    st.user_reordered = false;
    st.auto_reordered_notice = true;
    rebuild_joined_document(&mut st);
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn dismiss_auto_reorder_notice(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.auto_reordered_notice = false;
    st.order_suggestion = None;
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn remove_image(
    image_id: String,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.push_undo();
    st.project.images.retain(|e| e.id != image_id);
    for (idx, e) in st.project.images.iter_mut().enumerate() {
        e.order = idx;
    }
    st.pages.remove(&image_id);
    st.raw_images.remove(&image_id);
    refresh_suggested_crops_and_occlusions(&mut st);
    finalize_after_ocr(&mut st);
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn dismiss_duplicate(
    keep_image_id: String,
    duplicate_image_id: String,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.dismissed_duplicates
        .insert((keep_image_id.clone(), duplicate_image_id.clone()));
    let ids: Vec<String> = st.project.images.iter().map(|e| e.id.clone()).collect();
    st.duplicates.retain(|d| {
        let a = ids.get(d.keep_index).map(|s| s.as_str()).unwrap_or("");
        let b = ids.get(d.duplicate_index).map(|s| s.as_str()).unwrap_or("");
        !(a == keep_image_id && b == duplicate_image_id)
    });
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn set_image_crop(
    image_id: String,
    crop: Option<Rect>,
    apply_to_same_size: bool,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let Some(source_idx) = st.project.images.iter().position(|e| e.id == image_id) else {
        return Err(format!("Image not found: {image_id}"));
    };
    st.push_undo();

    let target_size = (
        st.project.images[source_idx].width,
        st.project.images[source_idx].height,
    );
    let mut affected_ids = Vec::new();
    match crop {
        Some(c) => {
            if apply_to_same_size {
                apply_crop_to_same_size(&mut st.project.images, source_idx, c);
                for e in &st.project.images {
                    if (e.width, e.height) == target_size {
                        affected_ids.push(e.id.clone());
                    }
                }
            } else {
                let e = &mut st.project.images[source_idx];
                e.manual_crop = Some(c);
                e.page_rect = Some(c);
                affected_ids.push(e.id.clone());
            }
        }
        None => {
            if apply_to_same_size {
                for e in &mut st.project.images {
                    if (e.width, e.height) == target_size {
                        e.manual_crop = None;
                        e.page_rect = e.suggested_crop;
                        affected_ids.push(e.id.clone());
                    }
                }
            } else {
                let e = &mut st.project.images[source_idx];
                e.manual_crop = None;
                e.page_rect = e.suggested_crop;
                affected_ids.push(e.id.clone());
            }
        }
    }

    let engine = st.get_or_load_ocr()?;
    let keep_colors = st.settings.keep_original_text_colors;
    let existing_edited: Vec<Block> = st
        .project
        .blocks
        .iter()
        .filter(|b| b.edited_by_user)
        .cloned()
        .collect();

    for aid in affected_ids {
        let Some(pos) = st.project.images.iter().position(|e| e.id == aid) else {
            continue;
        };
        let im = st.load_raw_image(&aid)?;
        let mut entry = st.project.images[pos].clone();
        let active = effective_crop(&entry);
        let spell = st.build_spell_checker();
        let spell_ref = spell
            .as_ref()
            .map(|s| s as &dyn shot2doc_core::spell::SpellChecker);

        if entry.manual_crop.is_some() {
            let (mut structured, _merged) = reparse_single_image_with_crop(
                &engine,
                &mut entry,
                &im,
                active,
                &existing_edited,
                pos == 0,
                spell_ref,
            )
            .map_err(|e| e.to_string())?;
            apply_highlights_and_colors(
                &mut structured.blocks,
                &structured.lines,
                &im,
                keep_colors,
                &mut structured.issues,
            );
            st.project.images[pos] = entry.clone();
            st.pages.insert(
                aid.clone(),
                ParsedImageOutput {
                    entry,
                    diagram_rects: structured.diagram_rects.clone(),
                    ocr_ms: 0.0,
                    page: structured.into(),
                },
            );
        } else {
            let dark = detect_dark_mode(&im, active);
            entry.dark_mode = dark;
            let occlusions = detect_occlusions(&[&im], &[active]);
            entry.occlusions = occlusions[0].clone();
            let diags = detect_diagrams(&im, active, &entry.occlusions);
            let ocr_res = engine
                .recognize_image(&im, &entry.id, &entry.path, dark)
                .map_err(|e| e.to_string())?;
            let mut structured = structure_page(
                &entry,
                &im,
                &ocr_res.lines,
                active,
                false,
                &entry.occlusions,
                &diags,
                pos == 0,
                spell_ref,
            );
            apply_highlights_and_colors(
                &mut structured.blocks,
                &structured.lines,
                &im,
                keep_colors,
                &mut structured.issues,
            );
            entry.status = ImageStatus::Done;
            st.project.images[pos] = entry.clone();
            st.pages.insert(
                aid.clone(),
                ParsedImageOutput {
                    entry,
                    diagram_rects: structured.diagram_rects.clone(),
                    ocr_ms: ocr_res.elapsed_ms,
                    page: structured.into(),
                },
            );
        }
    }

    rebuild_joined_document(&mut st);
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn update_block(
    payload: UpdateBlockPayload,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let Some(pos) = st.project.blocks.iter().position(|b| b.id == payload.block_id) else {
        return Err(format!("Block not found: {}", payload.block_id));
    };
    st.push_undo();
    {
        let blk = &mut st.project.blocks[pos];
        if let Some(k) = payload.kind {
            blk.kind = k;
            if matches!(k, BlockKind::Title | BlockKind::Subtitle) {
                blk.level = 0;
            } else if k == BlockKind::Heading && blk.level == 0 {
                blk.level = 2;
            }
        }
        if let Some(runs) = payload.runs {
            blk.runs = runs;
        }
        if let Some(c) = payload.cut_off {
            blk.cut_off = c;
        }
        blk.edited_by_user = true;
    }
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

pub(crate) fn apply_split_block(
    st: &mut AppState,
    block_id: &str,
    char_offset: usize,
) -> Result<(), String> {
    let Some(pos) = st.project.blocks.iter().position(|b| b.id == block_id) else {
        return Err(format!("Block not found: {block_id}"));
    };
    let full: String = st.project.blocks[pos]
        .runs
        .iter()
        .map(|r| r.text.as_str())
        .collect();
    let chars: Vec<char> = full.chars().collect();
    let split_at = char_offset.min(chars.len());
    if split_at == 0 || split_at >= chars.len() {
        return Ok(());
    }
    st.push_undo();

    let left_text: String = chars[..split_at].iter().collect::<String>().trim_end().to_string();
    let right_text: String = chars[split_at..].iter().collect::<String>().trim_start().to_string();

    let orig = st.project.blocks[pos].clone();
    let base_run = orig.runs.first().cloned().unwrap_or(Run {
        text: String::new(),
        bold: false,
        italic: false,
        highlight: None,
        color: None,
    });

    st.project.blocks[pos].runs = vec![Run {
        text: left_text,
        ..base_run.clone()
    }];
    st.project.blocks[pos].edited_by_user = true;

    let new_blk = Block {
        id: format!("{}-split-{}", orig.id, st.project.blocks.len()),
        kind: orig.kind,
        level: orig.level,
        runs: vec![Run {
            text: right_text,
            ..base_run
        }],
        source_refs: orig.source_refs,
        alternatives: Vec::new(),
        edited_by_user: true,
        cut_off: false,
    };
    st.project.blocks.insert(pos + 1, new_blk);
    st.save_autosave();
    Ok(())
}

#[tauri::command]
pub fn split_block(
    block_id: String,
    char_offset: usize,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    apply_split_block(&mut st, &block_id, char_offset)?;
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

pub(crate) fn apply_merge_block(st: &mut AppState, block_id: &str) -> Result<(), String> {
    let Some(pos) = st.project.blocks.iter().position(|b| b.id == block_id) else {
        return Err(format!("Block not found: {block_id}"));
    };
    if pos + 1 >= st.project.blocks.len() {
        return Ok(());
    }
    if st.project.blocks[pos].kind == BlockKind::Picture
        || st.project.blocks[pos + 1].kind == BlockKind::Picture
    {
        return Err("Cannot merge picture blocks".to_string());
    }
    st.push_undo();
    let next = st.project.blocks.remove(pos + 1);
    let cur_id = {
        let cur = &mut st.project.blocks[pos];
        if let Some(last) = cur.runs.last_mut() {
            if !last.text.ends_with(' ') && !last.text.is_empty() {
                last.text.push(' ');
            }
        }
        cur.runs.extend(next.runs);
        for sr in next.source_refs {
            if !cur.source_refs.contains(&sr) {
                cur.source_refs.push(sr);
            }
        }
        cur.edited_by_user = true;
        cur.cut_off |= next.cut_off;
        cur.id.clone()
    };

    for iss in &mut st.project.issues {
        if iss.block_id == next.id {
            iss.block_id = cur_id.clone();
        }
    }
    st.save_autosave();
    Ok(())
}

#[tauri::command]
pub fn merge_block_with_next(
    block_id: String,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    apply_merge_block(&mut st, &block_id)?;
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

pub(crate) fn apply_move_block(
    st: &mut AppState,
    block_id: &str,
    delta: i32,
) -> Result<(), String> {
    let Some(pos) = st.project.blocks.iter().position(|b| b.id == block_id) else {
        return Err(format!("Block not found: {block_id}"));
    };
    let target = (pos as i32 + delta).clamp(0, st.project.blocks.len() as i32 - 1) as usize;
    if target == pos {
        return Ok(());
    }
    st.push_undo();
    let blk = st.project.blocks.remove(pos);
    st.project.blocks.insert(target, blk);
    st.save_autosave();
    Ok(())
}

#[tauri::command]
pub fn move_block(
    block_id: String,
    delta: i32,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    apply_move_block(&mut st, &block_id, delta)?;
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

pub(crate) fn apply_delete_block(st: &mut AppState, block_id: &str) -> Result<(), String> {
    let Some(pos) = st.project.blocks.iter().position(|b| b.id == block_id) else {
        return Err(format!("Block not found: {block_id}"));
    };
    st.push_undo();
    st.project.blocks.remove(pos);
    st.project.issues.retain(|i| i.block_id != block_id);
    st.save_autosave();
    Ok(())
}

#[tauri::command]
pub fn delete_block(
    block_id: String,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    apply_delete_block(&mut st, &block_id)?;
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

pub(crate) fn apply_picture_crop(
    st: &mut AppState,
    block_id: &str,
    crop_box: Rect,
) -> Result<(), String> {
    let Some(pos) = st.project.blocks.iter().position(|b| b.id == block_id) else {
        return Err(format!("Block not found: {block_id}"));
    };
    st.push_undo();
    if let Some(first_ref) = st.project.blocks[pos].source_refs.first_mut() {
        first_ref.r#box = crop_box;
    } else if let Some(first_img_id) = st.project.images.first().map(|e| e.id.clone()) {
        st.project.blocks[pos].source_refs.push(SourceRef {
            image_id: first_img_id,
            r#box: crop_box,
        });
    }
    st.project.blocks[pos].edited_by_user = true;
    st.save_autosave();
    Ok(())
}

#[tauri::command]
pub fn update_picture_crop(
    block_id: String,
    crop_box: Rect,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    apply_picture_crop(&mut st, &block_id, crop_box)?;
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

fn replace_block_text_range(blk: &mut Block, range: [usize; 2], replacement: &str) {
    let full: String = blk.runs.iter().map(|r| r.text.as_str()).collect();
    if range[0] <= range[1] && range[1] <= full.len() && range[1] > range[0] {
        let mut out = String::with_capacity(full.len() + replacement.len());
        out.push_str(&full[..range[0]]);
        out.push_str(replacement);
        out.push_str(&full[range[1]..]);

        // Map byte replacement onto existing runs when possible so highlights stay intact
        let mut offset = 0usize;
        let mut applied = false;
        let mut new_runs = Vec::new();
        for r in &blk.runs {
            let r_start = offset;
            let r_end = offset + r.text.len();
            offset = r_end;
            if !applied && range[0] >= r_start && range[1] <= r_end {
                let ls = range[0] - r_start;
                let le = range[1] - r_start;
                let mut updated = r.clone();
                updated.text = format!("{}{}{}", &r.text[..ls], replacement, &r.text[le..]);
                new_runs.push(updated);
                applied = true;
            } else {
                new_runs.push(r.clone());
            }
        }
        if applied {
            blk.runs = new_runs;
        } else {
            let style = blk.runs.first().cloned().unwrap_or(Run {
                text: String::new(),
                bold: false,
                italic: false,
                highlight: None,
                color: None,
            });
            blk.runs = vec![Run { text: out, ..style }];
        }
    } else {
        let style = blk.runs.first().cloned().unwrap_or(Run {
            text: String::new(),
            bold: false,
            italic: false,
            highlight: None,
            color: None,
        });
        blk.runs = vec![Run {
            text: replacement.to_string(),
            ..style
        }];
    }
    blk.edited_by_user = true;
    blk.cut_off = false;
}

fn extract_quoted_word(reason: &str) -> Option<String> {
    let start = reason.find('“')? + '“'.len_utf8();
    let end = reason[start..].find('”')?;
    Some(reason[start..start + end].to_string())
}

pub(crate) fn apply_resolve_issue(
    st: &mut AppState,
    issue_id: &str,
    action: &str,
    replacement: Option<String>,
) -> Result<(), String> {
    let Some(iss_idx) = st.project.issues.iter().position(|i| i.id == issue_id) else {
        return Err(format!("Issue not found: {issue_id}"));
    };
    st.push_undo();
    let iss = st.project.issues[iss_idx].clone();

    match action {
        "accept" | "fix" => {
            let text = replacement
                .or_else(|| iss.suggestions.first().cloned())
                .unwrap_or_default();
            if let Some(blk) = st.project.blocks.iter_mut().find(|b| b.id == iss.block_id) {
                if iss.kind == IssueKind::CheckLayout && text == "__make_heading__" {
                    blk.kind = BlockKind::Heading;
                    blk.level = 2;
                    blk.edited_by_user = true;
                } else if iss.kind == IssueKind::CheckLayout && text == "__make_bullet__" {
                    blk.kind = BlockKind::Bullet;
                    blk.edited_by_user = true;
                } else if !text.is_empty() {
                    replace_block_text_range(blk, iss.range, &text);
                }
            }
            let new_state = if action == "accept" {
                IssueState::Accepted
            } else {
                IssueState::Fixed
            };
            st.project.issues[iss_idx].state = new_state;
            st.resolved_issue_memory
                .insert((iss.block_id, iss.reason), new_state);
        }
        "keep" => {
            st.project.issues[iss_idx].state = IssueState::Ignored;
            st.resolved_issue_memory
                .insert((iss.block_id, iss.reason), IssueState::Ignored);
        }
        "keep_everywhere" | "always_accept" => {
            let new_state = if action == "always_accept" {
                IssueState::Accepted
            } else {
                IssueState::Ignored
            };
            let word = replacement
                .or_else(|| extract_quoted_word(&iss.reason))
                .unwrap_or_default()
                .to_lowercase();
            if !word.is_empty() {
                if action == "always_accept" {
                    st.custom_words.insert(word.clone());
                    st.save_custom_words();
                } else {
                    st.ignored_words.insert(word.clone());
                }
                let mut resolved_keys = Vec::new();
                for other in &mut st.project.issues {
                    if other.id == iss.id
                        || extract_quoted_word(&other.reason)
                            .map(|w| w.to_lowercase() == word)
                            .unwrap_or(false)
                    {
                        other.state = new_state;
                        resolved_keys.push((other.block_id.clone(), other.reason.clone()));
                    }
                }
                for k in resolved_keys {
                    st.resolved_issue_memory.insert(k, new_state);
                }
            } else {
                st.project.issues[iss_idx].state = new_state;
            }
        }
        "undo_join" => {
            let target_seam = replacement.or_else(|| {
                st.project
                    .joins
                    .iter()
                    .find(|s| s.has_gap || iss.reason.contains(&s.left_image_id))
                    .map(|s| s.id.clone())
            });
            if let Some(seam_id) = target_seam {
                let page_ids: Vec<String> =
                    st.project.images.iter().map(|e| e.id.clone()).collect();
                let page_blocks: Vec<Vec<Block>> = page_ids
                    .iter()
                    .filter_map(|id| st.pages.get(id).map(|p| p.page.blocks.clone()))
                    .collect();
                let mut seams = st.project.joins.clone();
                let spell = st.build_spell_checker();
                let spell_ref = spell
                    .as_ref()
                    .map(|s| s as &dyn shot2doc_core::spell::SpellChecker);
                let _ = toggle_join_seam_undo(
                    &page_ids,
                    &page_blocks,
                    &mut seams,
                    &seam_id,
                    true,
                    spell_ref,
                );
                st.project.joins = seams;
                rebuild_joined_document(st);
            }
            if let Some(i) = st.project.issues.iter_mut().find(|x| x.id == issue_id) {
                i.state = IssueState::Fixed;
            }
        }
        _ => return Err(format!("Unknown action: {action}")),
    }

    st.save_autosave();
    Ok(())
}

#[tauri::command]
pub fn resolve_issue(
    issue_id: String,
    action: String,
    replacement: Option<String>,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    apply_resolve_issue(&mut st, &issue_id, &action, replacement)?;
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

pub(crate) fn apply_undo(st: &mut AppState) {
    let Some(prev) = st.undo_stack.pop() else {
        return;
    };
    let cur = UndoFrame {
        project: st.project.clone(),
        pages: st.pages.clone(),
        user_reordered: st.user_reordered,
        ignored_words: st.ignored_words.clone(),
        active_step: st.active_step.clone(),
    };
    st.redo_stack.push(cur);
    st.project = prev.project;
    st.pages = prev.pages;
    st.user_reordered = prev.user_reordered;
    st.ignored_words = prev.ignored_words;
    st.active_step = prev.active_step;
    st.auto_reordered_notice = false;
    st.save_autosave();
}

#[tauri::command]
pub fn undo(app: AppHandle, state: State<'_, SharedState>) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    apply_undo(&mut st);
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

pub(crate) fn apply_redo(st: &mut AppState) {
    let Some(next) = st.redo_stack.pop() else {
        return;
    };
    let cur = UndoFrame {
        project: st.project.clone(),
        pages: st.pages.clone(),
        user_reordered: st.user_reordered,
        ignored_words: st.ignored_words.clone(),
        active_step: st.active_step.clone(),
    };
    st.undo_stack.push(cur);
    st.project = next.project;
    st.pages = next.pages;
    st.user_reordered = next.user_reordered;
    st.ignored_words = next.ignored_words;
    st.active_step = next.active_step;
    st.save_autosave();
}

#[tauri::command]
pub fn redo(app: AppHandle, state: State<'_, SharedState>) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    apply_redo(&mut st);
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn get_image_preview(
    image_id: String,
    crop_box: Option<Rect>,
    max_width: Option<u32>,
    state: State<'_, SharedState>,
) -> Result<String, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let img = st.load_raw_image(&image_id)?;
    let w = img.width();
    let h = img.height();

    let cropped: RgbImage = if let Some(r) = crop_box {
        let x0 = (r.x.floor() as i32).clamp(0, (w as i32 - 1).max(0)) as u32;
        let y0 = (r.y.floor() as i32).clamp(0, (h as i32 - 1).max(0)) as u32;
        let cw = (r.width.ceil() as u32).clamp(1, w.saturating_sub(x0).max(1));
        let ch = (r.height.ceil() as u32).clamp(1, h.saturating_sub(y0).max(1));
        imageops::crop_imm(&img, x0, y0, cw, ch).to_image()
    } else {
        img
    };

    let final_img = if let Some(mw) = max_width {
        if cropped.width() > mw && mw > 0 {
            let nh = ((cropped.height() as f32) * (mw as f32 / cropped.width() as f32))
                .round()
                .max(1.0) as u32;
            imageops::resize(&cropped, mw, nh, imageops::FilterType::Triangle)
        } else {
            cropped
        }
    } else {
        cropped
    };

    let mut buf = Vec::new();
    final_img
        .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(format!("data:image/png;base64,{}", B64.encode(buf)))
}

pub(crate) fn apply_export_docx(
    st: &mut AppState,
    file_name: &str,
    folder_path: Option<String>,
) -> Result<(), String> {
    let dir = folder_path
        .map(PathBuf::from)
        .or_else(|| st.settings.last_save_dir.as_ref().map(PathBuf::from))
        .unwrap_or_else(resolve_documents_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let clean_name = file_name.trim().trim_end_matches(".docx");
    let final_stem = if clean_name.is_empty() {
        "Infekcija"
    } else {
        clean_name
    };
    let out_path = dir.join(format!("{final_stem}.docx"));

    let pic_ids: Vec<String> = st
        .project
        .blocks
        .iter()
        .filter(|b| b.kind == BlockKind::Picture)
        .filter_map(|b| b.source_refs.first().map(|s| s.image_id.clone()))
        .collect();
    for id in pic_ids {
        let _ = st.load_raw_image(&id);
    }

    st.project.name = final_stem.to_string();
    st.project.settings = st.settings.to_project_settings(&st.settings.ui_language);

    export_to_docx(
        &st.project.blocks,
        &st.raw_images,
        &st.project.settings,
        &out_path,
    )
    .map_err(|e| e.to_string())?;

    st.settings.last_save_dir = Some(dir.display().to_string());
    st.save_settings();
    st.last_saved_docx = Some(out_path.display().to_string());
    st.save_autosave();
    Ok(())
}

#[tauri::command]
pub fn export_docx(
    file_name: String,
    folder_path: Option<String>,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    if let Err(err) = apply_export_docx(&mut st, &file_name, folder_path) {
        diagnostics::append_log(&st.app_data_dir, "ERROR", "export_docx", &err);
        return Err(err);
    }
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn update_settings(
    settings: AppSettings,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    let proj_lang = st.settings.ui_language.clone();
    st.settings = settings;
    st.project.settings = st.settings.to_project_settings(&proj_lang);
    st.save_settings();
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn remove_custom_dict_word(
    word: String,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.custom_words.remove(&word.to_lowercase());
    st.save_custom_words();
    rebuild_joined_document(&mut st);
    st.save_autosave();
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn show_in_folder(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn open_file_path(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &path])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn log_frontend_error(
    source: String,
    message: String,
    stack: Option<String>,
    state: State<'_, SharedState>,
) -> Result<(), String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    let detail = match stack {
        Some(s) if !s.trim().is_empty() => format!("{message}\n{s}"),
        _ => message,
    };
    diagnostics::append_log(&st.app_data_dir, "ERROR", &source, &detail);
    Ok(())
}

#[tauri::command]
pub fn dismiss_error_state(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<AppSnapshot, String> {
    let mut st = state.lock().map_err(|e| e.to_string())?;
    st.last_error = None;
    st.previous_crash_report = None;
    diagnostics::clear_pending_crash(&st.app_data_dir);
    let snap = st.snapshot();
    emit_update(&app, &snap);
    Ok(snap)
}

#[tauri::command]
pub fn get_diagnostic_report(state: State<'_, SharedState>) -> Result<String, String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    Ok(diagnostics::collect_diagnostic_report(&st))
}

#[tauri::command]
pub fn open_logs_folder(state: State<'_, SharedState>) -> Result<(), String> {
    let st = state.lock().map_err(|e| e.to_string())?;
    let dir = diagnostics::logs_dir(&st.app_data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use shot2doc_core::pipeline::StructuredPageSnapshot;

    fn mk_text_block(id: &str, text: &str, kind: BlockKind) -> Block {
        Block {
            id: id.to_string(),
            kind,
            level: 0,
            runs: vec![Run {
                text: text.to_string(),
                bold: false,
                italic: false,
                highlight: None,
                color: None,
            }],
            source_refs: vec![SourceRef {
                image_id: "shot1.png".to_string(),
                r#box: Rect {
                    x: 60.0,
                    y: 220.0,
                    width: 400.0,
                    height: 24.0,
                },
            }],
            alternatives: Vec::new(),
            edited_by_user: false,
            cut_off: false,
        }
    }

    #[test]
    fn contextual_edits_issue_actions_undo_redo_and_export_work() {
        let tmp = std::env::temp_dir().join("shot2doc_test_commands_m4");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut st = AppState::new_in_dir(tmp.clone());
        let b1 = mk_text_block("b1", "Prva poved in druga poved.", BlockKind::Bullet);
        let b2 = mk_text_block("b2", "Neznana beseda neznanka v besedilu.", BlockKind::Paragraph);
        let b3 = Block {
            id: "b3".to_string(),
            kind: BlockKind::Picture,
            level: 0,
            runs: Vec::new(),
            source_refs: vec![SourceRef {
                image_id: "shot1.png".to_string(),
                r#box: Rect {
                    x: 10.0,
                    y: 10.0,
                    width: 40.0,
                    height: 40.0,
                },
            }],
            alternatives: Vec::new(),
            edited_by_user: false,
            cut_off: false,
        };
        st.project.blocks = vec![b1, b2, b3];
        st.raw_images
            .insert("shot1.png".to_string(), RgbImage::new(120, 120));
        st.project.issues = vec![
            Issue {
                id: "iss-1".to_string(),
                block_id: "b2".to_string(),
                range: [0, 7],
                kind: IssueKind::Unsure,
                reason: "“Neznana” is not in the dictionary (2 times).".to_string(),
                suggestions: vec!["Znana".to_string()],
                state: IssueState::Open,
            },
            Issue {
                id: "iss-2".to_string(),
                block_id: "b2".to_string(),
                range: [15, 23],
                kind: IssueKind::Unsure,
                reason: "“neznanka” is not in the dictionary.".to_string(),
                suggestions: vec![],
                state: IssueState::Open,
            },
        ];

        // Split -> Merge -> Move -> Undo -> Redo
        apply_split_block(&mut st, "b1", 11).unwrap();
        assert_eq!(st.project.blocks.len(), 4);
        assert_eq!(st.project.blocks[0].runs[0].text, "Prva poved");
        assert_eq!(st.project.blocks[1].runs[0].text, "in druga poved.");

        apply_merge_block(&mut st, "b1").unwrap();
        assert_eq!(st.project.blocks.len(), 3);
        assert_eq!(st.project.blocks[0].runs.len(), 2);

        apply_move_block(&mut st, "b1", 1).unwrap();
        assert_eq!(st.project.blocks[1].id, "b1");
        apply_undo(&mut st);
        assert_eq!(st.project.blocks[0].id, "b1");
        apply_redo(&mut st);
        assert_eq!(st.project.blocks[1].id, "b1");
        apply_undo(&mut st);

        // Issue actions: accept, keep_everywhere, always_accept, delete, picture crop
        apply_resolve_issue(&mut st, "iss-1", "accept", Some("Znana".to_string())).unwrap();
        assert_eq!(st.project.issues[0].state, IssueState::Accepted);
        assert!(st.project.blocks[1].runs[0].text.starts_with("Znana"));
        assert!(st.project.blocks[1].edited_by_user);

        apply_resolve_issue(&mut st, "iss-2", "always_accept", None).unwrap();
        assert!(st.custom_words.contains("neznanka"));
        assert_eq!(st.project.issues[1].state, IssueState::Accepted);

        apply_picture_crop(
            &mut st,
            "b3",
            Rect {
                x: 5.0,
                y: 5.0,
                width: 80.0,
                height: 80.0,
            },
        )
        .unwrap();
        assert_eq!(st.project.blocks[2].source_refs[0].r#box.width, 80.0);

        // Export to .docx cleanly
        apply_export_docx(&mut st, "TestExport", Some(tmp.display().to_string())).unwrap();
        assert!(tmp.join("TestExport.docx").exists());

        apply_delete_block(&mut st, "b1").unwrap();
        assert_eq!(st.project.blocks.len(), 2);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rebuild_joined_document_preserves_edited_blocks_on_recrop() {
        let tmp = std::env::temp_dir().join("shot2doc_test_recrop_m4");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut st = AppState::new_in_dir(tmp.clone());
        st.project.images.push(ImageEntry {
            id: "shot1.png".to_string(),
            path: "shot1.png".to_string(),
            order: 0,
            width: 720,
            height: 1600,
            suggested_crop: None,
            manual_crop: None,
            page_rect: None,
            occlusions: Vec::new(),
            dark_mode: false,
            status: ImageStatus::Done,
        });

        let mut b_edited = mk_text_block("s1-b0", "Uporabniško besedilo", BlockKind::Bullet);
        b_edited.edited_by_user = true;
        st.project.blocks = vec![b_edited];

        // Simulate reparsed page after changing crop
        let reparsed = vec![
            mk_text_block("s1-b0", "Drugo branje OCR", BlockKind::Bullet),
            mk_text_block("s1-b1", "Nova vrstica po novem obrezu.", BlockKind::Bullet),
        ];
        st.pages.insert(
            "shot1.png".to_string(),
            ParsedImageOutput {
                entry: st.project.images[0].clone(),
                diagram_rects: Vec::new(),
                ocr_ms: 1.0,
                page: StructuredPageSnapshot {
                    image_id: "shot1.png".to_string(),
                    line_count: 2,
                    lines: Vec::new(),
                    blocks: reparsed,
                    issues: Vec::new(),
                },
            },
        );

        rebuild_joined_document(&mut st);
        assert_eq!(st.project.blocks[0].runs[0].text, "Uporabniško besedilo");
        assert!(st.project.blocks[0].edited_by_user);
        assert_eq!(st.project.blocks[1].runs[0].text, "Nova vrstica po novem obrezu.");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn failed_ocr_image_is_skipped_not_retried_forever() {
        let images = vec![
            ImageEntry {
                id: "shot1.png".to_string(),
                path: "shot1.png".to_string(),
                order: 0,
                width: 720,
                height: 1600,
                suggested_crop: None,
                manual_crop: None,
                page_rect: None,
                occlusions: Vec::new(),
                dark_mode: false,
                status: ImageStatus::Done,
            },
            ImageEntry {
                id: "shot2.png".to_string(),
                path: "shot2.png".to_string(),
                order: 1,
                width: 720,
                height: 1600,
                suggested_crop: None,
                manual_crop: None,
                page_rect: None,
                occlusions: Vec::new(),
                dark_mode: false,
                status: ImageStatus::Failed,
            },
        ];
        assert_eq!(next_pending_ocr_index(&images), None);
    }
}
