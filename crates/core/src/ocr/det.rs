use image::{RgbImage, imageops};

use crate::model::Quad;

use super::{OcrConfig, OcrError, engine::OrtSessions};

#[derive(Debug, Clone)]
pub struct DetBox {
    pub quad: Quad,
    pub score: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct DbParams {
    pub thresh: f32,
    pub box_thresh: f32,
    pub unclip_ratio: f32,
    pub min_size: f32,
    pub max_candidates: usize,
    pub use_dilation: bool,
}

impl From<&OcrConfig> for DbParams {
    fn from(c: &OcrConfig) -> Self {
        Self {
            thresh: c.det_thresh,
            box_thresh: c.det_box_thresh,
            unclip_ratio: c.det_unclip_ratio,
            min_size: 3.0,
            max_candidates: 1000,
            use_dilation: c.det_use_dilation,
        }
    }
}

/// Runs PP-OCRv6 text detection on an RGB image (already inverted if dark mode).
pub(crate) fn detect_text_boxes(
    sessions: &OrtSessions,
    img: &RgbImage,
    config: &OcrConfig,
) -> Result<Vec<DetBox>, OcrError> {
    let orig_w = img.width();
    let orig_h = img.height();
    if orig_w == 0 || orig_h == 0 {
        return Ok(Vec::new());
    }

    let params = DbParams::from(config);

    if config.det_tile_tall && orig_h > config.det_max_side {
        return detect_tiled(sessions, img, config, &params);
    }

    let mut boxes = detect_single(sessions, img, config, &params)?;
    sort_boxes(&mut boxes);
    Ok(boxes)
}

fn detect_single(
    sessions: &OrtSessions,
    img: &RgbImage,
    config: &OcrConfig,
    params: &DbParams,
) -> Result<Vec<DetBox>, OcrError> {
    let (pre_img, ratio_w, ratio_h) =
        resize_within_bounds(img, 30, config.det_max_side);
    let (det_w, det_h, nchw) = det_preprocess(&pre_img, config.det_min_side)?;
    let prob = sessions.run_det(nchw, det_h, det_w)?;

    let pre_w = pre_img.width() as f32;
    let pre_h = pre_img.height() as f32;
    let orig_w = img.width() as f32;
    let orig_h = img.height() as f32;

    let mut boxes = db_postprocess(&prob, det_w, det_h, pre_w, pre_h, params);
    for b in &mut boxes {
        for p in &mut b.quad {
            p[0] = (p[0] * ratio_w).clamp(0.0, (orig_w - 1.0).max(0.0));
            p[1] = (p[1] * ratio_h).clamp(0.0, (orig_h - 1.0).max(0.0));
        }
        b.quad = snap_axis_aligned(b.quad);
    }
    boxes.retain(|b| quad_width(&b.quad) > 3.0 && quad_height(&b.quad) > 3.0);
    Ok(boxes)
}

fn detect_tiled(
    sessions: &OrtSessions,
    img: &RgbImage,
    config: &OcrConfig,
    params: &DbParams,
) -> Result<Vec<DetBox>, OcrError> {
    let tile_h = config.det_max_side.max(config.det_min_side);
    let overlap = (tile_h / 8).max(160);
    let step = tile_h.saturating_sub(overlap).max(1);
    let total_h = img.height();
    let total_w = img.width();

    let mut all_boxes: Vec<DetBox> = Vec::new();
    let mut y = 0u32;
    loop {
        let h = (total_h - y).min(tile_h);
        let tile = imageops::crop_imm(img, 0, y, total_w, h).to_image();
        let mut tile_boxes = detect_single(sessions, &tile, config, params)?;
        for b in &mut tile_boxes {
            for p in &mut b.quad {
                p[1] += y as f32;
            }
        }
        merge_tile_boxes(&mut all_boxes, tile_boxes);
        if y + h >= total_h {
            break;
        }
        y += step;
    }

    sort_boxes(&mut all_boxes);
    Ok(all_boxes)
}

fn merge_tile_boxes(acc: &mut Vec<DetBox>, incoming: Vec<DetBox>) {
    for b in incoming {
        let dup = acc.iter_mut().find(|existing| box_iou(&existing.quad, &b.quad) > 0.5);
        if let Some(existing) = dup {
            if b.score > existing.score {
                *existing = b;
            }
        } else {
            acc.push(b);
        }
    }
}

fn box_iou(a: &Quad, b: &Quad) -> f32 {
    let rect = |q: &Quad| {
        let x0 = q.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        let x1 = q.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
        let y0 = q.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let y1 = q.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
        (x0, y0, x1, y1)
    };
    let (ax0, ay0, ax1, ay1) = rect(a);
    let (bx0, by0, bx1, by1) = rect(b);
    let ix0 = ax0.max(bx0);
    let iy0 = ay0.max(by0);
    let ix1 = ax1.min(bx1);
    let iy1 = ay1.min(by1);
    let iw = (ix1 - ix0).max(0.0);
    let ih = (iy1 - iy0).max(0.0);
    let inter = iw * ih;
    if inter <= 0.0 {
        return 0.0;
    }
    let area_a = (ax1 - ax0).max(0.0) * (ay1 - ay0).max(0.0);
    let area_b = (bx1 - bx0).max(0.0) * (by1 - by0).max(0.0);
    inter / (area_a + area_b - inter).max(1e-6)
}

/// Matches RapidOCR `resize_image_within_bounds` (rounds resized dims to multiples of 32).
fn resize_within_bounds(img: &RgbImage, min_side_len: u32, max_side_len: u32) -> (RgbImage, f32, f32) {
    let orig_w = img.width();
    let orig_h = img.height();
    let mut cur = img.clone();

    let max_val = cur.width().max(cur.height());
    if max_val > max_side_len {
        let ratio = max_side_len as f32 / max_val as f32;
        let rw = round_to_32(cur.width() as f32 * ratio).max(32);
        let rh = round_to_32(cur.height() as f32 * ratio).max(32);
        cur = imageops::resize(&cur, rw, rh, imageops::FilterType::Triangle);
    }

    let min_val = cur.width().min(cur.height());
    if min_val < min_side_len {
        let ratio = min_side_len as f32 / min_val as f32;
        let rw = round_to_32(cur.width() as f32 * ratio).max(32);
        let rh = round_to_32(cur.height() as f32 * ratio).max(32);
        cur = imageops::resize(&cur, rw, rh, imageops::FilterType::Triangle);
    }

    let ratio_w = orig_w as f32 / cur.width() as f32;
    let ratio_h = orig_h as f32 / cur.height() as f32;
    (cur, ratio_w, ratio_h)
}

/// Matches RapidOCR `DetPreProcess`: scale up if min side < `det_min_side`, round to 32,
/// convert RGB -> BGR, and normalize `(v / 255.0 - 0.5) / 0.5`.
fn det_preprocess(img: &RgbImage, det_min_side: u32) -> Result<(usize, usize, Vec<f32>), OcrError> {
    let w = img.width();
    let h = img.height();
    let min_side = w.min(h);
    let ratio = if min_side < det_min_side {
        det_min_side as f32 / min_side as f32
    } else {
        1.0
    };
    let resize_w = round_to_32(w as f32 * ratio).max(32);
    let resize_h = round_to_32(h as f32 * ratio).max(32);

    let resized = if resize_w == w && resize_h == h {
        std::borrow::Cow::Borrowed(img)
    } else {
        std::borrow::Cow::Owned(imageops::resize(
            img,
            resize_w,
            resize_h,
            imageops::FilterType::Triangle,
        ))
    };

    let rw = resize_w as usize;
    let rh = resize_h as usize;
    let plane = rw * rh;
    let mut nchw = vec![0.0f32; 3 * plane];
    let raw = resized.as_raw();

    for idx in 0..plane {
        let base = idx * 3;
        let r = raw[base] as f32;
        let g = raw[base + 1] as f32;
        let b = raw[base + 2] as f32;
        // BGR channel order to match RapidOCR / OpenCV input
        nchw[idx] = (b / 255.0 - 0.5) / 0.5;
        nchw[plane + idx] = (g / 255.0 - 0.5) / 0.5;
        nchw[2 * plane + idx] = (r / 255.0 - 0.5) / 0.5;
    }

    Ok((rw, rh, nchw))
}

fn round_to_32(v: f32) -> u32 {
    ((v / 32.0).round() as u32).saturating_mul(32)
}

/// Pure-Rust DBNet postprocessing: binarize, 2x2 dilate, 8-connected components,
/// rotating-calipers min-area rect, mean probability score, analytic unclip.
pub fn db_postprocess(
    prob: &[f32],
    w: usize,
    h: usize,
    dest_w: f32,
    dest_h: f32,
    params: &DbParams,
) -> Vec<DetBox> {
    if w == 0 || h == 0 || prob.len() < w * h {
        return Vec::new();
    }

    let mut mask = binarize(prob, w, h, params.thresh);
    if params.use_dilation {
        mask = dilate_2x2(&mask, w, h);
    }

    let components = connected_components_8(&mut mask, w, h, params.max_candidates);
    let mut boxes = Vec::with_capacity(components.len());

    for comp in components {
        let Some((rect_pts, short_side)) = min_area_rect(&comp) else {
            continue;
        };
        if short_side < params.min_size {
            continue;
        }

        let score = box_score_fast(prob, w, h, &rect_pts);
        if score < params.box_thresh {
            continue;
        }

        let expanded = unclip_rect(&rect_pts, params.unclip_ratio);
        let exp_short = quad_short_side(&expanded);
        if exp_short < params.min_size + 2.0 {
            continue;
        }

        let mut scaled = [[0.0f32; 2]; 4];
        for i in 0..4 {
            scaled[i][0] = (expanded[i][0] / w as f32 * dest_w)
                .round()
                .clamp(0.0, (dest_w - 1.0).max(0.0));
            scaled[i][1] = (expanded[i][1] / h as f32 * dest_h)
                .round()
                .clamp(0.0, (dest_h - 1.0).max(0.0));
        }

        let ordered = order_points_clockwise(scaled);
        if quad_width(&ordered) <= 3.0 || quad_height(&ordered) <= 3.0 {
            continue;
        }
        boxes.push(DetBox {
            quad: ordered,
            score,
        });
    }

    boxes
}

fn binarize(prob: &[f32], w: usize, h: usize, thresh: f32) -> Vec<u8> {
    prob[..w * h]
        .iter()
        .map(|&v| u8::from(v > thresh))
        .collect()
}

/// 2x2 dilation with OpenCV's default anchor `(1, 1)` on a 2x2 kernel:
/// `dst(x, y) = max(src(x-1..=x, y-1..=y))`.
fn dilate_2x2(bin: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = bin.to_vec();
    for y in 0..h {
        let row = y * w;
        let prev_row = y.saturating_sub(1) * w;
        for x in 0..w {
            let mut v = bin[row + x];
            if x > 0 {
                v |= bin[row + x - 1];
            }
            if y > 0 {
                v |= bin[prev_row + x];
                if x > 0 {
                    v |= bin[prev_row + x - 1];
                }
            }
            out[row + x] = v;
        }
    }
    out
}

fn connected_components_8(
    mask: &mut [u8],
    w: usize,
    h: usize,
    max_candidates: usize,
) -> Vec<Vec<[f32; 2]>> {
    let mut components = Vec::new();
    let mut stack = Vec::new();

    for sy in 0..h {
        for sx in 0..w {
            let start_idx = sy * w + sx;
            if mask[start_idx] == 0 {
                continue;
            }
            mask[start_idx] = 0;
            stack.push((sx, sy));
            let mut pts = Vec::new();

            while let Some((x, y)) = stack.pop() {
                pts.push([x as f32, y as f32]);
                let x0 = x.saturating_sub(1);
                let x1 = (x + 1).min(w - 1);
                let y0 = y.saturating_sub(1);
                let y1 = (y + 1).min(h - 1);
                for ny in y0..=y1 {
                    let row = ny * w;
                    for nx in x0..=x1 {
                        let idx = row + nx;
                        if mask[idx] != 0 {
                            mask[idx] = 0;
                            stack.push((nx, ny));
                        }
                    }
                }
            }

            components.push(pts);
            if components.len() >= max_candidates {
                return components;
            }
        }
    }

    components
}

/// Andrew's monotone chain convex hull in CCW order.
fn convex_hull(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| {
        a[0].total_cmp(&b[0])
            .then_with(|| a[1].total_cmp(&b[1]))
    });
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);

    if pts.len() <= 2 {
        return pts;
    }

    let cross = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| -> f32 {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };

    let mut lower = Vec::with_capacity(pts.len());
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }

    let mut upper = Vec::with_capacity(pts.len());
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Rotating calipers minimum-area bounding rectangle over component pixels.
/// Adds +0.5/-0.5 pixel-cell padding? No: matches `cv2.minAreaRect` on integer contour points
/// directly, returning `[tl, tr, br, bl]` and `short_side`.
fn min_area_rect(points: &[[f32; 2]]) -> Option<(Quad, f32)> {
    if points.is_empty() {
        return None;
    }
    let hull = convex_hull(points);
    if hull.is_empty() {
        return None;
    }
    if hull.len() == 1 {
        let p = hull[0];
        return Some(([p, p, p, p], 0.0));
    }
    if hull.len() == 2 {
        let a = hull[0];
        let b = hull[1];
        return Some(([a, b, b, a], 0.0));
    }

    let mut best_area = f32::INFINITY;
    let mut best_quad = [[0.0f32; 2]; 4];
    let mut best_short = 0.0f32;

    let n = hull.len();
    for i in 0..n {
        let p0 = hull[i];
        let p1 = hull[(i + 1) % n];
        let dx = p1[0] - p0[0];
        let dy = p1[1] - p0[1];
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 {
            continue;
        }
        let ux = dx / len;
        let uy = dy / len;
        let vx = -uy;
        let vy = ux;

        let mut min_u = f32::INFINITY;
        let mut max_u = f32::NEG_INFINITY;
        let mut min_v = f32::INFINITY;
        let mut max_v = f32::NEG_INFINITY;

        for &p in &hull {
            let u = p[0] * ux + p[1] * uy;
            let v = p[0] * vx + p[1] * vy;
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }

        let side_u = max_u - min_u;
        let side_v = max_v - min_v;
        let area = side_u * side_v;
        if area < best_area {
            best_area = area;
            best_short = side_u.min(side_v);
            let corner = |u: f32, v: f32| [u * ux + v * vx, u * uy + v * vy];
            best_quad = [
                corner(min_u, min_v),
                corner(max_u, min_v),
                corner(max_u, max_v),
                corner(min_u, max_v),
            ];
        }
    }

    if best_area.is_finite() {
        Some((order_points_clockwise(best_quad), best_short))
    } else {
        None
    }
}

