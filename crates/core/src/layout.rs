use std::collections::HashMap;

use image::RgbImage;

use crate::model::{ImageEntry, Rect};

/// Computes the dominant page background color `[R, G, B]` by taking the per-channel
/// median over the middle 50% vertical band of the image.
pub fn dominant_page_bg(img: &RgbImage) -> [u8; 3] {
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return [255, 255, 255];
    }

    let y0 = h / 4;
    let y1 = (3 * h / 4).max(y0 + 1);
    let mut hist = [[0u32; 256]; 3];
    let mut count = 0u32;
    let raw = img.as_raw();
    let stride = w as usize * 3;

    for y in (y0..y1).step_by(2) {
        let row = &raw[y as usize * stride..y as usize * stride + stride];
        for x in (0..w as usize).step_by(2) {
            let p = x * 3;
            hist[0][row[p] as usize] += 1;
            hist[1][row[p + 1] as usize] += 1;
            hist[2][row[p + 2] as usize] += 1;
            count += 1;
        }
    }

    let target = count / 2;
    let mut bg = [0u8; 3];
    for c in 0..3 {
        let mut acc = 0u32;
        for (val, &n) in hist[c].iter().enumerate() {
            acc += n;
            if acc > target {
                bg[c] = val as u8;
                break;
            }
        }
    }
    bg
}

/// Returns `true` when the active crop's median luminance is below 128 (dark mode).
pub fn detect_dark_mode(img: &RgbImage, crop: Rect) -> bool {
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return false;
    }
    let x0 = (crop.x.round() as u32).min(w.saturating_sub(1));
    let y0 = (crop.y.round() as u32).min(h.saturating_sub(1));
    let x1 = (crop.right().round() as u32).clamp(x0 + 1, w);
    let y1 = (crop.bottom().round() as u32).clamp(y0 + 1, h);

    let mut hist = [0u32; 256];
    let mut count = 0u32;
    let raw = img.as_raw();
    let stride = w as usize * 3;

    for y in (y0..y1).step_by(3) {
        let row = &raw[y as usize * stride..];
        for x in (x0..x1).step_by(3) {
            let p = x as usize * 3;
            let lum = (0.299 * row[p] as f32 + 0.587 * row[p + 1] as f32 + 0.114 * row[p + 2] as f32)
                .round()
                .clamp(0.0, 255.0) as usize;
            hist[lum] += 1;
            count += 1;
        }
    }

    if count == 0 {
        return false;
    }
    let target = count / 2;
    let mut acc = 0u32;
    for (lum, &n) in hist.iter().enumerate() {
        acc += n;
        if acc > target {
            return lum < 128;
        }
    }
    false
}

/// Returns the active crop (`manual_crop` always wins over `suggested_crop`).
pub fn effective_crop(entry: &ImageEntry) -> Rect {
    entry
        .manual_crop
        .or(entry.suggested_crop)
        .or(entry.page_rect)
        .unwrap_or(Rect {
            x: 0.0,
            y: 0.0,
            width: entry.width as f32,
            height: entry.height as f32,
        })
}

/// Applies `crop` to `entries[source_idx]` and every other entry of the exact same
/// `(width, height)`. Images of other dimensions keep their own crop.
pub fn apply_crop_to_same_size(entries: &mut [ImageEntry], source_idx: usize, crop: Rect) {
    let Some(target_size) = entries.get(source_idx).map(|e| (e.width, e.height)) else {
        return;
    };
    for e in entries.iter_mut() {
        if (e.width, e.height) == target_size {
            e.manual_crop = Some(crop);
            e.page_rect = Some(crop);
        }
    }
}

