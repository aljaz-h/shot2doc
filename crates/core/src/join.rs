use crate::{
    model::{Block, BlockKind, Issue, IssueKind, IssueState, JoinSeam},
    spell::{SpellChecker, iter_words, should_spellcheck_word},
};

/// Result of joining ordered per-page blocks across screenshot seams.
#[derive(Debug, Clone)]
pub struct JoinResult {
    pub blocks: Vec<Block>,
    pub seams: Vec<JoinSeam>,
    pub gap_issues: Vec<Issue>,
}

/// Normalizes text for conservative seam comparison (casefold, collapse whitespace, unify dashes/quotes).
pub fn normalize_for_match(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.trim().chars() {
        let mapped = match ch {
            '–' | '—' => '-',
            '„' | '“' | '”' | '«' | '»' => '"',
            '‚' | '‘' | '’' => '\'',
            _ => ch,
        };
        if mapped.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            for lc in mapped.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Extracts all ASCII/Unicode digit characters in order.
/// Rule: two lines with different digits never count as the same line.
pub fn extract_digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

pub fn levenshtein_chars(a: &str, b: &str) -> usize {
    let va: Vec<char> = a.chars().collect();
    let vb: Vec<char> = b.chars().collect();
    let n = va.len();
    let m = vb.len();
    let mut dp: Vec<usize> = (0..=m).collect();
    for i in 1..=n {
        let mut prev = dp[0];
        dp[0] = i;
        for j in 1..=m {
            let cur = dp[j];
            let cost = usize::from(va[i - 1] != vb[j - 1]);
            dp[j] = (dp[j] + 1).min(dp[j - 1] + 1).min(prev + cost);
            prev = cur;
        }
    }
    dp[m]
}

pub fn normalized_similarity(a: &str, b: &str) -> f32 {
    let la = a.chars().count();
    let lb = b.chars().count();
    let max_len = la.max(lb);
    if max_len == 0 {
        return 1.0;
    }
    let dist = levenshtein_chars(a, b);
    1.0 - (dist as f32 / max_len as f32)
}

fn block_text(b: &Block) -> String {
    b.runs.iter().map(|r| r.text.as_str()).collect()
}

/// Checks if two blocks represent the same content for seam overlap.
/// Returns `Some(similarity)` if compatible, `None` otherwise.
pub fn match_blocks(left: &Block, right: &Block) -> Option<f32> {
    if left.edited_by_user || right.edited_by_user {
        return None;
    }
    match (left.kind, right.kind) {
        (BlockKind::Picture, BlockKind::Picture) => return Some(1.0),
        (BlockKind::Picture, _) | (_, BlockKind::Picture) => return None,
        _ => {}
    }

    let lt = block_text(left);
    let rt = block_text(right);
    if extract_digits(&lt) != extract_digits(&rt) {
        return None;
    }

    let ln = normalize_for_match(&lt);
    let rn = normalize_for_match(&rt);
    if ln.is_empty() || rn.is_empty() {
        return None;
    }

    let sim = normalized_similarity(&ln, &rn);
    let either_cut = left.cut_off || right.cut_off;
    let thresh = if either_cut { 0.62 } else { 0.80 };
    if sim >= thresh {
        return Some(sim);
    }

    // Also allow cut-off prefix/suffix match when at least 14 chars at start or end match strongly
    if either_cut {
        let min_len = ln.chars().count().min(rn.chars().count());
        if min_len >= 16 {
            let l_pref: String = ln.chars().take(14).collect();
            let r_pref: String = rn.chars().take(14).collect();
            if normalized_similarity(&l_pref, &r_pref) >= 0.85 {
                return Some(sim.max(0.70));
            }
        }
    }

    None
}

#[derive(Debug, Clone)]
pub struct SeamMatch {
    pub overlap_len: usize,
    pub right_skip: usize,
    pub avg_similarity: f32,
}

/// Handles a wrapped multi-line block truncated at the very top (`at_left_bottom = false`)
/// or bottom (`at_left_bottom = true`) edge of a seam. Digits must strictly match as a
/// prefix/suffix, and at least 18 chars must overlap.
fn match_edge_wrapped_block(
    left: &Block,
    right: &Block,
    at_left_bottom: bool,
    min_chars: usize,
) -> Option<f32> {
    if left.edited_by_user || right.edited_by_user {
        return None;
    }
    if left.kind == BlockKind::Picture || right.kind == BlockKind::Picture {
        return None;
    }
    let lt = block_text(left);
    let rt = block_text(right);
    let ld = extract_digits(&lt);
    let rd = extract_digits(&rt);

    let ln: Vec<char> = normalize_for_match(&lt).chars().collect();
    let rn: Vec<char> = normalize_for_match(&rt).chars().collect();
    let (short_c, long_c, short_d, long_d) = if ln.len() <= rn.len() {
        (&ln, &rn, &ld, &rd)
    } else {
        (&rn, &ln, &rd, &ld)
    };
    if short_c.len() < min_chars || long_c.len() < short_c.len() {
        return None;
    }
    if short_d.len() > long_d.len() {
        return None;
    }
    let digits_ok = if at_left_bottom {
        long_d.starts_with(short_d.as_str())
    } else {
        long_d.ends_with(short_d.as_str())
    };
    if !digits_ok {
        return None;
    }

    let short_str: String = short_c.iter().collect();
    let slice_str: String = if at_left_bottom {
        long_c[..short_c.len()].iter().collect()
    } else {
        long_c[long_c.len() - short_c.len()..].iter().collect()
    };
    let sim = normalized_similarity(&short_str, &slice_str);
    if sim >= 0.80 {
        Some(sim * 0.90)
    } else {
        None
    }
}

/// Finds the longest conservative seam overlap where `left` ends and `right` begins.
/// Also handles up to 2 clipped/partial top-edge fragments on `right` when >=4 solid
/// consecutive blocks align cleanly right below them.
pub fn find_seam_overlap(left: &[Block], right: &[Block]) -> Option<SeamMatch> {
    let max_k = left.len().min(right.len()).min(32);
    for r_skip in 0..=2usize {
        if r_skip > 0 {
            if right.len() <= r_skip + 4 {
                continue;
            }
            // Only skip top-edge blocks if every skipped block is cut off or a tiny sliced fragment
            let all_fragment = right[..r_skip].iter().all(|b| {
                !b.edited_by_user
                    && b.kind != BlockKind::Picture
                    && (b.cut_off || block_text(b).chars().count() <= 16)
            });
            if !all_fragment {
                continue;
            }
        }
        let r_avail = &right[r_skip..];
        let k_limit = max_k.min(r_avail.len());
        let min_solid = if r_skip == 0 { 2 } else { 4 };

        for k in (1..=k_limit).rev() {
            let l_slice = &left[left.len() - k..];
            let r_slice = &r_avail[..k];

            let mut all_match = true;
            let mut sim_sum = 0.0f32;
            let mut solid_text_matches = 0usize;
            let mut max_solid_chars = 0usize;
            let edge_min = if k >= 5 { 6 } else { 18 };

            for (i, (lb, rb)) in l_slice.iter().zip(r_slice.iter()).enumerate() {
                let sim_opt = match_blocks(lb, rb).or_else(|| {
                    if k >= 2 && i == k - 1 {
                        match_edge_wrapped_block(lb, rb, true, edge_min)
                    } else if k >= 2 && i == 0 {
                        match_edge_wrapped_block(lb, rb, false, edge_min)
                    } else {
                        None
                    }
                });
                let Some(sim) = sim_opt else {
                    all_match = false;
                    break;
                };
                sim_sum += sim;
                if lb.kind != BlockKind::Picture && !lb.cut_off && !rb.cut_off {
                    solid_text_matches += 1;
                    let len = normalize_for_match(&block_text(lb))
                        .chars()
                        .count()
                        .max(normalize_for_match(&block_text(rb)).chars().count());
                    max_solid_chars = max_solid_chars.max(len);
                }
            }

            if !all_match {
                continue;
            }

            // Minimum confirmation (§5.7): >=2 non-cut-off blocks OR 1 long distinctive block (>=24 chars)
            let confirmed = if r_skip == 0 {
                solid_text_matches >= min_solid || max_solid_chars >= 24
            } else {
                solid_text_matches >= min_solid
            };
            if confirmed {
                return Some(SeamMatch {
                    overlap_len: k,
                    right_skip: r_skip,
                    avg_similarity: sim_sum / k as f32,
                });
            }
        }
    }
    None
}

fn unknown_word_count(b: &Block, spell: Option<&dyn SpellChecker>) -> usize {
    let Some(sp) = spell else {
        return 0;
    };
    let txt = block_text(b);
    iter_words(&txt)
        .into_iter()
        .filter(|(w, _, _)| should_spellcheck_word(w) && !sp.check(w))
        .count()
}

/// Picks the best copy between two overlapping blocks (§5.7):
/// 1. Complete (`!cut_off`) beats cut-off
/// 2. For `Picture`, larger area beats smaller (partial) picture
/// 3. Fewer unknown dictionary words
/// 4. Longer text (captures missing trailing words), preserving rejected text in `alternatives`.
fn choose_better_block(left: &Block, right: &Block, spell: Option<&dyn SpellChecker>) -> Block {
    if left.kind == BlockKind::Picture && right.kind == BlockKind::Picture {
        let la = left.source_refs.first().map(|r| r.r#box.area()).unwrap_or(0.0);
        let ra = right.source_refs.first().map(|r| r.r#box.area()).unwrap_or(0.0);
        let mut winner = if ra > la { right.clone() } else { left.clone() };
        let loser = if ra > la { left } else { right };
        for sr in &loser.source_refs {
            if !winner.source_refs.contains(sr) {
                winner.source_refs.push(sr.clone());
            }
        }
        return winner;
    }

    let left_wins = match (left.cut_off, right.cut_off) {
        (false, true) => true,
        (true, false) => false,
        _ => {
            let lu = unknown_word_count(left, spell);
            let ru = unknown_word_count(right, spell);
            if lu != ru {
                lu < ru
            } else {
                let lt = block_text(left).chars().count();
                let rt = block_text(right).chars().count();
                lt >= rt
            }
        }
    };

    let (mut winner, loser) = if left_wins {
        (left.clone(), right)
    } else {
        (right.clone(), left)
    };

    let win_txt = block_text(&winner);
    let lose_txt = block_text(loser);
    if !lose_txt.is_empty() && lose_txt != win_txt && !winner.alternatives.contains(&lose_txt) {
        winner.alternatives.push(lose_txt);
    }
    for alt in &loser.alternatives {
        if !winner.alternatives.contains(alt) {
            winner.alternatives.push(alt.clone());
        }
    }
    for sr in &loser.source_refs {
        if !winner.source_refs.contains(sr) {
            winner.source_refs.push(sr.clone());
        }
    }
    // Prefer heading/bullet over accidental paragraph when one copy is clearly classified
    if winner.kind == BlockKind::Paragraph && loser.kind != BlockKind::Paragraph {
        winner.kind = loser.kind;
        winner.level = loser.level;
    }
    winner
}

/// Joins ordered per-page block slices into a single document, obeying:
/// - `existing_seams` (`kept_both == true` undoes/keeps both copies at that seam)
/// - Hand-edited blocks are never automatically deduplicated
/// - Missing overlap generates a `PossibleGap` issue
pub fn join_ordered_pages(
    page_ids: &[String],
    page_blocks: &[Vec<Block>],
    existing_seams: &[JoinSeam],
    spell: Option<&dyn SpellChecker>,
) -> JoinResult {
    if page_blocks.is_empty() {
        return JoinResult {
            blocks: Vec::new(),
            seams: Vec::new(),
            gap_issues: Vec::new(),
        };
    }

    let mut acc: Vec<Block> = page_blocks[0].clone();
    let mut seams: Vec<JoinSeam> = Vec::with_capacity(page_blocks.len().saturating_sub(1));
    let mut gap_issues: Vec<Issue> = Vec::new();

    for idx in 1..page_blocks.len() {
        let left_id = &page_ids[idx - 1];
        let right_id = &page_ids[idx];
        let right = &page_blocks[idx];

        let kept_both = existing_seams
            .iter()
            .find(|s| &s.left_image_id == left_id && &s.right_image_id == right_id)
            .is_some_and(|s| s.kept_both);

        if kept_both {
            seams.push(JoinSeam {
                id: format!("seam-{}-{}", idx - 1, idx),
                left_image_id: left_id.clone(),
                right_image_id: right_id.clone(),
                overlap_blocks: 0,
                kept_both: true,
                has_gap: false,
                confidence: 0.0,
            });
            acc.extend(right.iter().cloned());
            continue;
        }

        if let Some(m) = find_seam_overlap(&acc, right) {
            let start = acc.len() - m.overlap_len;
            for j in 0..m.overlap_len {
                acc[start + j] = choose_better_block(&acc[start + j], &right[m.right_skip + j], spell);
            }
            acc.extend(right[m.right_skip + m.overlap_len..].iter().cloned());
            seams.push(JoinSeam {
                id: format!("seam-{}-{}", idx - 1, idx),
                left_image_id: left_id.clone(),
                right_image_id: right_id.clone(),
                overlap_blocks: m.overlap_len,
                kept_both: false,
                has_gap: false,
                confidence: m.avg_similarity,
            });
        } else {
            let anchor_block_id = acc
                .last()
                .or_else(|| right.first())
                .map(|b| b.id.clone())
                .unwrap_or_default();
            gap_issues.push(Issue {
                id: format!("iss-gap-{idx}"),
                block_id: anchor_block_id,
                range: [0, 0],
                kind: IssueKind::PossibleGap,
                reason: format!(
                    "Something may be missing here, between screenshots {} and {}.",
                    idx,
                    idx + 1
                ),
                suggestions: Vec::new(),
                state: IssueState::Open,
            });
            seams.push(JoinSeam {
                id: format!("seam-{}-{}", idx - 1, idx),
                left_image_id: left_id.clone(),
                right_image_id: right_id.clone(),
                overlap_blocks: 0,
                kept_both: false,
                has_gap: true,
                confidence: 0.0,
            });
            acc.extend(right.iter().cloned());
        }
    }

    JoinResult {
        blocks: acc,
        seams,
        gap_issues,
    }
}

/// Marks a seam as `kept_both` (undoing a join) and rebuilds the joined document cleanly.
pub fn toggle_join_seam_undo(
    page_ids: &[String],
    page_blocks: &[Vec<Block>],
    seams: &mut [JoinSeam],
    seam_id: &str,
    keep_both: bool,
    spell: Option<&dyn SpellChecker>,
) -> JoinResult {
    if let Some(s) = seams.iter_mut().find(|s| s.id == seam_id) {
        s.kept_both = keep_both;
    }
    join_ordered_pages(page_ids, page_blocks, seams, spell)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Rect, Run, SourceRef};

    fn mk_blk(id: &str, kind: BlockKind, txt: &str, cut_off: bool, edited: bool) -> Block {
        Block {
            id: id.to_string(),
            kind,
            level: 0,
            runs: vec![Run {
                text: txt.to_string(),
                bold: false,
                italic: false,
                highlight: None,
                color: None,
            }],
            source_refs: vec![SourceRef {
                image_id: "img".to_string(),
                r#box: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 100.0,
                    height: 20.0,
                },
            }],
            alternatives: Vec::new(),
            edited_by_user: edited,
            cut_off,
        }
    }

    #[test]
    fn different_digits_never_merge() {
        let a = vec![
            mk_blk("a1", BlockKind::Bullet, "Prvi korak traja 4 ure v sobi.", false, false),
            mk_blk("a2", BlockKind::Bullet, "Drugi korak traja 12 minut.", false, false),
        ];
        let b = vec![
            mk_blk("b1", BlockKind::Bullet, "Prvi korak traja 6 ure v sobi.", false, false),
            mk_blk("b2", BlockKind::Bullet, "Drugi korak traja 14 minut.", false, false),
        ];
        assert!(find_seam_overlap(&a, &b).is_none());
    }

    #[test]
    fn edited_blocks_are_never_removed_automatically() {
        let a = vec![mk_blk(
            "a1",
            BlockKind::Bullet,
            "Dovolj dolga enaka vrstica za ujemanje.",
            false,
            true,
        )];
        let b = vec![mk_blk(
            "b1",
            BlockKind::Bullet,
            "Dovolj dolga enaka vrstica za ujemanje.",
            false,
            false,
        )];
        assert!(find_seam_overlap(&a, &b).is_none());
    }

    #[test]
    fn join_picks_complete_copy_and_can_be_undone() {
        let p1 = vec![
            mk_blk("1a", BlockKind::Heading, "UVOD", false, false),
            mk_blk(
                "1b",
                BlockKind::Bullet,
                "Prva dolga vrstica brez napak.",
                false,
                false,
            ),
            mk_blk(
                "1c",
                BlockKind::Bullet,
                "Obviada imunski sistem aostitelia.",
                true,
                false,
            ),
        ];
        let p2 = vec![
            mk_blk(
                "2a",
                BlockKind::Bullet,
                "Prva dolga vrstica brez napak.",
                false,
                false,
            ),
            mk_blk(
                "2b",
                BlockKind::Bullet,
                "Obvlada imunski sistem gostitelja.",
                false,
                false,
            ),
            mk_blk("2c", BlockKind::Bullet, "Naslednja nova vrstica.", false, false),
        ];

        let ids = vec!["p1".to_string(), "p2".to_string()];
        let pages = vec![p1, p2];
        let mut res = join_ordered_pages(&ids, &pages, &[], None);
        assert_eq!(res.blocks.len(), 4);
        assert_eq!(res.blocks[2].runs[0].text, "Obvlada imunski sistem gostitelja.");
        assert_eq!(
            res.blocks[2].alternatives,
            vec!["Obviada imunski sistem aostitelia.".to_string()]
        );

        let undone = toggle_join_seam_undo(&ids, &pages, &mut res.seams, "seam-0-1", true, None);
        assert_eq!(undone.blocks.len(), 6);
    }

    #[test]
    fn missing_middle_produces_possible_gap_issue() {
        let p1 = vec![mk_blk("1a", BlockKind::Bullet, "Začetek prve strani z dolgim besedilom.", false, false)];
        let p3 = vec![mk_blk("3a", BlockKind::Bullet, "Popolnoma drugo besedilo na tretji strani.", false, false)];
        let ids = vec!["p1".to_string(), "p3".to_string()];
        let res = join_ordered_pages(&ids, &[p1, p3], &[], None);
        assert_eq!(res.blocks.len(), 2);
        assert_eq!(res.gap_issues.len(), 1);
        assert_eq!(res.gap_issues[0].kind, IssueKind::PossibleGap);
    }

    #[test]
    fn wrapped_edge_block_join_prefers_longer_complete_copy() {
        let p1 = vec![
            mk_blk("1a", BlockKind::Bullet, "Prva skupna vrstica na zaslonu.", false, false),
            mk_blk("1b", BlockKind::Bullet, "Druga skupna vrstica brez napak.", false, false),
            mk_blk(
                "1c",
                BlockKind::Bullet,
                "Bolnika z nalezljivo boleznijo namestimo v enoposteljno",
                false,
                false,
            ),
        ];
        let p2 = vec![
            mk_blk("2a", BlockKind::Bullet, "Prva skupna vrstica na zaslonu.", false, false),
            mk_blk("2b", BlockKind::Bullet, "Druga skupna vrstica brez napak.", false, false),
            mk_blk(
                "2c",
                BlockKind::Bullet,
                "Bolnika z nalezljivo boleznijo namestimo v enoposteljno sobo z zračenjem.",
                false,
                false,
            ),
            mk_blk("2d", BlockKind::Bullet, "Naslednji stavek po preklopu.", false, false),
        ];
        let res = join_ordered_pages(
            &["p1".to_string(), "p2".to_string()],
            &[p1, p2],
            &[],
            None,
        );
        assert_eq!(res.blocks.len(), 4);
        assert_eq!(res.gap_issues.len(), 0);
        assert_eq!(
            res.blocks[2].runs[0].text,
            "Bolnika z nalezljivo boleznijo namestimo v enoposteljno sobo z zračenjem."
        );
    }
}
