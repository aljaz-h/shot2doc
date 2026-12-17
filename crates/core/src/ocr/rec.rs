use image::{Rgb, RgbImage, imageops};

use crate::model::{CharSpan, CharsetDiff, Quad};

use super::{
    OcrConfig, OcrError,
    det::DetBox,
    engine::{CharVocab, OrtSessions},
};

#[derive(Debug, Clone, PartialEq)]
pub struct RecResult {
    pub text: String,
    pub score: f32,
    pub char_scores: Vec<f32>,
    pub char_spans: Vec<CharSpan>,
    pub unrestricted_text: Option<String>,
    pub charset_alternatives: Vec<CharsetDiff>,
}

/// Runs PP-OCRv6 text recognition in aspect-ratio-sorted batches on detected boxes.
pub(crate) fn recognize_boxes(
    sessions: &OrtSessions,
    img: &RgbImage,
    boxes: &[DetBox],
    config: &OcrConfig,
    allowed_mask: Option<&[bool]>,
) -> Result<Vec<RecResult>, OcrError> {
    if boxes.is_empty() {
        return Ok(Vec::new());
    }

    let crops: Vec<RgbImage> = boxes.iter().map(|b| crop_quad(img, &b.quad)).collect();
    let mut order: Vec<usize> = (0..crops.len()).collect();
    order.sort_by(|&a, &b| {
        let ra = crops[a].width() as f32 / crops[a].height().max(1) as f32;
        let rb = crops[b].width() as f32 / crops[b].height().max(1) as f32;
        ra.total_cmp(&rb)
    });

    let mut results = vec![
        RecResult {
            text: String::new(),
            score: 0.0,
            char_scores: Vec::new(),
            char_spans: Vec::new(),
            unrestricted_text: None,
            charset_alternatives: Vec::new(),
        };
        crops.len()
    ];

    let batch_limit = config.rec_batch_size.max(1);
    let rec_h = 48usize;
    let base_wh_ratio = 320.0f32 / rec_h as f32;

    for chunk in order.chunks(batch_limit) {
        let mut max_wh_ratio = base_wh_ratio;
        for &idx in chunk {
            let c = &crops[idx];
            let ratio = c.width() as f32 / c.height().max(1) as f32;
            if ratio > max_wh_ratio {
                max_wh_ratio = ratio;
            }
        }
        let batch_w = ((rec_h as f32) * max_wh_ratio).floor().max(8.0) as usize;
        let batch_len = chunk.len();
        let plane = rec_h * batch_w;
        let mut batch_buf = vec![0.0f32; batch_len * 3 * plane];
        let mut resized_widths = Vec::with_capacity(batch_len);

        for (b_i, &orig_idx) in chunk.iter().enumerate() {
            let crop = &crops[orig_idx];
            let ratio = crop.width() as f32 / crop.height().max(1) as f32;
            let rw = ((rec_h as f32) * ratio).ceil().clamp(1.0, batch_w as f32) as usize;
            resized_widths.push(rw);

            let resized = imageops::resize(
                crop,
                rw as u32,
                rec_h as u32,
                imageops::FilterType::Triangle,
            );
            let raw = resized.as_raw();
            let batch_offset = b_i * 3 * plane;

            for y in 0..rec_h {
                for x in 0..rw {
                    let src_idx = (y * rw + x) * 3;
                    let dst_idx = y * batch_w + x;
                    let r = raw[src_idx] as f32;
                    let g = raw[src_idx + 1] as f32;
                    let b = raw[src_idx + 2] as f32;
                    // BGR channel order matching RapidOCR
                    batch_buf[batch_offset + dst_idx] = (b / 255.0 - 0.5) / 0.5;
                    batch_buf[batch_offset + plane + dst_idx] = (g / 255.0 - 0.5) / 0.5;
                    batch_buf[batch_offset + 2 * plane + dst_idx] = (r / 255.0 - 0.5) / 0.5;
                }
            }
        }

        let (probs, timesteps, classes) = sessions.run_rec(batch_buf, batch_len, batch_w)?;
        let stride = timesteps * classes;

        for (b_i, &orig_idx) in chunk.iter().enumerate() {
            let slice = &probs[b_i * stride..(b_i + 1) * stride];
            results[orig_idx] = ctc_greedy_decode(
                slice,
                timesteps,
                classes,
                &sessions.vocab,
                resized_widths[b_i],
                batch_w,
                allowed_mask,
            );
        }
    }

    Ok(results)
}