/// Mean probability inside the quadrilateral (`box_score_fast`).
fn box_score_fast(prob: &[f32], w: usize, h: usize, quad: &Quad) -> f32 {
    let xmin = quad
        .iter()
        .map(|p| p[0])
        .fold(f32::INFINITY, f32::min)
        .floor()
        .clamp(0.0, (w - 1) as f32) as usize;
    let xmax = quad
        .iter()
        .map(|p| p[0])
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil()
        .clamp(0.0, (w - 1) as f32) as usize;
    let ymin = quad
        .iter()
        .map(|p| p[1])
        .fold(f32::INFINITY, f32::min)
        .floor()
        .clamp(0.0, (h - 1) as f32) as usize;
    let ymax = quad
        .iter()
        .map(|p| p[1])
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil()
        .clamp(0.0, (h - 1) as f32) as usize;

    let mut sum = 0.0f64;
    let mut count = 0usize;

    for y in ymin..=ymax {
        let py = y as f32;
        let row = y * w;
        for x in xmin..=xmax {
            let px = x as f32;
            if point_in_convex_quad(px, py, quad) {
                sum += prob[row + x] as f64;
                count += 1;
            }
        }
    }

    if count == 0 {
        0.0
    } else {
        (sum / count as f64) as f32
    }
}

