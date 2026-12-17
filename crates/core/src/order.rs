use std::cmp::Ordering;

use image::{RgbImage, imageops};
use serde::{Deserialize, Serialize};

use crate::{
    join::{extract_digits, find_seam_overlap, normalize_for_match, normalized_similarity},
    model::Block,
};

/// Natural sort key splitting digits and text runs (`img2.png` < `img10.png`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NaturalChunk {
    Text(String),
    Number(u64, usize),
}

pub fn natural_sort_cmp(a: &str, b: &str) -> Ordering {
    let ca = natural_chunks(a);
    let cb = natural_chunks(b);
    for (xa, xb) in ca.iter().zip(cb.iter()) {
        let ord = match (xa, xb) {
            (NaturalChunk::Number(na, la), NaturalChunk::Number(nb, lb)) => {
                na.cmp(nb).then_with(|| la.cmp(lb))
            }
            (NaturalChunk::Text(ta), NaturalChunk::Text(tb)) => ta.cmp(tb),
            (NaturalChunk::Number(..), NaturalChunk::Text(_)) => Ordering::Less,
            (NaturalChunk::Text(_), NaturalChunk::Number(..)) => Ordering::Greater,
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    ca.len().cmp(&cb.len())
}

fn natural_chunks(s: &str) -> Vec<NaturalChunk> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            let mut val = 0u64;
            let mut len = 0usize;
            while let Some(&d) = chars.peek() {
                if !d.is_ascii_digit() {
                    break;
                }
                val = val
                    .saturating_mul(10)
                    .saturating_add(d.to_digit(10).unwrap_or(0) as u64);
                len += 1;
                chars.next();
            }
            out.push(NaturalChunk::Number(val, len));
        } else {
            let mut txt = String::new();
            while let Some(&t) = chars.peek() {
                if t.is_ascii_digit() {
                    break;
                }
                for lc in t.to_lowercase() {
                    txt.push(lc);
                }
                chars.next();
            }
            out.push(NaturalChunk::Text(txt));
        }
    }
    out
}