/// Crops a `[tl, tr, br, bl]` quadrilateral from `img`.
/// Uses a direct crop for axis-aligned boxes and bilinear perspective warp otherwise.
fn crop_quad(img: &RgbImage, q: &Quad) -> RgbImage {
    let is_axis_aligned = (q[0][1] - q[1][1]).abs() < 0.5
        && (q[3][1] - q[2][1]).abs() < 0.5
        && (q[0][0] - q[3][0]).abs() < 0.5
        && (q[1][0] - q[2][0]).abs() < 0.5;

    let mut cropped = if is_axis_aligned {
        let x0 = q[0][0].round().clamp(0.0, img.width().saturating_sub(1) as f32) as u32;
        let y0 = q[0][1].round().clamp(0.0, img.height().saturating_sub(1) as f32) as u32;
        let x1 = q[1][0].round().clamp(0.0, img.width() as f32) as u32;
        let y1 = q[3][1].round().clamp(0.0, img.height() as f32) as u32;
        let cw = x1.saturating_sub(x0).max(1);
        let ch = y1.saturating_sub(y0).max(1);
        imageops::crop_imm(img, x0, y0, cw, ch).to_image()
    } else {
        perspective_crop(img, q)
    };

    if cropped.height() as f32 / cropped.width().max(1) as f32 >= 1.5 {
        cropped = imageops::rotate270(&cropped);
    }
    cropped
}

fn perspective_crop(img: &RgbImage, q: &Quad) -> RgbImage {
    let dist = |a: [f32; 2], b: [f32; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    let w = dist(q[0], q[1]).max(dist(q[2], q[3])).floor().max(1.0) as u32;
    let h = dist(q[0], q[3]).max(dist(q[1], q[2])).floor().max(1.0) as u32;

    let dst_pts = [
        [0.0f32, 0.0],
        [w as f32, 0.0],
        [w as f32, h as f32],
        [0.0, h as f32],
    ];
    let Some(inv_h) = solve_homography(&dst_pts, q) else {
        let min_x = q.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min).max(0.0) as u32;
        let min_y = q.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min).max(0.0) as u32;
        return imageops::crop_imm(img, min_x, min_y, 1, 1).to_image();
    };

    let mut out = RgbImage::new(w, h);
    let max_x = img.width().saturating_sub(1) as f32;
    let max_y = img.height().saturating_sub(1) as f32;

    for dy in 0..h {
        for dx in 0..w {
            let x = dx as f32;
            let y = dy as f32;
            let denom = inv_h[6] * x + inv_h[7] * y + inv_h[8];
            let sx = ((inv_h[0] * x + inv_h[1] * y + inv_h[2]) / denom).clamp(0.0, max_x);
            let sy = ((inv_h[3] * x + inv_h[4] * y + inv_h[5]) / denom).clamp(0.0, max_y);
            out.put_pixel(dx, dy, sample_bilinear(img, sx, sy));
        }
    }
    out
}

