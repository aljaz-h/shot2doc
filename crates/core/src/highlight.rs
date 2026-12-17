use std::collections::HashMap;

use image::RgbImage;

use crate::{
    layout::dominant_page_bg,
    model::{Block, BlockKind, Issue, IssueKind, IssueState, Line, Rect, Run},
};

/// Maps an RGB highlight color to the nearest standard Word `w:highlight` name.
pub fn nearest_word_highlight(rgb: [u8; 3]) -> &'static str {
    let palette: [(&str, [u8; 3]); 7] = [
        ("yellow", [255, 240, 130]),
        ("green", [175, 245, 190]),
        ("cyan", [150, 235, 250]),
        ("magenta", [245, 160, 230]),
        ("blue", [165, 200, 255]),
        ("red", [255, 145, 145]),
        ("lightGray", [210, 210, 210]),
    ];

    let mut best_name = "yellow";
    let mut best_dist = i32::MAX;
    for (name, c) in palette {
        let dr = rgb[0] as i32 - c[0] as i32;
        let dg = rgb[1] as i32 - c[1] as i32;
        let db = rgb[2] as i32 - c[2] as i32;
        let d = dr * dr + dg * dg + db * db;
        if d < best_dist {
            best_dist = d;
            best_name = name;
        }
    }
    best_name
}

/// Adjusts a color so it remains readable on white paper when `keep_original_text_colors` is on.
pub fn readable_color_on_white(rgb: [u8; 3]) -> String {
    let mut r = rgb[0] as f32;
    let mut g = rgb[1] as f32;
    let mut b = rgb[2] as f32;
    let lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
    if lum > 0.55 {
        // Darken proportionally or invert near-white text to dark charcoal
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        if max_c - min_c < 20.0 {
            return "1C1F1E".to_string();
        }
        let scale = 0.50 / lum.max(0.55);
        r = (r * scale).clamp(0.0, 255.0);
        g = (g * scale).clamp(0.0, 255.0);
        b = (b * scale).clamp(0.0, 255.0);
    }
    format!("{:02X}{:02X}{:02X}", r.round() as u8, g.round() as u8, b.round() as u8)
}

#[derive(Debug, Clone)]
struct WordStyle {
    highlight: Option<String>,
    fg_color: Option<[u8; 3]>,
    color_differs: bool,
}

/// Analyzes original image pixels within `lines` to detect highlighted words and inline
/// text-color emphasis, splitting `Block.runs` and recording `CheckLayout` issues.
pub fn apply_highlights_and_colors(
    blocks: &mut [Block],
    lines: &[Line],
    orig_img: &RgbImage,
    keep_original_colors: bool,
    issues: &mut Vec<Issue>,
) {
    let bg = dominant_page_bg(orig_img);

    // Index lines by `(image_id, rounded box)` for fast lookup from Block.source_refs
    let mut line_lookup: HashMap<(&str, i32, i32), &Line> = HashMap::new();
    for l in lines {
        line_lookup.insert(
            (
                l.image_id.as_str(),
                l.r#box.x.round() as i32,
                l.r#box.y.round() as i32,
            ),
            l,
        );
    }

    for blk in blocks.iter_mut() {
        if blk.kind == BlockKind::Picture || blk.runs.is_empty() {
            continue;
        }
        let full_text: String = blk.runs.iter().map(|r| r.text.as_str()).collect();
        if full_text.is_empty() {
            continue;
        }

        // Collect word styles from matching source lines
        let mut word_styles: HashMap<String, WordStyle> = HashMap::new();
        for sr in &blk.source_refs {
            let Some(line) = line_lookup.get(&(
                sr.image_id.as_str(),
                sr.r#box.x.round() as i32,
                sr.r#box.y.round() as i32,
            )) else {
                continue;
            };
            let line_word_styles = analyze_line_words(line, orig_img, bg);
            for (word, st) in line_word_styles {
                word_styles.insert(word, st);
            }
        }

        if word_styles.is_empty() {
            continue;
        }

        let any_styled = word_styles
            .values()
            .any(|s| s.highlight.is_some() || s.color_differs || (keep_original_colors && s.fg_color.is_some()));
        if !any_styled {
            continue;
        }

        let base_bold = blk.runs[0].bold;
        let base_italic = blk.runs[0].italic;
        let mut new_runs: Vec<Run> = Vec::new();
        let mut pos = 0usize;

        for token in full_text.split_inclusive(char::is_whitespace) {
            let trimmed = token.trim_matches(|c: char| !c.is_alphanumeric());
            let style = word_styles.get(trimmed);
            let highlight = style.and_then(|s| s.highlight.clone());
            let color_differs = style.is_some_and(|s| s.color_differs);
            let color = if keep_original_colors {
                style.and_then(|s| s.fg_color).map(readable_color_on_white)
            } else {
                None
            };

            if color_differs {
                issues.push(Issue {
                    id: format!("iss-clr-{}", issues.len()),
                    block_id: blk.id.clone(),
                    range: [pos, pos + token.len()],
                    kind: IssueKind::CheckLayout,
                    reason: format!(
                        "“{}” had a different colour from the rest of the line.",
                        trimmed
                    ),
                    suggestions: vec!["Keep bold".to_string(), "Normal text".to_string()],
                    state: IssueState::Open,
                });
            }

            let run = Run {
                text: token.to_string(),
                bold: base_bold || color_differs,
                italic: base_italic,
                highlight,
                color,
            };

            if let Some(last) = new_runs.last_mut() {
                if last.bold == run.bold
                    && last.italic == run.italic
                    && last.highlight == run.highlight
                    && last.color == run.color
                {
                    last.text.push_str(&run.text);
                    pos += token.len();
                    continue;
                }
            }
            new_runs.push(run);
            pos += token.len();
        }

        if !new_runs.is_empty() {
            blk.runs = new_runs;
        }
    }
}