fn point_in_convex_quad(px: f32, py: f32, q: &Quad) -> bool {
    let mut pos = false;
    let mut neg = false;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let cross = (b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0]);
        if cross > 1e-4 {
            pos = true;
        } else if cross < -1e-4 {
            neg = true;
        }
        if pos && neg {
            return false;
        }
    }
    true
}

/// Analytic DBNet unclip for a rectangle:
/// `distance = area * unclip_ratio / perimeter`, expanding each edge outward by `distance`.
fn unclip_rect(q: &Quad, unclip_ratio: f32) -> Quad {
    let w = dist(q[0], q[1]);
    let h = dist(q[0], q[3]);
    let area = w * h;
    let perimeter = 2.0 * (w + h);
    if perimeter <= 1e-6 {
        return *q;
    }
    let d = area * unclip_ratio / perimeter;

    let unit = |a: [f32; 2], b: [f32; 2]| -> [f32; 2] {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let l = (dx * dx + dy * dy).sqrt().max(1e-6);
        [dx / l, dy / l]
    };

    let u = unit(q[0], q[1]); // left -> right
    let v = unit(q[0], q[3]); // top -> bottom

    [
        [q[0][0] - d * u[0] - d * v[0], q[0][1] - d * u[1] - d * v[1]],
        [q[1][0] + d * u[0] - d * v[0], q[1][1] + d * u[1] - d * v[1]],
        [q[2][0] + d * u[0] + d * v[0], q[2][1] + d * u[1] + d * v[1]],
        [q[3][0] - d * u[0] + d * v[0], q[3][1] - d * u[1] + d * v[1]],
    ]
}