/// Suggests automatic page crops removing phone status bars, app bars, and bottom sheets.
/// Same-size screenshots share cross-image sticky-band detection.
pub fn suggest_page_crops(images: &[&RgbImage]) -> Vec<Rect> {
    let mut crops: Vec<Rect> = images
        .iter()
        .map(|im| Rect {
            x: 0.0,
            y: 0.0,
            width: im.width() as f32,
            height: im.height() as f32,
        })
        .collect();

    // Group indices by image dimensions
    let mut groups: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, im) in images.iter().enumerate() {
        groups.entry((im.width(), im.height())).or_default().push(i);
    }

    for ((w, h), idxs) in groups {
        if w == 0 || h == 0 {
            continue;
        }
        let group_imgs: Vec<&RgbImage> = idxs.iter().map(|&i| images[i]).collect();
        let (sticky_top, sticky_bot) = if group_imgs.len() >= 2 {
            detect_sticky_bands(&group_imgs)
        } else {
            (0, 0)
        };

        for &idx in &idxs {
            let im = images[idx];
            let bg = dominant_page_bg(im);
            let (per_top, per_bot) = detect_outer_chrome_rows(im, bg);

            // For single images without an app bar, also strip standard top status bar if present
            let single_top = if group_imgs.len() == 1 && per_top == 0 {
                detect_single_status_bar_rows(im, bg)
            } else {
                0
            };

            let top = sticky_top.max(per_top).max(single_top);
            let bot = sticky_bot.max(per_bot);
            let y0 = (top as f32).min((h - 1) as f32);
            let y1 = ((h.saturating_sub(bot)) as f32).max(y0 + 1.0);

            crops[idx] = Rect {
                x: 0.0,
                y: y0,
                width: w as f32,
                height: (y1 - y0).max(1.0),
            };
        }
    }

    crops
}

/// Detects sticky top/bottom chrome rows across same-size screenshots (inspired by stitch-screenshots).
/// Uses a >=70% agreement threshold so one outlier does not break status-bar detection.
fn detect_sticky_bands(imgs: &[&RgbImage]) -> (u32, u32) {
    let w = imgs[0].width() as usize;
    let h = imgs[0].height() as usize;
    if w == 0 || h < 20 || imgs.len() < 2 {
        return (0, 0);
    }
    let max_top = (h as f32 * 0.15) as usize;
    let max_bot = (h as f32 * 0.15) as usize;
    let needed = ((imgs.len() as f32) * 0.70).ceil() as usize;

    // Sample pixels along each row to keep sticky detection fast
    let step_x = (w / 120).max(1);

    let row_is_sticky = |y: usize| -> (bool, bool) {
        let mut r_vals = Vec::with_capacity(imgs.len());
        let mut g_vals = Vec::with_capacity(imgs.len());
        let mut b_vals = Vec::with_capacity(imgs.len());
        let mut non_uniform = false;

        // Check variation along row in first two images + cross-image agreement
        let mut agree_count = 0usize;
        let mut ref_samples = Vec::with_capacity(w / step_x + 1);
        for x in (0..w).step_by(step_x) {
            r_vals.clear();
            g_vals.clear();
            b_vals.clear();
            for im in imgs {
                let p = im.get_pixel(x as u32, y as u32).0;
                r_vals.push(p[0]);
                g_vals.push(p[1]);
                b_vals.push(p[2]);
            }
            r_vals.sort_unstable();
            g_vals.sort_unstable();
            b_vals.sort_unstable();
            let mr = r_vals[r_vals.len() / 2];
            let mg = g_vals[g_vals.len() / 2];
            let mb = b_vals[b_vals.len() / 2];
            ref_samples.push([mr, mg, mb]);
        }

        if let (Some(first), Some(last)) = (ref_samples.first(), ref_samples.last()) {
            let min_lum = ref_samples
                .iter()
                .map(|c| c[0].max(c[1]).max(c[2]))
                .min()
                .unwrap_or(0);
            let max_lum = ref_samples
                .iter()
                .map(|c| c[0].max(c[1]).max(c[2]))
                .max()
                .unwrap_or(0);
            if max_lum.saturating_sub(min_lum) > 15 || first[0].abs_diff(last[0]) > 15 {
                non_uniform = true;
            }
        }

        let total_cols = ref_samples.len();
        for im in imgs {
            let mut matched_cols = 0usize;
            for (si, x) in (0..w).step_by(step_x).enumerate() {
                let p = im.get_pixel(x as u32, y as u32).0;
                let m = ref_samples[si];
                let d = (p[0].abs_diff(m[0]) as u32)
                    + (p[1].abs_diff(m[1]) as u32)
                    + (p[2].abs_diff(m[2]) as u32);
                if d <= 18 {
                    matched_cols += 1;
                }
            }
            // Allow tiny status-bar widgets (clock minute / battery %) to differ while >=88% of row matches
            if total_cols > 0 && (matched_cols as f32 / total_cols as f32) >= 0.88 {
                agree_count += 1;
            }
        }

        (agree_count >= needed, non_uniform)
    };

    let mut top = 0u32;
    let mut top_has_content = false;
    for y in 0..max_top {
        let (sticky, non_uni) = row_is_sticky(y);
        if !sticky {
            break;
        }
        top += 1;
        if non_uni {
            top_has_content = true;
        }
    }
    if !top_has_content {
        top = 0;
    }

    let mut bot = 0u32;
    let mut bot_has_content = false;
    for offset in 0..max_bot {
        let y = h - 1 - offset;
        let (sticky, non_uni) = row_is_sticky(y);
        if !sticky {
            break;
        }
        bot += 1;
        if non_uni {
            bot_has_content = true;
        }
    }
    if !bot_has_content {
        bot = 0;
    }

    (top, bot)
}