fn sample_bilinear(img: &RgbImage, x: f32, y: f32) -> Rgb<u8> {
    let w = img.width();
    let h = img.height();
    let x0 = (x.floor() as u32).min(w - 1);
    let y0 = (y.floor() as u32).min(h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;

    let p00 = img.get_pixel(x0, y0).0;
    let p10 = img.get_pixel(x1, y0).0;
    let p01 = img.get_pixel(x0, y1).0;
    let p11 = img.get_pixel(x1, y1).0;

    let mut out = [0u8; 3];
    for c in 0..3 {
        let top = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
        let bot = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
        out[c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
    }
    Rgb(out)
}

/// Solves for the 3x3 homography mapping `src` 4 points to `dst` 4 points.
fn solve_homography(src: &[[f32; 2]; 4], dst: &[[f32; 2]; 4]) -> Option<[f32; 9]> {
    let mut a = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let sx = src[i][0] as f64;
        let sy = src[i][1] as f64;
        let dx = dst[i][0] as f64;
        let dy = dst[i][1] as f64;
        a[2 * i] = [sx, sy, 1.0, 0.0, 0.0, 0.0, -dx * sx, -dx * sy, dx];
        a[2 * i + 1] = [0.0, 0.0, 0.0, sx, sy, 1.0, -dy * sx, -dy * sy, dy];
    }

    for col in 0..8 {
        let mut pivot = col;
        let mut best = a[col][col].abs();
        for row in (col + 1)..8 {
            let v = a[row][col].abs();
            if v > best {
                best = v;
                pivot = row;
            }
        }
        if best < 1e-10 {
            return None;
        }
        a.swap(col, pivot);
        let div = a[col][col];
        for c in col..9 {
            a[col][c] /= div;
        }
        for row in 0..8 {
            if row != col {
                let factor = a[row][col];
                for c in col..9 {
                    a[row][c] -= factor * a[col][c];
                }
            }
        }
    }

    Some([
        a[0][8] as f32,
        a[1][8] as f32,
        a[2][8] as f32,
        a[3][8] as f32,
        a[4][8] as f32,
        a[5][8] as f32,
        a[6][8] as f32,
        a[7][8] as f32,
        1.0,
    ])
}

struct DecodedCtc {
    text: String,
    score: f32,
    char_scores: Vec<f32>,
    char_spans: Vec<CharSpan>,
}

fn decode_path(
    probs: &[f32],
    timesteps: usize,
    classes: usize,
    vocab: &CharVocab,
    resized_w: usize,
    batch_w: usize,
    allowed_mask: Option<&[bool]>,
) -> DecodedCtc {
    let step_px = batch_w as f32 / timesteps as f32;
    let norm_w = resized_w.max(1) as f32;
    let to_norm_x = |t: usize| ((t as f32 * step_px) / norm_w).clamp(0.0, 1.0);

    let mut text = String::new();
    let mut char_scores = Vec::new();
    let mut char_spans: Vec<CharSpan> = Vec::new();
    let mut prev_id: Option<usize> = None;

    for t in 0..timesteps {
        let row = &probs[t * classes..(t + 1) * classes];
        let mut best_id = 0usize;
        let mut best_prob = f32::NEG_INFINITY;

        for (c, &p) in row.iter().enumerate() {
            if let Some(mask) = allowed_mask {
                if !mask.get(c).copied().unwrap_or(false) {
                    continue;
                }
            }
            if p > best_prob {
                best_prob = p;
                best_id = c;
            }
        }
        if !best_prob.is_finite() {
            best_id = 0;
            best_prob = 0.0;
        }

        if best_id != 0 {
            if prev_id == Some(best_id) {
                if let Some(last) = char_spans.last_mut() {
                    last.right = to_norm_x(t + 1);
                }
            } else {
                let token = vocab.get(best_id);
                let left = to_norm_x(t);
                let right = to_norm_x(t + 1);
                for ch in token.chars() {
                    text.push(ch);
                    char_scores.push(best_prob);
                    char_spans.push(CharSpan {
                        ch,
                        score: best_prob,
                        left,
                        right,
                    });
                }
            }
        }

        prev_id = Some(best_id);
    }

    let score = if char_scores.is_empty() {
        0.0
    } else {
        char_scores.iter().sum::<f32>() / char_scores.len() as f32
    };

    DecodedCtc {
        text,
        score,
        char_scores,
        char_spans,
    }
}

/// Greedy CTC decode with optional allowed-character mask.
/// When the restricted reading differs from unrestricted argmax, keeps `unrestricted_text`
/// as an alternative and records word-level `CharsetDiff` entries.
pub fn ctc_greedy_decode(
    probs: &[f32],
    timesteps: usize,
    classes: usize,
    vocab: &CharVocab,
    resized_w: usize,
    batch_w: usize,
    allowed_mask: Option<&[bool]>,
) -> RecResult {
    if timesteps == 0 || classes == 0 || probs.len() < timesteps * classes {
        return RecResult {
            text: String::new(),
            score: 0.0,
            char_scores: Vec::new(),
            char_spans: Vec::new(),
            unrestricted_text: None,
            charset_alternatives: Vec::new(),
        };
    }

    let primary = decode_path(
        probs,
        timesteps,
        classes,
        vocab,
        resized_w,
        batch_w,
        allowed_mask,
    );

    let (unrestricted_text, charset_alternatives) = if allowed_mask.is_some() {
        let unres = decode_path(probs, timesteps, classes, vocab, resized_w, batch_w, None);
        if unres.text != primary.text {
            let diffs = build_charset_diffs(&primary, &unres);
            (Some(unres.text), diffs)
        } else {
            (None, Vec::new())
        }
    } else {
        (None, Vec::new())
    };

    RecResult {
        text: primary.text,
        score: primary.score,
        char_scores: primary.char_scores,
        char_spans: primary.char_spans,
        unrestricted_text,
        charset_alternatives,
    }
}

fn word_ranges(text: &str) -> Vec<(usize, usize, &str)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (idx, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(s) = start.take() {
                out.push((s, idx, &text[s..idx]));
            }
        } else if start.is_none() {
            start = Some(idx);
        }
    }
    if let Some(s) = start {
        out.push((s, text.len(), &text[s..]));
    }
    out
}

fn min_prob_in_byte_range(text: &str, char_scores: &[f32], start: usize, end: usize) -> f32 {
    let mut min_p = 1.0f32;
    let mut found = false;
    for ((byte_idx, _), &p) in text.char_indices().zip(char_scores.iter()) {
        if byte_idx >= start && byte_idx < end {
            min_p = min_p.min(p);
            found = true;
        }
    }
    if found { min_p } else { 0.0 }
}