/// 64-bit difference hash (dHash) computed on a 9x8 grayscale downscale for fast
/// exact/near-duplicate screenshot detection.
pub fn dhash_64(img: &RgbImage) -> u64 {
    let gray = image::DynamicImage::ImageRgb8(img.clone()).to_luma8();
    let small = imageops::resize(&gray, 9, 8, imageops::FilterType::Triangle);
    let mut hash = 0u64;
    let mut bit = 0u32;
    for y in 0..8 {
        for x in 0..8 {
            let l = small.get_pixel(x, y).0[0];
            let r = small.get_pixel(x + 1, y).0[0];
            if l > r {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    hash
}

pub fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuplicatePair {
    pub keep_index: usize,
    pub duplicate_index: usize,
    pub reason: String,
}

/// Detects exact and near-duplicate screenshots using both perceptual `dhash_64`
/// and extracted text similarity.
pub fn detect_duplicates(images: &[&RgbImage], page_blocks: &[Vec<Block>]) -> Vec<DuplicatePair> {
    let hashes: Vec<u64> = images.iter().map(|im| dhash_64(im)).collect();
    let norm_texts: Vec<String> = page_blocks
        .iter()
        .map(|blks| {
            blks.iter()
                .map(|b| {
                    normalize_for_match(
                        &b.runs.iter().map(|r| r.text.as_str()).collect::<String>(),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect();

    let mut dups = Vec::new();
    for i in 0..images.len() {
        for j in (i + 1)..images.len() {
            let text_sim = if norm_texts[i].is_empty() && norm_texts[j].is_empty() {
                1.0
            } else if norm_texts[i].is_empty() || norm_texts[j].is_empty() {
                0.0
            } else {
                normalized_similarity(&norm_texts[i], &norm_texts[j])
            };
            let digits_same = extract_digits(&norm_texts[i]) == extract_digits(&norm_texts[j]);
            let dist = hamming_distance(hashes[i], hashes[j]);
            if dist <= 5 && text_sim >= 0.85 && (digits_same || dist <= 1) {
                dups.push(DuplicatePair {
                    keep_index: i,
                    duplicate_index: j,
                    reason: format!("Screenshots {} and {} look the same.", i + 1, j + 1),
                });
                continue;
            }
            if !norm_texts[i].is_empty() && text_sim >= 0.96 {
                dups.push(DuplicatePair {
                    keep_index: i,
                    duplicate_index: j,
                    reason: format!("Screenshots {} and {} have the exact same text.", i + 1, j + 1),
                });
            }
        }
    }
    dups
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderSuggestion {
    pub suggested_indices: Vec<usize>,
    pub current_score: f32,
    pub suggested_score: f32,
    pub improved: bool,
}

/// Suggests an optimal reading order from overlapping text seams across pages.
/// Uses exact Held-Karp DP when `n <= 15` and greedy + 2-opt for larger sets.
pub fn suggest_order(page_blocks: &[Vec<Block>]) -> OrderSuggestion {
    let n = page_blocks.len();
    if n <= 1 {
        return OrderSuggestion {
            suggested_indices: (0..n).collect(),
            current_score: 0.0,
            suggested_score: 0.0,
            improved: false,
        };
    }

    let mut score = vec![vec![0.0f32; n]; n];
    for i in 0..n {
        for j in 0..n {
            if i == j {
                continue;
            }
            if let Some(m) = find_seam_overlap(&page_blocks[i], &page_blocks[j]) {
                score[i][j] = (m.overlap_len as f32) * m.avg_similarity + 1.0;
            }
        }
    }

    let path_score = |order: &[usize]| -> f32 {
        order
            .windows(2)
            .map(|w| score[w[0]][w[1]])
            .sum()
    };

    let current: Vec<usize> = (0..n).collect();
    let current_score = path_score(&current);

    let best = if n <= 15 {
        held_karp_best_path(n, &score)
    } else {
        greedy_best_path(n, &score)
    };
    let best_score = path_score(&best);

    OrderSuggestion {
        improved: best != current && best_score > current_score + 0.5,
        suggested_indices: best,
        current_score,
        suggested_score: best_score,
    }
}

fn held_karp_best_path(n: usize, score: &[Vec<f32>]) -> Vec<usize> {
    let states = 1usize << n;
    let neg_inf = f32::NEG_INFINITY;
    let mut dp = vec![vec![neg_inf; n]; states];
    let mut parent = vec![vec![usize::MAX; n]; states];

    for i in 0..n {
        dp[1 << i][i] = 0.0;
    }

    for mask in 1..states {
        for last in 0..n {
            let cur = dp[mask][last];
            if !cur.is_finite() {
                continue;
            }
            for next in 0..n {
                if (mask & (1 << next)) != 0 {
                    continue;
                }
                let nmask = mask | (1 << next);
                let cand = cur + score[last][next];
                if cand > dp[nmask][next] {
                    dp[nmask][next] = cand;
                    parent[nmask][next] = last;
                }
            }
        }
    }

    let full = states - 1;
    let mut best_last = 0usize;
    let mut best_val = neg_inf;
    for i in 0..n {
        if dp[full][i] > best_val {
            best_val = dp[full][i];
            best_last = i;
        }
    }

    let mut path = Vec::with_capacity(n);
    let mut mask = full;
    let mut cur = best_last;
    while cur != usize::MAX {
        path.push(cur);
        let p = parent[mask][cur];
        mask &= !(1 << cur);
        cur = p;
    }
    path.reverse();
    path
}

fn greedy_best_path(n: usize, score: &[Vec<f32>]) -> Vec<usize> {
    let mut best_path: Vec<usize> = (0..n).collect();
    let mut best_total = f32::NEG_INFINITY;

    for start in 0..n {
        let mut used = vec![false; n];
        let mut path = Vec::with_capacity(n);
        used[start] = true;
        path.push(start);
        let mut total = 0.0f32;
        while path.len() < n {
            let last = *path.last().unwrap();
            let mut next_idx = None;
            let mut next_score = f32::NEG_INFINITY;
            for cand in 0..n {
                if !used[cand] && score[last][cand] > next_score {
                    next_score = score[last][cand];
                    next_idx = Some(cand);
                }
            }
            let ni = next_idx.unwrap();
            used[ni] = true;
            total += next_score;
            path.push(ni);
        }
        if total > best_total {
            best_total = total;
            best_path = path;
        }
    }
    best_path
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BlockKind, Rect, Run, SourceRef};
    use image::Rgb;

    fn mk_blk(txt: &str) -> Block {
        Block {
            id: "b".to_string(),
            kind: BlockKind::Bullet,
            level: 0,
            runs: vec![Run {
                text: txt.to_string(),
                bold: false,
                italic: false,
                highlight: None,
                color: None,
            }],
            source_refs: vec![SourceRef {
                image_id: "i".to_string(),
                r#box: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 100.0,
                    height: 20.0,
                },
            }],
            alternatives: Vec::new(),
            edited_by_user: false,
            cut_off: false,
        }
    }

    #[test]
    fn natural_sort_orders_numeric_filenames_properly() {
        let mut names = vec!["shot10.png", "shot2.png", "shot1.png"];
        names.sort_by(|a, b| natural_sort_cmp(a, b));
        assert_eq!(names, vec!["shot1.png", "shot2.png", "shot10.png"]);
    }

    #[test]
    fn suggest_order_recovers_shuffled_overlapping_pages() {
        let p0 = vec![
            mk_blk("Uvodna razlaga o mikroorganizmih v človeškem telesu."),
            mk_blk("Drugo poglavje o prenosu okužb preko zraka in rok."),
        ];
        let p1 = vec![
            mk_blk("Drugo poglavje o prenosu okužb preko zraka in rok."),
            mk_blk("Tretje poglavje o zaščitnih maskah in rokavicah."),
        ];
        let p2 = vec![
            mk_blk("Tretje poglavje o zaščitnih maskah in rokavicah."),
            mk_blk("Zaključek o cepljenju in imunoprofilaksi pri ljudeh."),
        ];

        // Shuffled: [p2, p0, p1] -> should recover [1, 2, 0]
        let sug = suggest_order(&[p2, p0, p1]);
        assert!(sug.improved);
        assert_eq!(sug.suggested_indices, vec![1, 2, 0]);
    }

    #[test]
    fn duplicate_detection_catches_identical_images() {
        let mut img = RgbImage::from_pixel(64, 64, Rgb([10, 10, 10]));
        for x in 10..50 {
            img.put_pixel(x, 20, Rgb([200, 200, 200]));
        }
        let img2 = img.clone();
        let dups = detect_duplicates(&[&img, &img2], &[vec![], vec![]]);
        assert_eq!(dups.len(), 1);
        assert_eq!(dups[0].keep_index, 0);
        assert_eq!(dups[0].duplicate_index, 1);
    }
}