/// Scans inward from top and bottom for contiguous full-width chrome bars whose
/// row-median color differs from `bg` (e.g. Google Docs app bar and bottom sheet).
fn detect_outer_chrome_rows(img: &RgbImage, bg: [u8; 3]) -> (u32, u32) {
    let w = img.width() as usize;
    let h = img.height() as usize;
    if w == 0 || h < 20 {
        return (0, 0);
    }
    let raw = img.as_raw();
    let stride = w * 3;
    let step_x = (w / 60).max(1);

    let row_is_bg = |y: usize| -> bool {
        let row = &raw[y * stride..y * stride + stride];
        let mut diffs = Vec::with_capacity(w / step_x + 1);
        for x in (0..w).step_by(step_x) {
            let p = x * 3;
            let d = row[p]
                .abs_diff(bg[0])
                .max(row[p + 1].abs_diff(bg[1]))
                .max(row[p + 2].abs_diff(bg[2]));
            diffs.push(d);
        }
        diffs.sort_unstable();
        let med_diff = diffs[diffs.len() / 2];
        med_diff <= 14
    };

    // Find first page-bg row near top (within top 45%) and last page-bg row near bottom
    let max_top = (h as f32 * 0.45) as usize;
    let mut top = 0usize;
    while top < max_top && !row_is_bg(top) {
        top += 1;
    }
    // Only commit top crop if we actually found page bg afterward
    if top >= max_top {
        top = 0;
    }

    let min_bot = (h as f32 * 0.55) as usize;
    let mut bot_y = h - 1;
    while bot_y > min_bot && !row_is_bg(bot_y) {
        bot_y -= 1;
    }
    let bot = if bot_y > min_bot {
        h - 1 - bot_y
    } else {
        0
    };

    (top as u32, bot as u32)
}

/// On a single screenshot where the page background extends to row 0 (no app bar),
/// checks if rows `0..60` contain an isolated phone status bar followed by >=24 empty page-bg rows.
fn detect_single_status_bar_rows(img: &RgbImage, bg: [u8; 3]) -> u32 {
    let w = img.width() as usize;
    let h = img.height() as usize;
    if w == 0 || h < 200 {
        return 0;
    }
    let raw = img.as_raw();
    let stride = w * 3;
    let scan_limit = (h / 12).min(90);

    let mut last_active_row = None;
    for y in 0..scan_limit {
        let row = &raw[y * stride..y * stride + stride];
        let mut non_bg_cnt = 0usize;
        for x in (0..w).step_by(2) {
            let p = x * 3;
            let d = row[p]
                .abs_diff(bg[0])
                .max(row[p + 1].abs_diff(bg[1]))
                .max(row[p + 2].abs_diff(bg[2]));
            if d > 25 {
                non_bg_cnt += 1;
            }
        }
        if non_bg_cnt >= 4 {
            last_active_row = Some(y);
        } else if let Some(last) = last_active_row {
            // Check for at least 20 clean blank bg rows after status bar
            let clean_end = (y + 20).min(h);
            let mut all_clean = true;
            for cy in y..clean_end {
                let crow = &raw[cy * stride..cy * stride + stride];
                let mut cnt = 0usize;
                for x in (0..w).step_by(4) {
                    let p = x * 3;
                    let d = crow[p]
                        .abs_diff(bg[0])
                        .max(crow[p + 1].abs_diff(bg[1]))
                        .max(crow[p + 2].abs_diff(bg[2]));
                    if d > 20 {
                        cnt += 1;
                    }
                }
                if cnt >= 3 {
                    all_clean = false;
                    break;
                }
            }
            if all_clean && last >= 10 {
                return (last + 4) as u32;
            }
        }
    }
    0
}