/// Orders 4 points as `[tl, tr, br, bl]` matching RapidOCR's `order_points_clockwise`.
pub fn order_points_clockwise(pts: Quad) -> Quad {
    let mut by_x = pts;
    by_x.sort_by(|a, b| a[0].total_cmp(&b[0]));

    let mut left = [by_x[0], by_x[1]];
    left.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let (tl, bl) = (left[0], left[1]);

    let mut right = [by_x[2], by_x[3]];
    right.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let (tr, br) = (right[0], right[1]);

    [tl, tr, br, bl]
}

/// Snaps boxes tilted by less than 0.5 degrees to crisp axis-aligned rectangles.
fn snap_axis_aligned(q: Quad) -> Quad {
    let dx = q[1][0] - q[0][0];
    let dy = q[1][1] - q[0][1];
    let angle_rad = dy.atan2(dx).abs();
    if angle_rad < 0.5f32.to_radians() {
        let min_x = q.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        let max_x = q.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
        let min_y = q.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let max_y = q.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
        [
            [min_x, min_y],
            [max_x, min_y],
            [max_x, max_y],
            [min_x, max_y],
        ]
    } else {
        q
    }
}

/// Sorts boxes top-to-bottom, left-to-right matching RapidOCR's `_BOX_SORT_Y_THRESHOLD = 10`.
fn sort_boxes(boxes: &mut Vec<DetBox>) {
    if boxes.is_empty() {
        return;
    }
    boxes.sort_by(|a, b| a.quad[0][1].total_cmp(&b.quad[0][1]));

    let mut line_ids = vec![0usize; boxes.len()];
    for i in 1..boxes.len() {
        let dy = boxes[i].quad[0][1] - boxes[i - 1].quad[0][1];
        line_ids[i] = line_ids[i - 1] + usize::from(dy >= 10.0);
    }

    let mut indexed: Vec<(usize, DetBox)> = line_ids.into_iter().zip(boxes.drain(..)).collect();
    indexed.sort_by(|(la, ba), (lb, bb)| {
        la.cmp(lb).then_with(|| ba.quad[0][0].total_cmp(&bb.quad[0][0]))
    });
    *boxes = indexed.into_iter().map(|(_, b)| b).collect();
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn quad_width(q: &Quad) -> f32 {
    dist(q[0], q[1]).max(dist(q[3], q[2]))
}

fn quad_height(q: &Quad) -> f32 {
    dist(q[0], q[3]).max(dist(q[1], q[2]))
}

fn quad_short_side(q: &Quad) -> f32 {
    quad_width(q).min(quad_height(q))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_postprocess_finds_and_unclips_synthetic_line() {
        let w = 120usize;
        let h = 60usize;
        let mut prob = vec![0.0f32; w * h];
        // Draw a crisp text-like block [20..80, 20..30]
        for y in 20..30 {
            for x in 20..80 {
                prob[y * w + x] = 0.92;
            }
        }
        let params = DbParams {
            thresh: 0.3,
            box_thresh: 0.5,
            unclip_ratio: 1.6,
            min_size: 3.0,
            max_candidates: 100,
            use_dilation: true,
        };
        let boxes = db_postprocess(&prob, w, h, w as f32, h as f32, &params);
        assert_eq!(boxes.len(), 1);
        let b = &boxes[0];
        assert!(b.score > 0.8);
        // Unclipped box should enclose the original 20..80 x 20..30 rectangle
        assert!(b.quad[0][0] < 20.0);
        assert!(b.quad[1][0] > 79.0);
        assert!(b.quad[0][1] < 20.0);
        assert!(b.quad[3][1] > 29.0);
    }

    #[test]
    fn db_postprocess_rejects_low_score_component() {
        let w = 80usize;
        let h = 40usize;
        let mut prob = vec![0.0f32; w * h];
        for y in 10..20 {
            for x in 10..50 {
                prob[y * w + x] = 0.35; // above thresh 0.3, below box_thresh 0.5
            }
        }
        let params = DbParams {
            thresh: 0.3,
            box_thresh: 0.5,
            unclip_ratio: 1.6,
            min_size: 3.0,
            max_candidates: 100,
            use_dilation: false,
        };
        let boxes = db_postprocess(&prob, w, h, w as f32, h as f32, &params);
        assert!(boxes.is_empty());
    }

    #[test]
    fn sort_boxes_groups_same_baseline_left_to_right() {
        let mk = |x: f32, y: f32| DetBox {
            quad: [[x, y], [x + 30.0, y], [x + 30.0, y + 12.0], [x, y + 12.0]],
            score: 0.9,
        };
        let mut boxes = vec![mk(200.0, 12.0), mk(20.0, 50.0), mk(40.0, 10.0)];
        sort_boxes(&mut boxes);
        assert_eq!(boxes[0].quad[0][0], 40.0);
        assert_eq!(boxes[1].quad[0][0], 200.0);
        assert_eq!(boxes[2].quad[0][1], 50.0);
    }
}