fn build_charset_diffs(primary: &DecodedCtc, unres: &DecodedCtc) -> Vec<CharsetDiff> {
    let p_words = word_ranges(&primary.text);
    let u_words = word_ranges(&unres.text);
    let mut diffs = Vec::new();

    if p_words.len() == u_words.len() {
        for ((ps, pe, pw), (us, ue, uw)) in p_words.into_iter().zip(u_words.into_iter()) {
            if pw != uw {
                let chosen_prob = min_prob_in_byte_range(&primary.text, &primary.char_scores, ps, pe);
                let unrestricted_prob =
                    min_prob_in_byte_range(&unres.text, &unres.char_scores, us, ue);
                // Mark as close when the chosen restricted char wasn't confident or was far below unrestricted
                let is_close = chosen_prob < 0.85 || (unrestricted_prob - chosen_prob) > 0.25;
                diffs.push(CharsetDiff {
                    word_range: [ps, pe],
                    chosen: pw.to_string(),
                    unrestricted: uw.to_string(),
                    chosen_prob,
                    unrestricted_prob,
                    is_close,
                });
            }
        }
    } else if !primary.text.is_empty() {
        let chosen_prob = primary
            .char_scores
            .iter()
            .copied()
            .fold(1.0f32, f32::min);
        let unrestricted_prob = unres.char_scores.iter().copied().fold(1.0f32, f32::min);
        diffs.push(CharsetDiff {
            word_range: [0, primary.text.len()],
            chosen: primary.text.clone(),
            unrestricted: unres.text.clone(),
            chosen_prob,
            unrestricted_prob,
            is_close: chosen_prob < 0.85 || (unrestricted_prob - chosen_prob) > 0.25,
        });
    }

    diffs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::charset::AllowedCharset;

    fn test_vocab() -> CharVocab {
        CharVocab::from_metadata_text("a\nb\nc\nč\n→\nż\nž\nó\no").unwrap()
    }

    fn make_probs(ids: &[usize], classes: usize, prob: f32) -> Vec<f32> {
        let mut v = vec![0.01f32; ids.len() * classes];
        for (t, &id) in ids.iter().enumerate() {
            v[t * classes + id] = prob;
        }
        v
    }

    #[test]
    fn ctc_decode_collapses_repeats_and_tracks_char_scores_and_spans() {
        let vocab = test_vocab();
        let c = vocab.len();
        // Sequence: → ' ' a a blank a č
        let mut probs = make_probs(&[5, 10, 1, 1, 0, 1, 4], c, 0.9);
        probs[6 * c + 4] = 0.6;

        let res = ctc_greedy_decode(&probs, 7, c, &vocab, 140, 280, None);
        assert_eq!(res.text, "→ aač");
        assert_eq!(res.char_scores.len(), 5);
        assert!((res.char_scores[4] - 0.6).abs() < 1e-6);
        assert!((res.score - (0.9 * 4.0 + 0.6) / 5.0).abs() < 1e-5);
        assert!(res.char_spans[2].left < res.char_spans[2].right);
        assert!(res.unrestricted_text.is_none());
    }

    #[test]
    fn restricted_charset_keeps_unrestricted_alternative_and_flags_close_choice() {
        let vocab = test_vocab();
        let c = vocab.len(); // 6=ż, 7=ž, 8=ó, 9=o
        let mask = AllowedCharset::default_slovenian().mask_for_vocab(&vocab);
        // Word "ab" then "żó" -> restricted picks "žo"
        let mut probs = make_probs(&[1, 2, 10, 6, 8], c, 0.9);
        // Step 3: ż=0.55, ž=0.40 (close!)
        probs[3 * c + 6] = 0.55;
        probs[3 * c + 7] = 0.40;
        // Step 4: ó=0.80, o=0.18 (close/low chosen prob!)
        probs[4 * c + 8] = 0.80;
        probs[4 * c + 9] = 0.18;

        let res = ctc_greedy_decode(&probs, 5, c, &vocab, 100, 100, Some(&mask));
        assert_eq!(res.text, "ab žo");
        assert_eq!(res.unrestricted_text.as_deref(), Some("ab żó"));
        assert_eq!(res.charset_alternatives.len(), 1);
        assert_eq!(res.charset_alternatives[0].chosen, "žo");
        assert_eq!(res.charset_alternatives[0].unrestricted, "żó");
        assert!(res.charset_alternatives[0].is_close);
    }

    #[test]
    fn homography_maps_unit_square_to_shifted_quad() {
        let src = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let dst = [[5.0, 7.0], [25.0, 7.0], [25.0, 17.0], [5.0, 17.0]];
        let h = solve_homography(&src, &dst).unwrap();
        let px = h[0] * 5.0 + h[1] * 5.0 + h[2];
        let py = h[3] * 5.0 + h[4] * 5.0 + h[5];
        let pw = h[6] * 5.0 + h[7] * 5.0 + h[8];
        assert!((px / pw - 15.0).abs() < 1e-4);
        assert!((py / pw - 12.0).abs() < 1e-4);
    }
}