fn analyze_line_words(line: &Line, img: &RgbImage, bg: [u8; 3]) -> Vec<(String, WordStyle)> {
    if line.char_spans.is_empty() || line.text.is_empty() {
        return Vec::new();
    }

    // Group char_spans into words matching `line.text`
    let mut words: Vec<(String, f32, f32)> = Vec::new();
    let mut cur_word = String::new();
    let mut cur_left = 1.0f32;
    let mut cur_right = 0.0f32;

    for cs in &line.char_spans {
        if cs.ch.is_whitespace() {
            if !cur_word.is_empty() {
                let clean = cur_word
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .to_string();
                if !clean.is_empty() {
                    words.push((clean, cur_left, cur_right));
                }
                cur_word.clear();
                cur_left = 1.0;
                cur_right = 0.0;
            }
        } else {
            if cur_word.is_empty() {
                cur_left = cs.left;
            }
            cur_word.push(cs.ch);
            cur_right = cs.right;
        }
    }
    if !cur_word.is_empty() {
        let clean = cur_word
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_string();
        if !clean.is_empty() {
            words.push((clean, cur_left, cur_right));
        }
    }

    if words.is_empty() {
        return Vec::new();
    }

    let mut analyzed = Vec::with_capacity(words.len());
    let mut fg_colors: Vec<[u8; 3]> = Vec::new();

    for (w, left, right) in &words {
        let sub_rect = Rect {
            x: line.r#box.x + left * line.r#box.width,
            y: line.r#box.y,
            width: ((right - left) * line.r#box.width).max(4.0),
            height: line.r#box.height,
        };
        let (hl, fg) = inspect_word_box(img, sub_rect, bg);
        if let Some(c) = fg {
            fg_colors.push(c);
        }
        analyzed.push((w.clone(), hl, fg));
    }

    // Compute median foreground color of the line
    let line_fg = median_rgb(&fg_colors);
    let can_detect_color_diff = words.len() >= 3 && line_fg.is_some();

    analyzed
        .into_iter()
        .map(|(w, hl, fg)| {
            let color_differs = if hl.is_none() && can_detect_color_diff && w.chars().count() >= 3 {
                match (fg, line_fg) {
                    (Some(c), Some(lf)) => rgb_dist(c, lf) > 90.0,
                    _ => false,
                }
            } else {
                false
            };
            (
                w,
                WordStyle {
                    highlight: hl,
                    fg_color: fg,
                    color_differs,
                },
            )
        })
        .collect()
}

fn inspect_word_box(img: &RgbImage, r: Rect, bg: [u8; 3]) -> (Option<String>, Option<[u8; 3]>) {
    let img_w = img.width() as i32;
    let img_h = img.height() as i32;
    let x0 = (r.x.floor() as i32).clamp(0, img_w - 1);
    let x1 = (r.right().ceil() as i32).clamp(x0 + 1, img_w);
    let y0 = (r.y.floor() as i32).clamp(0, img_h - 1);
    let y1 = (r.bottom().ceil() as i32).clamp(y0 + 1, img_h);

    let mut total_mid = 0usize;
    let mut non_bg_pixels: Vec<[u8; 3]> = Vec::new();
    let mut chromatic_mid: Vec<[u8; 3]> = Vec::new();
    let h = (y1 - y0).max(1);
    let y_mid0 = y0 + h / 5;
    let y_mid1 = (y1 - h / 5).max(y_mid0 + 1);

    for y in y0..y1 {
        let in_mid = y >= y_mid0 && y < y_mid1;
        for x in x0..x1 {
            let p = img.get_pixel(x as u32, y as u32).0;
            let d = p[0]
                .abs_diff(bg[0])
                .max(p[1].abs_diff(bg[1]))
                .max(p[2].abs_diff(bg[2]));
            if d > 28 {
                non_bg_pixels.push(p);
            }
            if in_mid {
                total_mid += 1;
                let sat = p[0].max(p[1]).max(p[2]).saturating_sub(p[0].min(p[1]).min(p[2]));
                if d >= 24 && sat >= 20 {
                    chromatic_mid.push(p);
                }
            }
        }
    }

    if total_mid == 0 {
        return (None, None);
    }

    // Highlight background covers >=65% of the interior band (solid fill, not thin colored text strokes)
    let chrom_frac = chromatic_mid.len() as f32 / total_mid as f32;
    if chrom_frac >= 0.65 {
        if let Some(local_bg) = median_rgb(&chromatic_mid) {
            let d_bg = local_bg[0]
                .abs_diff(bg[0])
                .max(local_bg[1].abs_diff(bg[1]))
                .max(local_bg[2].abs_diff(bg[2]));
            let sat = local_bg[0]
                .max(local_bg[1])
                .max(local_bg[2])
                .saturating_sub(local_bg[0].min(local_bg[1]).min(local_bg[2]));
            let bg_lum = 0.299 * bg[0] as f32 + 0.587 * bg[1] as f32 + 0.114 * bg[2] as f32;
            let loc_lum =
                0.299 * local_bg[0] as f32 + 0.587 * local_bg[1] as f32 + 0.114 * local_bg[2] as f32;
            let lum_ok = if bg_lum < 128.0 {
                loc_lum >= bg_lum + 60.0
            } else {
                true
            };
            if d_bg >= 28 && sat >= 20 && lum_ok {
                let hl_name = nearest_word_highlight(local_bg).to_string();
                return (Some(hl_name), None);
            }
        }
    }

    let fg = median_rgb(&non_bg_pixels);
    (None, fg)
}

fn median_rgb(colors: &[[u8; 3]]) -> Option<[u8; 3]> {
    if colors.is_empty() {
        return None;
    }
    let mut rs: Vec<u8> = colors.iter().map(|c| c[0]).collect();
    let mut gs: Vec<u8> = colors.iter().map(|c| c[1]).collect();
    let mut bs: Vec<u8> = colors.iter().map(|c| c[2]).collect();
    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let mid = colors.len() / 2;
    Some([rs[mid], gs[mid], bs[mid]])
}

fn rgb_dist(a: [u8; 3], b: [u8; 3]) -> f32 {
    let dr = a[0] as f32 - b[0] as f32;
    let dg = a[1] as f32 - b[1] as f32;
    let db = a[2] as f32 - b[2] as f32;
    (dr * dr + dg * dg + db * db).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CharSpan, SourceRef};
    use image::Rgb;

    #[test]
    fn detects_yellow_word_highlight_on_light_background() {
        let mut img = RgbImage::from_pixel(300, 60, Rgb([255, 255, 255]));
        // Draw yellow highlight behind word 2 (`x=110..190`)
        for y in 15..40 {
            for x in 110..190 {
                img.put_pixel(x, y, Rgb([255, 240, 100]));
            }
        }
        // Draw dark text strokes in all 3 words
        for (wx0, wx1) in [(20, 90), (115, 185), (205, 275)] {
            for y in 23..31 {
                for x in wx0..wx1 {
                    if x % 3 == 0 {
                        img.put_pixel(x, y, Rgb([20, 20, 20]));
                    }
                }
            }
        }

        let r = Rect {
            x: 20.0,
            y: 15.0,
            width: 260.0,
            height: 25.0,
        };
        let mk_span = |ch: char, l: f32, ri: f32| CharSpan {
            ch,
            score: 0.99,
            left: l,
            right: ri,
        };
        let line = Line {
            id: "l1".to_string(),
            image_id: "img1".to_string(),
            r#box: r,
            quad: [[20.0, 15.0], [280.0, 15.0], [280.0, 40.0], [20.0, 40.0]],
            det_score: 0.99,
            text: "Prva pomembna beseda".to_string(),
            score: 0.99,
            char_scores: vec![0.99; 20],
            char_spans: vec![
                mk_span('P', 0.0, 0.05),
                mk_span('r', 0.05, 0.10),
                mk_span('v', 0.10, 0.18),
                mk_span('a', 0.18, 0.25),
                mk_span(' ', 0.25, 0.33),
                mk_span('p', 0.35, 0.42),
                mk_span('o', 0.42, 0.48),
                mk_span('m', 0.48, 0.54),
                mk_span('e', 0.54, 0.60),
                mk_span('m', 0.60, 0.64),
                mk_span(' ', 0.65, 0.70),
                mk_span('b', 0.72, 0.78),
                mk_span('e', 0.78, 0.85),
                mk_span('s', 0.85, 0.92),
                mk_span('e', 0.92, 1.00),
            ],
            unrestricted_text: None,
            charset_alternatives: Vec::new(),
            cut_off: false,
            behind_chrome: false,
        };

        let mut blocks = vec![Block {
            id: "b1".to_string(),
            kind: BlockKind::Paragraph,
            level: 0,
            runs: vec![Run {
                text: "Prva pomembna beseda".to_string(),
                bold: false,
                italic: false,
                highlight: None,
                color: None,
            }],
            source_refs: vec![SourceRef {
                image_id: "img1".to_string(),
                r#box: r,
            }],
            alternatives: Vec::new(),
            edited_by_user: false,
            cut_off: false,
        }];
        // Adjust word text in spans to match `"Prva pomem beseda"` or exact tokens
        let mut line2 = line;
        line2.char_spans = vec![
            mk_span('P', 0.0, 0.06),
            mk_span('r', 0.06, 0.12),
            mk_span('v', 0.12, 0.18),
            mk_span('a', 0.18, 0.25),
            mk_span(' ', 0.25, 0.33),
            mk_span('p', 0.35, 0.40),
            mk_span('o', 0.40, 0.45),
            mk_span('m', 0.45, 0.50),
            mk_span('e', 0.50, 0.55),
            mk_span('m', 0.55, 0.60),
            mk_span('b', 0.60, 0.63),
            mk_span('n', 0.63, 0.65),
            mk_span('a', 0.65, 0.67),
            mk_span(' ', 0.67, 0.70),
            mk_span('b', 0.72, 0.80),
            mk_span('e', 0.80, 0.87),
            mk_span('s', 0.87, 0.94),
            mk_span('e', 0.94, 0.97),
            mk_span('d', 0.97, 0.98),
            mk_span('a', 0.98, 1.00),
        ];

        let mut issues = Vec::new();
        apply_highlights_and_colors(&mut blocks, &[line2], &img, false, &mut issues);
        assert!(blocks[0].runs.iter().any(|r| r.text.contains("pomembna") && r.highlight.as_deref() == Some("yellow")));
        assert!(blocks[0].runs.iter().any(|r| r.text.contains("Prva") && r.highlight.is_none()));
    }

    #[test]
    fn nearest_word_highlight_maps_pastel_yellow_and_green_cleanly() {
        assert_eq!(nearest_word_highlight([255, 240, 110]), "yellow");
        assert_eq!(nearest_word_highlight([255, 246, 148]), "yellow");
        assert_eq!(nearest_word_highlight([188, 246, 204]), "green");
    }

    #[test]
    fn dark_mode_text_halo_is_not_mistaken_for_highlight() {
        let img = RgbImage::from_pixel(120, 40, Rgb([23, 23, 55]));
        let (hl, _) = inspect_word_box(
            &img,
            Rect { x: 10.0, y: 5.0, width: 80.0, height: 24.0 },
            [0, 0, 0],
        );
        assert!(hl.is_none());
    }
}