/// Detects occlusion rectangles (floating buttons, scroll thumbs, and cross-image static nav overlays)
/// inside each image's active crop.
pub fn detect_occlusions(images: &[&RgbImage], active_crops: &[Rect]) -> Vec<Vec<Rect>> {
    let mut all_occlusions: Vec<Vec<Rect>> = vec![Vec::new(); images.len()];

    // 1. Cross-image static nav icons in the bottom 12% across same-size groups
    let mut groups: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, im) in images.iter().enumerate() {
        groups.entry((im.width(), im.height())).or_default().push(i);
    }

    for ((w, h), idxs) in groups {
        if idxs.len() < 2 || w == 0 || h < 100 {
            continue;
        }
        let group_imgs: Vec<&RgbImage> = idxs.iter().map(|&i| images[i]).collect();
        let static_nav = detect_static_bottom_nav_icons(&group_imgs);
        for &idx in &idxs {
            let crop = active_crops[idx];
            for r in &static_nav {
                if r.intersects(&crop) {
                    all_occlusions[idx].push(*r);
                }
            }
        }
    }

    // 2. Per-image solid floating buttons & scroll thumbs inside active crop
    for (idx, im) in images.iter().enumerate() {
        let crop = active_crops[idx];
        let bg = dominant_page_bg(im);
        let blobs = extract_solid_blobs(im, crop, bg);
        for b in blobs {
            if is_floating_ui_blob(&b, im.width() as f32, crop) {
                if !all_occlusions[idx].iter().any(|r| r.intersects(&b.rect)) {
                    all_occlusions[idx].push(b.rect);
                }
            }
        }
    }

    all_occlusions
}

/// Detects non-text diagram/picture areas inside `active_crop` that do not overlap floating UI.
pub fn detect_diagrams(img: &RgbImage, active_crop: Rect, occlusions: &[Rect]) -> Vec<Rect> {
    let bg = dominant_page_bg(img);
    let blobs = extract_solid_blobs(img, active_crop, bg);
    let img_w = img.width() as f32;
    let img_h = img.height() as f32;

    let mut diagrams = Vec::new();
    for b in blobs {
        if is_page_break_bar(&b.rect, img_w) {
            continue;
        }
        if is_floating_ui_blob(&b, img_w, active_crop) {
            continue;
        }
        if occlusions.iter().any(|occ| {
            let inter = occ.intersection_area(&b.rect);
            b.rect.area() > 0.0 && inter > 0.40 * b.rect.area()
        }) {
            continue;
        }
        // Ignore non-chromatic nav-bar artifacts near bottom edge unless colorful (like green diagrams)
        if b.rect.y >= img_h - 85.0 && b.chromatic_frac < 0.15 {
            continue;
        }
        if b.rect.width >= 80.0
            && b.rect.height >= 40.0
            && b.rect.area() >= 4000.0
            && b.fill_ratio >= 0.42
        {
            let refined = refine_diagram_rect(img, b.rect, bg, b.chromatic_frac >= 0.15);
            if refined.width >= 80.0 && refined.height >= 35.0 {
                diagrams.push(refined);
            }
        }
    }

    diagrams
}

/// Finds the largest contiguous vertical band of solid rows inside `rect`, splitting across
/// horizontal gaps (`>= 2` rows with low fill) so a touching heading like `VOGRALIKOVA VERIGA`
/// above a diagram is never swallowed into the picture box.
fn refine_diagram_rect(img: &RgbImage, rect: Rect, bg: [u8; 3], _is_chromatic: bool) -> Rect {
    let w = img.width() as usize;
    let h = img.height() as usize;
    let x0 = (rect.x.floor() as usize).min(w.saturating_sub(1));
    let x1 = (rect.right().ceil() as usize).clamp(x0 + 1, w);
    let y0 = (rect.y.floor() as usize).min(h.saturating_sub(1));
    let y1 = (rect.bottom().ceil() as usize).clamp(y0 + 1, h);
    let rw = (x1 - x0).max(1);

    let mut solid_row = Vec::with_capacity(y1 - y0);
    for y in y0..y1 {
        let mut non_bg = 0usize;
        for x in x0..x1 {
            let p = img.get_pixel(x as u32, y as u32).0;
            let d = p[0]
                .abs_diff(bg[0])
                .max(p[1].abs_diff(bg[1]))
                .max(p[2].abs_diff(bg[2]));
            if d > 18 {
                non_bg += 1;
            }
        }
        solid_row.push(non_bg as f32 / rw as f32 >= 0.48);
    }

    // Group contiguous `true` runs (bridging a single 1-row dip, splitting on >= 2 false rows)
    let mut best_start = 0usize;
    let mut best_len = 0usize;
    let mut cur_start: Option<usize> = None;
    let mut false_streak = 0usize;
    let mut last_true = 0usize;

    for (i, &ok) in solid_row.iter().enumerate() {
        if ok {
            if cur_start.is_none() {
                cur_start = Some(i);
            }
            false_streak = 0;
            last_true = i;
        } else if cur_start.is_some() {
            false_streak += 1;
            if false_streak >= 2 {
                let s = cur_start.take().unwrap();
                let len = last_true - s + 1;
                if len > best_len {
                    best_len = len;
                    best_start = s;
                }
            }
        }
    }
    if let Some(s) = cur_start {
        let len = last_true - s + 1;
        if len > best_len {
            best_len = len;
            best_start = s;
        }
    }

    if best_len == 0 {
        return rect;
    }
    Rect {
        x: x0 as f32,
        y: (y0 + best_start) as f32,
        width: (x1 - x0) as f32,
        height: best_len as f32,
    }
}

