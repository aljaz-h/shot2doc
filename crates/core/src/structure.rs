use image::RgbImage;

use crate::{
    layout::dominant_page_bg,
    model::{
        Block, BlockKind, ImageEntry, Issue, IssueKind, IssueState, Line, Quad, Rect, Run,
        SourceRef,
    },
    spell::{SpellChecker, is_known_abbreviation, trim_word_punct},
};

/// Output of structuring a single screenshot before cross-screenshot joining.
#[derive(Debug, Clone)]
pub struct StructuredPage {
    pub image_id: String,
    pub lines: Vec<Line>,
    pub blocks: Vec<Block>,
    pub issues: Vec<Issue>,
    pub diagram_rects: Vec<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CutReason {
    Occlusion,
    CropEdge,
    BehindChrome,
}

/// Rebuilds structured blocks (`Title`, `Subtitle`, `Heading`, `Bullet`, `Paragraph`, `Picture`)
/// and `Issue` marks (`CutOff`, `Unsure`) for a single screenshot.
pub fn structure_page(
    entry: &ImageEntry,
    orig_img: &RgbImage,
    raw_lines: &[Line],
    active_crop: Rect,
    is_manual_crop: bool,
    occlusions: &[Rect],
    diagram_rects: &[Rect],
    is_first_page: bool,
    spell: Option<&dyn SpellChecker>,
) -> StructuredPage {
    let img_w = entry.width as f32;

    let inside_lines: Vec<Line> = raw_lines
        .iter()
        .filter(|l| line_inside_crop(&l.r#box, active_crop))
        .cloned()
        .collect();
    let median_h = median_height(&inside_lines)
        .or_else(|| median_height(raw_lines))
        .unwrap_or(17.0);

    // 1. Filter lines: drop what user manually cropped away; always drop phone status-bar clock/
    //    battery/signal icons; for automatic crops, keep real text behind top/bottom bars as
    //    uncertain cut-off lines.
    let img_h = entry.height as f32;
    let mut lines: Vec<Line> = Vec::with_capacity(raw_lines.len());
    for l in raw_lines {
        if line_inside_any_rect(&l.r#box, diagram_rects, 0.45) {
            continue;
        }
        if line_mostly_covered_by_small_ui(&l.r#box, occlusions) {
            continue;
        }
        if is_top_status_bar_icon(l, img_w, img_h) {
            continue;
        }
        let in_crop = line_inside_crop(&l.r#box, active_crop);
        if in_crop {
            let mut copy = l.clone();
            copy.behind_chrome = false;
            lines.push(copy);
        } else if !is_manual_crop && !is_phone_chrome_line(l, active_crop, img_w, median_h) {
            let mut copy = l.clone();
            copy.behind_chrome = true;
            copy.cut_off = true;
            lines.push(copy);
        }
    }

    // 2. Join fragments on the same baseline (e.g. standalone `→` + text, or icon-split lines)
    lines = join_baseline_fragments(lines);

    // 3. Detect cut-off lines (§5.6)
    let mut cut_reasons: Vec<Option<CutReason>> = vec![None; lines.len()];
    for (i, line) in lines.iter_mut().enumerate() {
        let reason = if line.behind_chrome {
            Some(CutReason::BehindChrome)
        } else {
            detect_line_cut_reason(&line.r#box, active_crop, occlusions, median_h)
        };
        line.cut_off = reason.is_some();
        cut_reasons[i] = reason;
    }

    // 4. Detect bullets (explicit prefix, indent-inferred `→`, pixel dot in left gutter,
    //    and neighbour-indent inference)
    let bg = dominant_page_bg(orig_img);
    let max_right = lines
        .iter()
        .map(|l| l.r#box.right())
        .fold(0.0f32, f32::max);
    let heading_margin_est = estimate_heading_margin_prelim(&lines, img_w);
    let bullet_flags = detect_bullets(&lines, orig_img, bg, heading_margin_est, max_right);

    // 5. Estimate heading margin cleanly excluding bullets
    let heading_margin = estimate_heading_margin(&lines, img_w, &bullet_flags);

    // 6. Classify lines into Blocks (and interleave diagram placeholders)
    let mut blocks: Vec<Block> = Vec::new();
    let mut issues: Vec<Issue> = Vec::new();
    let mut line_meta: Vec<LineBlockMeta> = Vec::new();

    let mut diag_idx = 0usize;
    let mut sorted_diags = diagram_rects.to_vec();
    sorted_diags.sort_by(|a, b| a.y.total_cmp(&b.y));

    for (i, line) in lines.iter().enumerate() {
        while diag_idx < sorted_diags.len() && sorted_diags[diag_idx].y < line.r#box.y {
            let drect = sorted_diags[diag_idx];
            blocks.push(make_picture_block(&entry.id, blocks.len(), drect));
            diag_idx += 1;
        }

        let is_bullet = bullet_flags[i];
        let trimmed = line.text.trim();
        let (bullet_prefix_stripped, clean_text) = if is_bullet {
            strip_bullet_prefix(trimmed)
        } else {
            (false, trimmed)
        };
        let text_start_x = if is_bullet && !bullet_prefix_stripped {
            line.r#box.x
        } else if is_bullet {
            line.r#box.x + 18.0
        } else {
            line.r#box.x
        };

        // Check centered Title / Subtitle / Level-1 Heading (must have symmetric left/right margins
        // and sit clearly right of the bullet-wrap column)
        let left_margin = line.r#box.x - active_crop.x;
        let right_margin = active_crop.right() - line.r#box.right();
        let is_centered = !line.behind_chrome
            && (line.r#box.center_x() - img_w * 0.5).abs() <= img_w * 0.08
            && (left_margin - right_margin).abs() <= img_w * 0.04
            && left_margin >= heading_margin + 44.0
            && line.r#box.width < img_w * 0.70;
        let is_tall = line.r#box.height >= median_h * 1.12;

        if is_centered && (is_tall || (is_first_page && blocks.len() <= 1 && !is_bullet)) {
            let kind = if is_first_page && blocks.is_empty() {
                BlockKind::Title
            } else if is_first_page
                && blocks.len() == 1
                && blocks[0].kind == BlockKind::Title
            {
                BlockKind::Subtitle
            } else {
                BlockKind::Heading
            };
            let level = match kind {
                BlockKind::Title | BlockKind::Subtitle => 0,
                _ => 1,
            };
            let blk = make_text_block(&entry.id, blocks.len(), kind, level, clean_text, line);
            record_line_issues(&blk.id, 0, line, cut_reasons[i], spell, &mut issues);
            blocks.push(blk);
            line_meta.push(LineBlockMeta {
                block_idx: blocks.len() - 1,
                last_box: line.r#box,
                bullet_x: None,
                text_x: line.r#box.x,
            });
            continue;
        }

        // Check left-aligned Section Heading
        if !is_bullet
            && !line.behind_chrome
            && (line.r#box.x - heading_margin).abs() <= 14.0
            && looks_like_heading(clean_text, line.r#box.height, median_h)
        {
            let blk = make_text_block(
                &entry.id,
                blocks.len(),
                BlockKind::Heading,
                2,
                clean_text,
                line,
            );
            record_line_issues(&blk.id, 0, line, cut_reasons[i], spell, &mut issues);
            blocks.push(blk);
            line_meta.push(LineBlockMeta {
                block_idx: blocks.len() - 1,
                last_box: line.r#box,
                bullet_x: None,
                text_x: line.r#box.x,
            });
            continue;
        }

        // Check Bullet
        if is_bullet {
            let blk = make_text_block(
                &entry.id,
                blocks.len(),
                BlockKind::Bullet,
                0,
                clean_text,
                line,
            );
            record_line_issues(&blk.id, 0, line, cut_reasons[i], spell, &mut issues);
            blocks.push(blk);
            line_meta.push(LineBlockMeta {
                block_idx: blocks.len() - 1,
                last_box: line.r#box,
                bullet_x: Some(line.r#box.x),
                text_x: text_start_x,
            });
            continue;
        }

        // Check wrapped continuation of previous Bullet or Paragraph
        if let Some(prev_meta) = line_meta.last().cloned() {
            let prev_blk = &blocks[prev_meta.block_idx];
            let vgap = line.r#box.y - prev_meta.last_box.bottom();
            let same_para_gap = vgap >= -6.0 && vgap <= median_h * 0.65;
            let aligned_with_bullet_wrap = prev_blk.kind == BlockKind::Bullet
                && (line.r#box.x >= prev_meta.bullet_x.unwrap_or(0.0) + 12.0
                    || (line.r#box.x - prev_meta.text_x).abs() <= 10.0);
            let aligned_with_para = prev_blk.kind == BlockKind::Paragraph
                && (line.r#box.x - prev_meta.text_x).abs() <= 10.0
                && prev_meta.last_box.right() >= max_right * 0.72;

            if same_para_gap && (aligned_with_bullet_wrap || aligned_with_para) {
                let b_idx = prev_meta.block_idx;
                let prev_len = blocks[b_idx].runs[0].text.len();
                let joined_offset = append_wrapped_line(&mut blocks[b_idx], clean_text, line);
                let blk_id = blocks[b_idx].id.clone();
                record_line_issues(
                    &blk_id,
                    prev_len + joined_offset,
                    line,
                    cut_reasons[i],
                    spell,
                    &mut issues,
                );
                line_meta.push(LineBlockMeta {
                    block_idx: b_idx,
                    last_box: line.r#box,
                    bullet_x: prev_meta.bullet_x,
                    text_x: prev_meta.text_x,
                });
                continue;
            }
        }

        // Default: Paragraph
        let blk = make_text_block(
            &entry.id,
            blocks.len(),
            BlockKind::Paragraph,
            0,
            clean_text,
            line,
        );
        record_line_issues(&blk.id, 0, line, cut_reasons[i], spell, &mut issues);
        blocks.push(blk);
        line_meta.push(LineBlockMeta {
            block_idx: blocks.len() - 1,
            last_box: line.r#box,
            bullet_x: None,
            text_x: line.r#box.x,
        });
    }

    while diag_idx < sorted_diags.len() {
        let drect = sorted_diags[diag_idx];
        blocks.push(make_picture_block(&entry.id, blocks.len(), drect));
        diag_idx += 1;
    }

    // Fix #5: Mark (never silently fix) a full stop followed by a lowercase word
    for blk in &blocks {
        if blk.kind != BlockKind::Picture {
            let full_text: String = blk.runs.iter().map(|r| r.text.as_str()).collect();
            mark_period_before_lowercase(&blk.id, &full_text, &mut issues);
        }
    }

    StructuredPage {
        image_id: entry.id.clone(),
        lines,
        blocks,
        issues,
        diagram_rects: sorted_diags,
    }
}

#[derive(Debug, Clone)]
struct LineBlockMeta {
    block_idx: usize,
    last_box: Rect,
    bullet_x: Option<f32>,
    text_x: f32,
}

fn line_inside_crop(b: &Rect, crop: Rect) -> bool {
    let cx = b.center_x();
    let cy = b.center_y();
    let center_in = cx >= crop.x && cx <= crop.right() && cy >= crop.y && cy <= crop.bottom();
    if center_in {
        return true;
    }
    let inter = b.intersection_area(&crop);
    b.area() > 0.0 && inter / b.area() >= 0.40
}

fn line_inside_any_rect(b: &Rect, rects: &[Rect], min_frac: f32) -> bool {
    let cx = b.center_x();
    let cy = b.center_y();
    rects.iter().any(|r| {
        let center_in = cx >= r.x && cx <= r.right() && cy >= r.y && cy <= r.bottom();
        let frac = if b.area() > 0.0 {
            b.intersection_area(r) / b.area()
        } else {
            0.0
        };
        center_in || frac >= min_frac
    })
}

fn line_mostly_covered_by_small_ui(b: &Rect, occlusions: &[Rect]) -> bool {
    if b.area() <= 0.0 {
        return false;
    }
    occlusions
        .iter()
        .any(|occ| b.intersection_area(occ) / b.area() >= 0.70)
}

fn is_top_status_bar_icon(l: &Line, img_w: f32, img_h: f32) -> bool {
    if l.r#box.y >= img_h * 0.05 {
        return false;
    }
    let t = l.text.trim();
    if t.is_empty() {
        return true;
    }
    let on_left = l.r#box.x < img_w * 0.25;
    let on_right = l.r#box.x > img_w * 0.55 || l.r#box.right() > img_w * 0.72;
    let tokens: Vec<&str> = t.split_whitespace().collect();
    if tokens.is_empty() || tokens.len() > 3 {
        return false;
    }
    let is_clock = tokens.len() == 1
        && t.len() <= 5
        && t.contains(':')
        && t.chars().all(|c| c.is_ascii_digit() || c == ':')
        && on_left;
    let all_right_status = on_right
        && tokens.iter().all(|tok| {
            let clean = tok.trim_end_matches('%');
            let is_bat = !clean.is_empty() && clean.chars().all(|c| c.is_ascii_digit()) && tok.len() <= 4;
            let is_sig = matches!(
                tok.to_ascii_uppercase().as_str(),
                "5G" | "4G" | "3G" | "LTE" | "VOLTE" | "WIFI" | "WI-FI" | "EL" | "L" | "I"
            );
            is_bat || is_sig
        });
    is_clock || all_right_status
}

/// Identifies phone chrome lines outside the automatic crop (clock, battery, signal icons,
/// app-bar back title, bottom tab sheet label) so real document lines hidden behind a status
/// bar are preserved instead of dropped.
fn is_phone_chrome_line(l: &Line, active_crop: Rect, img_w: f32, median_h: f32) -> bool {
    let t = l.text.trim();
    if t.is_empty() {
        return true;
    }
    // Tall app bar title or bottom tab label (e.g. `← Infekcija`, `Zavihek 1`)
    if l.r#box.height >= median_h * 1.55 {
        return true;
    }
    if t.starts_with('←') || t.starts_with("<-") {
        return true;
    }
    let lower = t.to_lowercase();
    if lower.starts_with("zavihek") || lower.starts_with("tab ") {
        return true;
    }
    // Status bar icons / clock / battery in top 6% of image
    if l.r#box.y < active_crop.y {
        let is_clock = t.len() <= 5
            && t.contains(':')
            && t.chars().all(|c| c.is_ascii_digit() || c == ':');
        let is_battery = t.trim_end_matches('%').chars().all(|c| c.is_ascii_digit()) && t.len() <= 4;
        let is_status_tag = matches!(
            t.to_ascii_uppercase().as_str(),
            "5G" | "4G" | "3G" | "LTE" | "VOLTE" | "WIFI" | "WI-FI" | "EL"
        );
        if is_clock || is_battery || is_status_tag {
            return true;
        }
    }
    // Tiny icon/noise fragments (fewer than 2 words and shorter than 10 chars)
    let words = t.split_whitespace().count();
    if words < 2 && t.chars().count() < 10 {
        return true;
    }
    // Must sit within plausible document horizontal bounds
    l.r#box.x < 55.0 || l.r#box.right() > img_w - 40.0
}

/// Joins fragments on the same baseline (e.g., standalone `→` + text, or nav-icon-split lines).
fn join_baseline_fragments(mut lines: Vec<Line>) -> Vec<Line> {
    if lines.len() <= 1 {
        return lines;
    }
    lines.sort_by(|a, b| a.r#box.center_y().total_cmp(&b.r#box.center_y()));

    let mut rows: Vec<Vec<Line>> = Vec::new();
    for line in lines {
        let cy = line.r#box.center_y();
        let h = line.r#box.height.max(1.0);
        if let Some(last_row) = rows.last_mut() {
            let ref_cy = last_row[0].r#box.center_y();
            let ref_h = last_row[0].r#box.height.max(1.0);
            if (cy - ref_cy).abs() <= 0.48 * h.min(ref_h) {
                last_row.push(line);
                continue;
            }
        }
        rows.push(vec![line]);
    }

    let mut out: Vec<Line> = Vec::new();
    for mut row in rows {
        row.sort_by(|a, b| a.r#box.x.total_cmp(&b.r#box.x));
        for cur in row {
            let should_merge = if let Some(prev) = out.last() {
                let cy_diff = (prev.r#box.center_y() - cur.r#box.center_y()).abs();
                let min_h = prev.r#box.height.min(cur.r#box.height).max(1.0);
                let same_row = cy_diff <= 0.48 * min_h;
                let h_gap = cur.r#box.x - prev.r#box.right();
                same_row && cur.r#box.x >= prev.r#box.x - 4.0 && h_gap <= 90.0
            } else {
                false
            };

            if should_merge {
                let prev = out.last_mut().unwrap();
                let gap = cur.r#box.x - prev.r#box.right();
                let sep = if prev.text.trim() == "→" || gap > 3.0 {
                    " "
                } else {
                    ""
                };
                let prev_len = prev.text.len();
                let prefix_len = prev_len + sep.len();
                prev.text.push_str(sep);
                prev.text.push_str(cur.text.trim_start());

                if prev.unrestricted_text.is_some() || cur.unrestricted_text.is_some() {
                    let p_u = prev
                        .unrestricted_text
                        .clone()
                        .unwrap_or_else(|| prev.text[..prev_len].to_string());
                    let c_u = cur.unrestricted_text.unwrap_or_else(|| cur.text.clone());
                    prev.unrestricted_text = Some(format!("{p_u}{sep}{}", c_u.trim_start()));
                }
                for mut d in cur.charset_alternatives {
                    d.word_range[0] += prefix_len;
                    d.word_range[1] += prefix_len;
                    prev.charset_alternatives.push(d);
                }

                let min_x = prev.r#box.x.min(cur.r#box.x);
                let min_y = prev.r#box.y.min(cur.r#box.y);
                let max_x = prev.r#box.right().max(cur.r#box.right());
                let max_y = prev.r#box.bottom().max(cur.r#box.bottom());
                prev.r#box = Rect {
                    x: min_x,
                    y: min_y,
                    width: max_x - min_x,
                    height: max_y - min_y,
                };
                prev.quad = rect_to_quad(prev.r#box);
                let n_prev = prev.char_scores.len() as f32;
                let n_cur = cur.char_scores.len() as f32;
                if n_prev + n_cur > 0.0 {
                    prev.score = (prev.score * n_prev + cur.score * n_cur) / (n_prev + n_cur);
                }
                prev.char_scores.extend(cur.char_scores);
                prev.char_spans.extend(cur.char_spans);
                prev.cut_off |= cur.cut_off;
                prev.behind_chrome |= cur.behind_chrome;
            } else {
                out.push(cur);
            }
        }
    }
    out
}

fn rect_to_quad(r: Rect) -> Quad {
    [
        [r.x, r.y],
        [r.right(), r.y],
        [r.right(), r.bottom()],
        [r.x, r.bottom()],
    ]
}

fn median_height(lines: &[Line]) -> Option<f32> {
    if lines.is_empty() {
        return None;
    }
    let mut hs: Vec<f32> = lines.iter().map(|l| l.r#box.height).collect();
    hs.sort_by(|a, b| a.total_cmp(b));
    Some(hs[hs.len() / 2])
}

fn detect_line_cut_reason(
    b: &Rect,
    crop: Rect,
    occlusions: &[Rect],
    median_h: f32,
) -> Option<CutReason> {
    for occ in occlusions {
        let y_overlap = b.bottom().min(occ.bottom()) - b.y.max(occ.y);
        let min_h = b.height.min(occ.height).max(1.0);
        if y_overlap > 0.25 * min_h && b.x <= occ.right() + 8.0 && b.right() >= occ.x - 8.0 {
            return Some(CutReason::Occlusion);
        }
    }

    if b.y <= crop.y + 4.0
        || b.bottom() >= crop.bottom() - 4.0
        || b.x <= crop.x + 4.0
        || b.right() >= crop.right() - 4.0
    {
        return Some(CutReason::CropEdge);
    }

    if b.height < 0.70 * median_h {
        let near_edge = (b.y - crop.y) <= 20.0 || (crop.bottom() - b.bottom()) <= 20.0;
        if near_edge {
            return Some(CutReason::CropEdge);
        }
    }

    None
}

fn starts_with_bullet_char(s: &str) -> bool {
    let t = s.trim_start();
    t.starts_with('→')
        || t.starts_with('•')
        || t.starts_with('·')
        || t.starts_with('▪')
        || t.starts_with('○')
        || t.starts_with('●')
        || t.starts_with("- ")
        || t.starts_with("– ")
        || t.starts_with("* ")
}

fn strip_bullet_prefix(s: &str) -> (bool, &str) {
    let t = s.trim_start();
    for pat in ['→', '•', '·', '▪', '○', '●'] {
        if let Some(rest) = t.strip_prefix(pat) {
            return (true, rest.trim_start());
        }
    }
    for pat in ["- ", "– ", "* "] {
        if let Some(rest) = t.strip_prefix(pat) {
            return (true, rest.trim_start());
        }
    }
    (false, t)
}

fn detect_bullets(
    lines: &[Line],
    orig_img: &RgbImage,
    bg: [u8; 3],
    heading_margin: f32,
    max_right: f32,
) -> Vec<bool> {
    let explicit: Vec<bool> = lines
        .iter()
        .map(|l| starts_with_bullet_char(&l.text))
        .collect();
    let mut is_bullet = explicit.clone();

    let bullet_xs: Vec<f32> = lines
        .iter()
        .zip(explicit.iter())
        .filter(|(_, is_b)| **is_b)
        .map(|(l, _)| l.r#box.x)
        .collect();

    // Pass 1: explicit prefix, arrow-column alignment, or pixel dot in left gutter
    for (i, line) in lines.iter().enumerate() {
        if is_bullet[i] {
            continue;
        }
        let aligned_with_arrow = !bullet_xs.is_empty()
            && bullet_xs.iter().any(|&bx| (line.r#box.x - bx).abs() <= 7.0)
            && !looks_like_heading(line.text.trim(), line.r#box.height, 17.0);

        if aligned_with_arrow || has_left_gutter_bullet_dot(orig_img, &line.r#box, bg) {
            is_bullet[i] = true;
        }
    }

    // Pass 2 (Fix #6): infer missing bullets from indent & neighbouring bullets when the
    // preceding line ended short (not a wrapped continuation) or was a heading.
    let mut inferred = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if is_bullet[i] {
            continue;
        }
        let t = line.text.trim();
        if (line.r#box.x - heading_margin).abs() <= 14.0
            && looks_like_heading(t, line.r#box.height, 17.0)
        {
            continue;
        }
        // Check if this line sits at the text-indent of a nearby detected bullet
        let has_nearby_bullet_at_indent = lines.iter().enumerate().any(|(j, other)| {
            if j == i || !is_bullet[j] {
                return false;
            }
            if (other.r#box.y - line.r#box.y).abs() > 160.0 {
                return false;
            }
            let (stripped, _) = strip_bullet_prefix(other.text.trim());
            let other_text_x = if stripped {
                other.r#box.x + 18.0
            } else {
                other.r#box.x
            };
            (line.r#box.x - other_text_x).abs() <= 8.0
        });
        if !has_nearby_bullet_at_indent {
            continue;
        }
        let prev_allows_new_bullet = if i == 0 {
            true
        } else {
            let prev = &lines[i - 1];
            let prev_is_heading = (prev.r#box.x - heading_margin).abs() <= 14.0
                && looks_like_heading(prev.text.trim(), prev.r#box.height, 17.0);
            let prev_short = prev.r#box.right() < max_right * 0.78;
            let prev_ends_list_punct = prev.text.trim_end().ends_with(':')
                || prev.text.trim_end().ends_with(',')
                || prev.text.trim_end().ends_with('.');
            prev_is_heading || prev_short || (prev_ends_list_punct && prev.r#box.right() < max_right * 0.88)
        };
        if prev_allows_new_bullet {
            inferred.push(i);
        }
    }
    for i in inferred {
        is_bullet[i] = true;
    }

    is_bullet
}

fn has_left_gutter_bullet_dot(img: &RgbImage, b: &Rect, bg: [u8; 3]) -> bool {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let gx0 = (b.x.round() as i32 - 30).max(0);
    let gx1 = (b.x.round() as i32 - 4).min(w);
    let gy0 = (b.center_y().round() as i32 - 8).max(0);
    let gy1 = (b.center_y().round() as i32 + 8).min(h);
    if gx1 - gx0 < 6 || gy1 - gy0 < 6 {
        return false;
    }

    let mut min_x = gx1;
    let mut max_x = gx0;
    let mut min_y = gy1;
    let mut max_y = gy0;
    let mut count = 0i32;

    for y in gy0..gy1 {
        for x in gx0..gx1 {
            let p = img.get_pixel(x as u32, y as u32).0;
            let d = p[0]
                .abs_diff(bg[0])
                .max(p[1].abs_diff(bg[1]))
                .max(p[2].abs_diff(bg[2]));
            if d > 35 {
                count += 1;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }

    if count < 4 {
        return false;
    }
    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;
    bw <= 22 && bh <= 16 && count <= 110
}

fn estimate_heading_margin_prelim(lines: &[Line], img_w: f32) -> f32 {
    let mut xs: Vec<f32> = lines
        .iter()
        .filter(|l| {
            !starts_with_bullet_char(&l.text)
                && l.r#box.x < img_w * 0.22
                && (l.r#box.center_x() - img_w * 0.5).abs() > img_w * 0.08
        })
        .map(|l| l.r#box.x)
        .collect();
    if xs.is_empty() {
        return 84.0;
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    xs[0]
}

fn estimate_heading_margin(lines: &[Line], img_w: f32, bullet_flags: &[bool]) -> f32 {
    let mut xs: Vec<f32> = lines
        .iter()
        .zip(bullet_flags.iter())
        .filter(|(l, is_b)| {
            !**is_b
                && l.r#box.x < img_w * 0.22
                && (l.r#box.center_x() - img_w * 0.5).abs() > img_w * 0.08
        })
        .map(|(l, _)| l.r#box.x)
        .collect();
    if xs.is_empty() {
        return 84.0;
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    xs[xs.len() / 8]
}

fn looks_like_heading(text: &str, height: f32, median_h: f32) -> bool {
    let t = text.trim();
    if t.is_empty() || t.ends_with('.') {
        return false;
    }

    let prefix = t
        .split(['(', '-'])
        .next()
        .unwrap_or(t)
        .split(" ali ")
        .next()
        .unwrap_or(t)
        .trim();

    let letters: Vec<char> = prefix.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() < 3 {
        return false;
    }
    let upper = letters.iter().filter(|c| c.is_uppercase()).count();
    let ratio = upper as f32 / letters.len() as f32;
    ratio >= 0.80 || (height >= median_h * 1.15 && ratio >= 0.65)
}

fn make_text_block(
    image_id: &str,
    idx: usize,
    kind: BlockKind,
    level: u8,
    text: &str,
    line: &Line,
) -> Block {
    let mut alternatives = Vec::new();
    if let Some(u) = &line.unrestricted_text {
        alternatives.push(u.clone());
    }
    Block {
        id: format!("{image_id}-blk-{idx}"),
        kind,
        level,
        runs: vec![Run {
            text: text.to_string(),
            bold: matches!(kind, BlockKind::Title | BlockKind::Heading),
            italic: false,
            highlight: None,
            color: None,
        }],
        source_refs: vec![SourceRef {
            image_id: image_id.to_string(),
            r#box: line.r#box,
        }],
        alternatives,
        edited_by_user: false,
        cut_off: line.cut_off,
    }
}

fn make_picture_block(image_id: &str, idx: usize, rect: Rect) -> Block {
    Block {
        id: format!("{image_id}-pic-{idx}"),
        kind: BlockKind::Picture,
        level: 0,
        runs: Vec::new(),
        source_refs: vec![SourceRef {
            image_id: image_id.to_string(),
            r#box: rect,
        }],
        alternatives: Vec::new(),
        edited_by_user: false,
        cut_off: false,
    }
}

fn append_wrapped_line(block: &mut Block, clean_text: &str, line: &Line) -> usize {
    let run = &mut block.runs[0];
    let prev_ends_hyphen = run.text.ends_with('-')
        && run
            .text
            .chars()
            .rev()
            .nth(1)
            .is_some_and(|c| c.is_lowercase());
    let cur_starts_lower = clean_text.chars().next().is_some_and(|c| c.is_lowercase());

    let added_prefix = if prev_ends_hyphen && cur_starts_lower {
        run.text.pop();
        0
    } else if !run.text.is_empty() && !run.text.ends_with(' ') {
        run.text.push(' ');
        1
    } else {
        0
    };
    run.text.push_str(clean_text);
    block.source_refs.push(SourceRef {
        image_id: line.image_id.clone(),
        r#box: line.r#box,
    });
    if let Some(u) = &line.unrestricted_text {
        block.alternatives.push(u.clone());
    }
    block.cut_off |= line.cut_off;
    added_prefix
}

fn record_line_issues(
    block_id: &str,
    base_offset: usize,
    line: &Line,
    cut_reason: Option<CutReason>,
    spell: Option<&dyn SpellChecker>,
    issues: &mut Vec<Issue>,
) {
    if let Some(reason) = cut_reason {
        let msg = match reason {
            CutReason::Occlusion => "The end of this line is hidden behind a button.",
            CutReason::CropEdge => "Part of this line is cut off at the edge.",
            CutReason::BehindChrome => "This line was behind the top or bottom bar.",
        };
        issues.push(Issue {
            id: format!("iss-cut-{}", issues.len()),
            block_id: block_id.to_string(),
            range: [base_offset, base_offset + line.text.len()],
            kind: IssueKind::CutOff,
            reason: msg.to_string(),
            suggestions: Vec::new(),
            state: IssueState::Open,
        });
    }

    for diff in &line.charset_alternatives {
        if !diff.is_close {
            continue;
        }
        // Fix #4: Do not mark a word if the restricted change produced a valid dictionary word
        if let Some(sp) = spell {
            if let Some((clean, _, _)) = trim_word_punct(&diff.chosen, 0) {
                if sp.check(clean) {
                    continue;
                }
            }
        }
        issues.push(Issue {
            id: format!("iss-chr-{}", issues.len()),
            block_id: block_id.to_string(),
            range: [
                base_offset + diff.word_range[0],
                base_offset + diff.word_range[1],
            ],
            kind: IssueKind::Unsure,
            reason: format!("“{}” was uncertain when decoding characters.", diff.chosen),
            suggestions: vec![diff.unrestricted.clone()],
            state: IssueState::Open,
        });
    }
}

/// Fix #5: Marks (never corrects) a full stop followed by whitespace and a lowercase word,
/// skipping known abbreviations and ellipses (`...`).
pub fn mark_period_before_lowercase(block_id: &str, text: &str, issues: &mut Vec<Issue>) {
    let bytes = text.as_bytes();
    for (idx, _) in text.match_indices('.') {
        // Ignore ellipses `..`
        if idx > 0 && bytes[idx - 1] == b'.' {
            continue;
        }
        if idx + 1 < bytes.len() && bytes[idx + 1] == b'.' {
            continue;
        }
        // Must be followed by whitespace and then a lowercase alphabetic char
        let after_dot = &text[idx + 1..];
        let trimmed_after = after_dot.trim_start();
        if trimmed_after.len() == after_dot.len() {
            continue;
        }
        let Some(next_ch) = trimmed_after.chars().next() else {
            continue;
        };
        if !next_ch.is_lowercase() {
            continue;
        }

        // Extract word right before `.`
        let before = &text[..idx];
        let word_start = before
            .rfind(|c: char| c.is_whitespace() || c == '(' || c == '/' || c == '-')
            .map(|p| p + before[p..].chars().next().map_or(1, char::len_utf8))
            .unwrap_or(0);
        let word = &before[word_start..];
        let alpha_len = word.chars().filter(|c| c.is_alphabetic()).count();
        if alpha_len < 2 || is_known_abbreviation(word) {
            continue;
        }

        issues.push(Issue {
            id: format!("iss-dot-{}", issues.len()),
            block_id: block_id.to_string(),
            range: [word_start, idx + 1],
            kind: IssueKind::Unsure,
            reason: "A full stop is followed by a lowercase word.".to_string(),
            suggestions: vec![format!("{word},")],
            state: IssueState::Open,
        });
    }
}

/// Replaces blocks belonging to `image_id` after a manual crop change while preserving
/// any blocks where `edited_by_user == true`.
pub fn merge_reparsed_blocks_preserving_edits(
    existing_blocks: &[Block],
    image_id: &str,
    new_page_blocks: Vec<Block>,
) -> Vec<Block> {
    let edited_ids: std::collections::HashSet<&str> = existing_blocks
        .iter()
        .filter(|b| b.edited_by_user && b.source_refs.iter().any(|r| r.image_id == image_id))
        .map(|b| b.id.as_str())
        .collect();
    let filtered_new: Vec<Block> = new_page_blocks
        .into_iter()
        .filter(|nb| !edited_ids.contains(nb.id.as_str()))
        .collect();

    let mut out = Vec::with_capacity(existing_blocks.len() + filtered_new.len());
    let mut inserted_new = false;

    for blk in existing_blocks {
        let belongs_to_image = blk.source_refs.iter().any(|r| r.image_id == image_id);
        if !belongs_to_image {
            out.push(blk.clone());
            continue;
        }
        if blk.edited_by_user {
            out.push(blk.clone());
        } else if !inserted_new {
            out.extend(filtered_new.clone());
            inserted_new = true;
        }
    }

    if !inserted_new {
        out.extend(filtered_new);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn mk_line(id: &str, x: f32, y: f32, w: f32, h: f32, text: &str) -> Line {
        let r = Rect {
            x,
            y,
            width: w,
            height: h,
        };
        Line {
            id: id.to_string(),
            image_id: "img1".to_string(),
            r#box: r,
            quad: rect_to_quad(r),
            det_score: 0.99,
            text: text.to_string(),
            score: 0.98,
            char_scores: vec![0.98; text.chars().count()],
            char_spans: Vec::new(),
            unrestricted_text: None,
            charset_alternatives: Vec::new(),
            cut_off: false,
            behind_chrome: false,
        }
    }

    #[test]
    fn structure_rebuilds_title_heading_bullets_wraps_and_cutoff() {
        let entry = ImageEntry {
            id: "img1".to_string(),
            path: "img1.png".to_string(),
            order: 0,
            width: 720,
            height: 1600,
            suggested_crop: Some(Rect {
                x: 0.0,
                y: 200.0,
                width: 720.0,
                height: 1200.0,
            }),
            manual_crop: None,
            page_rect: None,
            occlusions: Vec::new(),
            dark_mode: true,
            status: crate::model::ImageStatus::Done,
        };
        let crop = entry.suggested_crop.unwrap();
        let img = RgbImage::from_pixel(720, 1600, Rgb([0, 0, 0]));
        let occlusions = vec![Rect {
            x: 560.0,
            y: 440.0,
            width: 110.0,
            height: 110.0,
        }];

        let lines = vec![
            mk_line("l0", 50.0, 20.0, 60.0, 24.0, "7:52"), // clock -> dropped
            mk_line("l0b", 104.0, 24.0, 380.0, 17.0, "Skrita vrstica pod uro."), // behind chrome -> kept & marked
            mk_line("l1", 150.0, 280.0, 420.0, 24.0, "OKUŽBA IN BOLEZEN"),
            mk_line("l2", 180.0, 310.0, 360.0, 20.0, "OSNOVNI POJMI"),
            mk_line("l3", 84.0, 350.0, 240.0, 18.0, "NORMALNA FLORA"),
            mk_line("l4", 105.0, 370.0, 500.0, 17.0, "→ Prva vrstica z"),
            mk_line("l5", 126.0, 388.0, 120.0, 17.0, "nadaljevanjem."),
            mk_line("l6", 105.0, 406.0, 18.0, 14.0, "→"),
            mk_line("l7", 125.0, 406.0, 150.0, 16.0, "Druga točka."),
            mk_line("l8", 105.0, 450.0, 470.0, 17.0, "→ Tretja točka zn"),
        ];

        // Manual crop omits behind-chrome line; auto crop keeps it
        let res_auto = structure_page(&entry, &img, &lines, crop, false, &occlusions, &[], true, None);
        assert_eq!(res_auto.blocks.len(), 7);
        assert!(res_auto.blocks[0].cut_off);
        assert_eq!(res_auto.blocks[0].runs[0].text, "Skrita vrstica pod uro.");

        let res_man = structure_page(&entry, &img, &lines, crop, true, &occlusions, &[], true, None);
        assert_eq!(res_man.blocks.len(), 6);
        assert_eq!(res_man.blocks[0].kind, BlockKind::Title);
        assert_eq!(res_man.blocks[1].kind, BlockKind::Subtitle);
        assert_eq!(res_man.blocks[2].kind, BlockKind::Heading);
        assert_eq!(res_man.blocks[3].kind, BlockKind::Bullet);
        assert_eq!(res_man.blocks[3].runs[0].text, "Prva vrstica z nadaljevanjem.");
        assert_eq!(res_man.blocks[4].kind, BlockKind::Bullet);
        assert_eq!(res_man.blocks[4].runs[0].text, "Druga točka.");
        assert_eq!(res_man.blocks[5].kind, BlockKind::Bullet);
        assert!(res_man.blocks[5].cut_off);
    }

    #[test]
    fn period_followed_by_lowercase_is_marked_not_modified() {
        let mut issues = Vec::new();
        mark_period_before_lowercase("b1", "izraze: kontaminacija. kolonizacija, zdr. nega", &mut issues);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].suggestions, vec!["kontaminacija,"]);
    }

    #[test]
    fn recrop_keeps_user_edited_blocks_and_replaces_unedited() {
        let mk_blk = |id: &str, text: &str, edited: bool| Block {
            id: id.to_string(),
            kind: BlockKind::Paragraph,
            level: 0,
            runs: vec![Run {
                text: text.to_string(),
                bold: false,
                italic: false,
                highlight: None,
                color: None,
            }],
            source_refs: vec![SourceRef {
                image_id: "img1".to_string(),
                r#box: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 100.0,
                    height: 20.0,
                },
            }],
            alternatives: Vec::new(),
            edited_by_user: edited,
            cut_off: false,
        };

        let existing = vec![
            mk_blk("b1", "User fixed text", true),
            mk_blk("b2", "Old auto text", false),
        ];
        let new_blocks = vec![mk_blk("b2-new", "New cropped text", false)];
        let merged = merge_reparsed_blocks_preserving_edits(&existing, "img1", new_blocks);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].runs[0].text, "User fixed text");
        assert_eq!(merged[1].runs[0].text, "New cropped text");
    }
}