#[derive(Debug, Clone)]
struct SolidBlob {
    rect: Rect,
    fill_ratio: f32,
    chromatic_frac: f32,
}

fn is_page_break_bar(r: &Rect, img_w: f32) -> bool {
    r.width > img_w * 0.80 && r.height < 120.0
}

fn is_floating_ui_blob(b: &SolidBlob, img_w: f32, crop: Rect) -> bool {
    if is_page_break_bar(&b.rect, img_w) {
        return false;
    }
    let near_right = b.rect.right() >= crop.right().min(img_w) - 75.0;
    near_right
        && b.rect.width >= 25.0
        && b.rect.height >= 25.0
        && b.rect.width <= 165.0
        && b.rect.height <= 165.0
        && b.fill_ratio >= 0.45
}

fn extract_solid_blobs(img: &RgbImage, crop: Rect, bg: [u8; 3]) -> Vec<SolidBlob> {
    let img_w = img.width() as usize;
    let img_h = img.height() as usize;
    if img_w == 0 || img_h == 0 {
        return Vec::new();
    }

    let x0 = (crop.x.floor() as usize).min(img_w.saturating_sub(1));
    let y0 = (crop.y.floor() as usize).min(img_h.saturating_sub(1));
    let x1 = (crop.right().ceil() as usize).clamp(x0 + 1, img_w);
    let y1 = (crop.bottom().ceil() as usize).clamp(y0 + 1, img_h);
    let rw = x1 - x0;
    let rh = y1 - y0;
    if rw < 10 || rh < 10 {
        return Vec::new();
    }

    let raw = img.as_raw();
    let stride = img_w * 3;
    let mut non_bg = vec![0u8; rw * rh];
    for ry in 0..rh {
        let src_row = (y0 + ry) * stride;
        let dst_row = ry * rw;
        for rx in 0..rw {
            let p = src_row + (x0 + rx) * 3;
            let d = raw[p]
                .abs_diff(bg[0])
                .max(raw[p + 1].abs_diff(bg[1]))
                .max(raw[p + 2].abs_diff(bg[2]));
            if d > 16 {
                non_bg[dst_row + rx] = 1;
            }
        }
    }

    // 7x7 erosion removes all thin text strokes and page-break hairlines
    let eroded = box_erode(&non_bg, rw, rh, 3);
    // 5x5 dilation recovers solid boundaries without swallowing adjacent headings
    let mut recovered = box_dilate(&eroded, rw, rh, 2);

    // Extract 8-connected components
    let mut blobs = Vec::new();
    let mut stack = Vec::new();
    for sy in 0..rh {
        for sx in 0..rw {
            let start = sy * rw + sx;
            if recovered[start] == 0 {
                continue;
            }
            recovered[start] = 0;
            stack.push((sx, sy));
            let (mut min_x, mut max_x) = (sx, sx);
            let (mut min_y, mut max_y) = (sy, sy);

            while let Some((x, y)) = stack.pop() {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);

                let nx0 = x.saturating_sub(1);
                let nx1 = (x + 1).min(rw - 1);
                let ny0 = y.saturating_sub(1);
                let ny1 = (y + 1).min(rh - 1);
                for ny in ny0..=ny1 {
                    let row = ny * rw;
                    for nx in nx0..=nx1 {
                        let idx = row + nx;
                        if recovered[idx] != 0 {
                            recovered[idx] = 0;
                            stack.push((nx, ny));
                        }
                    }
                }
            }

            let bw = max_x - min_x + 1;
            let bh = max_y - min_y + 1;
            if bw < 25 || bh < 25 {
                continue;
            }

            // Compute actual non-bg fill ratio and chromatic pixel fraction inside bbox
            let mut non_bg_px = 0usize;
            let mut chroma_px = 0usize;
            for py in min_y..=max_y {
                let srow = (y0 + py) * stride;
                let nrow = py * rw;
                for px in min_x..=max_x {
                    if non_bg[nrow + px] != 0 {
                        non_bg_px += 1;
                        let p = srow + (x0 + px) * 3;
                        let max_c = raw[p].max(raw[p + 1]).max(raw[p + 2]);
                        let min_c = raw[p].min(raw[p + 1]).min(raw[p + 2]);
                        if max_c.saturating_sub(min_c) >= 25 {
                            chroma_px += 1;
                        }
                    }
                }
            }

            let area = (bw * bh) as f32;
            blobs.push(SolidBlob {
                rect: Rect {
                    x: (x0 + min_x) as f32,
                    y: (y0 + min_y) as f32,
                    width: bw as f32,
                    height: bh as f32,
                },
                fill_ratio: non_bg_px as f32 / area,
                chromatic_frac: chroma_px as f32 / area,
            });
        }
    }

    blobs
}

fn box_erode(src: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    // Prefix sum for O(W*H) box erosion
    let mut integral = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row_sum = 0u32;
        for x in 0..w {
            row_sum += src[y * w + x] as u32;
            integral[(y + 1) * (w + 1) + (x + 1)] = integral[y * (w + 1) + (x + 1)] + row_sum;
        }
    }

    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let expected = ((x1 - x0 + 1) * (y1 - y0 + 1)) as u32;
            let sum = integral[(y1 + 1) * (w + 1) + (x1 + 1)]
                + integral[y0 * (w + 1) + x0]
                - integral[y0 * (w + 1) + (x1 + 1)]
                - integral[(y1 + 1) * (w + 1) + x0];
            if sum == expected {
                out[y * w + x] = 1;
            }
        }
    }
    out
}

fn box_dilate(src: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    let mut integral = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row_sum = 0u32;
        for x in 0..w {
            row_sum += src[y * w + x] as u32;
            integral[(y + 1) * (w + 1) + (x + 1)] = integral[y * (w + 1) + (x + 1)] + row_sum;
        }
    }

    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let sum = integral[(y1 + 1) * (w + 1) + (x1 + 1)]
                + integral[y0 * (w + 1) + x0]
                - integral[y0 * (w + 1) + (x1 + 1)]
                - integral[(y1 + 1) * (w + 1) + x0];
            if sum > 0 {
                out[y * w + x] = 1;
            }
        }
    }
    out
}

/// Detects static bright navigation icons in the bottom 12% across same-size images.
fn detect_static_bottom_nav_icons(imgs: &[&RgbImage]) -> Vec<Rect> {
    let w = imgs[0].width() as usize;
    let h = imgs[0].height() as usize;
    let y0 = (h as f32 * 0.88) as usize;
    let rh = h.saturating_sub(y0);
    if w == 0 || rh < 10 {
        return Vec::new();
    }

    let mut mask = vec![0u8; w * rh];
    let mut vals = Vec::with_capacity(imgs.len());
    for ry in 0..rh {
        let y = (y0 + ry) as u32;
        for x in 0..w {
            vals.clear();
            let mut sum_lum = 0u32;
            for im in imgs {
                let p = im.get_pixel(x as u32, y).0;
                let max_c = p[0].max(p[1]).max(p[2]);
                vals.push(max_c);
                sum_lum += max_c as u32;
            }
            vals.sort_unstable();
            let med = vals[vals.len() / 2];
            if med <= 55 {
                continue;
            }
            let mad: f32 = vals
                .iter()
                .map(|&v| v.abs_diff(med) as f32)
                .sum::<f32>()
                / vals.len() as f32;
            if mad < 15.0 && (sum_lum / vals.len() as u32) > 55 {
                mask[ry * w + x] = 1;
            }
        }
    }

    let mut closed = box_dilate(&mask, w, rh, 4);
    let mut stack = Vec::new();
    let mut rects = Vec::new();
    for sy in 0..rh {
        for sx in 0..w {
            let start = sy * w + sx;
            if closed[start] == 0 {
                continue;
            }
            closed[start] = 0;
            stack.push((sx, sy));
            let (mut min_x, mut max_x) = (sx, sx);
            let (mut min_y, mut max_y) = (sy, sy);
            let mut area = 0usize;

            while let Some((x, y)) = stack.pop() {
                area += 1;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                let nx0 = x.saturating_sub(1);
                let nx1 = (x + 1).min(w - 1);
                let ny0 = y.saturating_sub(1);
                let ny1 = (y + 1).min(rh - 1);
                for ny in ny0..=ny1 {
                    for nx in nx0..=nx1 {
                        let idx = ny * w + nx;
                        if closed[idx] != 0 {
                            closed[idx] = 0;
                            stack.push((nx, ny));
                        }
                    }
                }
            }

            let bw = max_x - min_x + 1;
            let bh = max_y - min_y + 1;
            // Nav icons are compact buttons (not full-width background bars)
            if area >= 120 && bw >= 16 && bh >= 16 && bw <= 80 && bh <= 80 {
                rects.push(Rect {
                    x: min_x as f32,
                    y: (y0 + min_y) as f32,
                    width: bw as f32,
                    height: bh as f32,
                });
            }
        }
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ImageStatus;
    use image::Rgb;

    #[test]
    fn dark_mode_detected_from_median_luminance() {
        let dark = RgbImage::from_pixel(100, 100, Rgb([10, 10, 12]));
        let light = RgbImage::from_pixel(100, 100, Rgb([245, 245, 245]));
        let r = Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        };
        assert!(detect_dark_mode(&dark, r));
        assert!(!detect_dark_mode(&light, r));
    }

    #[test]
    fn manual_crop_wins_and_applies_only_to_same_size() {
        let mk = |id: &str, w: u32, h: u32| ImageEntry {
            id: id.to_string(),
            path: format!("{id}.png"),
            order: 0,
            width: w,
            height: h,
            suggested_crop: Some(Rect {
                x: 0.0,
                y: 50.0,
                width: w as f32,
                height: (h - 50) as f32,
            }),
            manual_crop: None,
            page_rect: None,
            occlusions: Vec::new(),
            dark_mode: true,
            status: ImageStatus::Done,
        };

        let mut entries = vec![mk("a", 720, 1600), mk("b", 720, 1600), mk("c", 1080, 2400)];
        let custom = Rect {
            x: 10.0,
            y: 200.0,
            width: 700.0,
            height: 1200.0,
        };
        apply_crop_to_same_size(&mut entries, 0, custom);

        assert_eq!(effective_crop(&entries[0]), custom);
        assert_eq!(effective_crop(&entries[1]), custom);
        // Different resolution image keeps its own suggested crop
        assert_eq!(
            effective_crop(&entries[2]),
            entries[2].suggested_crop.unwrap()
        );
    }

    #[test]
    fn solid_blob_separates_fab_and_diagram_from_text() {
        let mut img = RgbImage::from_pixel(400, 600, Rgb([0, 0, 0]));
        // Draw thin text lines (2px tall) -> must be erased by 7x7 erosion
        for x in 40..300 {
            for y in [80, 81, 100, 101] {
                img.put_pixel(x, y, Rgb([200, 200, 200]));
            }
        }
        // Draw floating FAB near right edge
        for y in 420..500 {
            for x in 330..390 {
                img.put_pixel(x, y, Rgb([140, 90, 30]));
            }
        }
        // Draw green diagram in interior
        for y in 200..320 {
            for x in 50..200 {
                img.put_pixel(x, y, Rgb([20, 160, 30]));
            }
        }

        let crop = Rect {
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 600.0,
        };
        let occ = detect_occlusions(&[&img], &[crop]);
        assert_eq!(occ[0].len(), 1);
        assert!(occ[0][0].x >= 325.0);

        let diagrams = detect_diagrams(&img, crop, &occ[0]);
        assert_eq!(diagrams.len(), 1);
        assert!(diagrams[0].x >= 45.0 && diagrams[0].right() <= 205.0);
        assert!(diagrams[0].y >= 195.0 && diagrams[0].bottom() <= 325.0);
    }
}
