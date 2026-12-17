use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

use thiserror::Error;

use crate::model::{Block, BlockKind, Issue, IssueKind, IssueState};

#[derive(Debug, Error)]
pub enum SpellError {
    #[error("failed to read dictionary file {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("failed to parse Hunspell dictionary: {0}")]
    Parse(String),
}

pub trait SpellChecker: Send + Sync {
    fn check(&self, word: &str) -> bool;
    fn suggest(&self, word: &str, max: usize) -> Vec<String>;
}

/// Fallback checker when no dictionary is loaded.
pub struct NoopSpellChecker;

impl SpellChecker for NoopSpellChecker {
    fn check(&self, _word: &str) -> bool {
        true
    }

    fn suggest(&self, _word: &str, _max: usize) -> Vec<String> {
        Vec::new()
    }
}

pub struct HunspellChecker {
    dict: spellbook::Dictionary,
}

impl HunspellChecker {
    pub fn load_from_dir(dict_dir: &Path) -> Result<Self, SpellError> {
        let aff_path = dict_dir.join("sl_SI.aff");
        let dic_path = dict_dir.join("sl_SI.dic");
        Self::load_files(&aff_path, &dic_path)
    }

    pub fn load_files(aff_path: &Path, dic_path: &Path) -> Result<Self, SpellError> {
        let aff_bytes = fs::read(aff_path).map_err(|source| SpellError::Io {
            path: aff_path.display().to_string(),
            source,
        })?;
        let dic_bytes = fs::read(dic_path).map_err(|source| SpellError::Io {
            path: dic_path.display().to_string(),
            source,
        })?;

        let is_iso_latin2 = aff_bytes
            .split(|&b| b == b'\n')
            .take(10)
            .any(|line| {
                let s = String::from_utf8_lossy(line);
                let u = s.trim().to_ascii_uppercase();
                u == "SET ISO8859-2" || u == "SET ISO-8859-2"
            });

        let (aff_str, dic_str) = if is_iso_latin2 {
            let aff_utf8 = decode_iso8859_2(&aff_bytes)
                .replacen("SET ISO8859-2", "SET UTF-8", 1)
                .replacen("SET ISO-8859-2", "SET UTF-8", 1);
            let dic_utf8 = decode_iso8859_2(&dic_bytes);
            (aff_utf8, dic_utf8)
        } else {
            let aff_utf8 = String::from_utf8_lossy(&aff_bytes)
                .trim_start_matches('\u{feff}')
                .to_string();
            let dic_utf8 = String::from_utf8_lossy(&dic_bytes)
                .trim_start_matches('\u{feff}')
                .to_string();
            (aff_utf8, dic_utf8)
        };

        let dict = spellbook::Dictionary::new(&aff_str, &dic_str)
            .map_err(|e| SpellError::Parse(format!("{e:?}")))?;
        Ok(Self { dict })
    }
}

impl SpellChecker for HunspellChecker {
    fn check(&self, word: &str) -> bool {
        if self.dict.check(word) {
            return true;
        }
        // Also accept lowercase if title-cased at sentence start
        let lower = word.to_lowercase();
        if lower != word && self.dict.check(&lower) {
            return true;
        }
        false
    }

    fn suggest(&self, word: &str, max: usize) -> Vec<String> {
        let mut out = Vec::new();
        self.dict.suggest(word, &mut out);
        out.truncate(max);
        out
    }
}

/// Complete ISO-8859-2 (Latin-2) 0xA0..=0xFF mapping to Unicode code points.
#[rustfmt::skip]
const ISO8859_2_UPPER: [char; 96] = [
    '\u{00A0}', 'Ą', '˘', 'Ł', '¤', 'Ľ', 'Ś', '§', '¨', 'Š', 'Ş', 'Ť', 'Ź', '\u{00AD}', 'Ž', 'Ż',
    '°', 'ą', '˛', 'ł', '´', 'ľ', 'ś', 'ˇ', '¸', 'š', 'ş', 'ť', 'ź', '˝', 'ž', 'ż',
    'Ŕ', 'Á', 'Â', 'Ă', 'Ä', 'Ĺ', 'Ć', 'Ç', 'Č', 'É', 'Ę', 'Ë', 'Ě', 'Í', 'Î', 'Ď',
    'Đ', 'Ń', 'Ň', 'Ó', 'Ô', 'Ő', 'Ö', '×', 'Ř', 'Ů', 'Ú', 'Ű', 'Ü', 'Ý', 'Ţ', 'ß',
    'ŕ', 'á', 'â', 'ă', 'ä', 'ĺ', 'ć', 'ç', 'č', 'é', 'ę', 'ë', 'ě', 'í', 'î', 'ď',
    'đ', 'ń', 'ň', 'ó', 'ô', 'ő', 'ö', '÷', 'ř', 'ů', 'ú', 'ű', 'ü', 'ý', 'ţ', '˙',
];

fn decode_iso8859_2(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() + bytes.len() / 8);
    for &b in bytes {
        if b < 0x80 {
            s.push(b as char);
        } else if b < 0xA0 {
            s.push(char::from(b));
        } else {
            s.push(ISO8859_2_UPPER[(b - 0xA0) as usize]);
        }
    }
    s
}

const KNOWN_ABBREVS: &[&str] = &[
    "npr", "oz", "zdr", "tel", "vit", "med", "bol", "nal", "dr", "prof", "itd", "ipd", "št",
    "str", "tj", "ph", "cm", "mm", "km", "kg", "mg", "ml", "dl", "ur", "min", "sek",
];

pub fn is_known_abbreviation(word_no_punct: &str) -> bool {
    let low = word_no_punct.to_lowercase();
    KNOWN_ABBREVS.contains(&low.as_str())
}

/// Filters out numbers, single characters, acronyms, and common abbreviations so
/// spellcheck does not flood the user with false marks (§7).
pub fn should_spellcheck_word(word: &str) -> bool {
    let chars: Vec<char> = word.chars().collect();
    if chars.len() <= 1 {
        return false;
    }
    if chars.iter().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let alpha_cnt = chars.iter().filter(|c| c.is_alphabetic()).count();
    if alpha_cnt <= 1 {
        return false;
    }
    // Skip all-uppercase short acronyms (HIV, AIDS, NIJZ) unless longer than 6 letters
    if alpha_cnt <= 6 && chars.iter().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase()) {
        return false;
    }
    if is_known_abbreviation(word) {
        return false;
    }
    true
}

/// Strips leading/trailing punctuation from a token and returns `(trimmed_word, start_byte, end_byte)`.
pub fn trim_word_punct(token: &str, base_byte: usize) -> Option<(&str, usize, usize)> {
    let mut start = 0usize;
    let mut end = token.len();
    for (i, ch) in token.char_indices() {
        if ch.is_alphanumeric() {
            start = i;
            break;
        }
        start = i + ch.len_utf8();
    }
    for (i, ch) in token.char_indices().rev() {
        if ch.is_alphanumeric() {
            end = i + ch.len_utf8();
            break;
        }
    }
    if start >= end {
        return None;
    }
    Some((&token[start..end], base_byte + start, base_byte + end))
}

/// Iterates word tokens in `text` splitting on whitespace and `/` or `-` (for compound words).
pub fn iter_words(text: &str) -> Vec<(&str, usize, usize)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, ch) in text.char_indices() {
        let is_sep = ch.is_whitespace() || ch == '/' || ch == '-';
        if is_sep {
            if let Some(s) = start.take() {
                if let Some(trimmed) = trim_word_punct(&text[s..i], s) {
                    out.push(trimmed);
                }
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        if let Some(trimmed) = trim_word_punct(&text[s..], s) {
            out.push(trimmed);
        }
    }
    out
}

/// Runs Slovenian spellcheck across all text blocks, grouping repeated unknown words
/// into a single `IssueKind::Unsure` per unique lowercased word (§7).
pub fn check_document_spelling(
    blocks: &[Block],
    issues: &mut Vec<Issue>,
    spell: &dyn SpellChecker,
    personal_dict: &HashSet<String>,
) {
    struct UnknownWordGroup {
        first_block_id: String,
        first_range: [usize; 2],
        display_word: String,
        count: usize,
        suggestions: Vec<String>,
    }

    let mut groups: HashMap<String, UnknownWordGroup> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    for blk in blocks {
        if blk.kind == BlockKind::Picture {
            continue;
        }
        let full_text: String = blk.runs.iter().map(|r| r.text.as_str()).collect();
        for (word, s, e) in iter_words(&full_text) {
            if !should_spellcheck_word(word) {
                continue;
            }
            let key = word.to_lowercase();
            if personal_dict.contains(&key) || spell.check(word) {
                continue;
            }
            if let Some(g) = groups.get_mut(&key) {
                g.count += 1;
            } else {
                let suggestions = spell.suggest(word, 3);
                order.push(key.clone());
                groups.insert(
                    key,
                    UnknownWordGroup {
                        first_block_id: blk.id.clone(),
                        first_range: [s, e],
                        display_word: word.to_string(),
                        count: 1,
                        suggestions,
                    },
                );
            }
        }
    }

    for key in order {
        if let Some(g) = groups.remove(&key) {
            // Avoid duplicate issue if already flagged at the exact same block & range
            let already = issues.iter().any(|iss| {
                iss.block_id == g.first_block_id && iss.range == g.first_range
            });
            if already {
                continue;
            }
            let reason = if g.count > 1 {
                format!(
                    "“{}” is not in the dictionary ({} times).",
                    g.display_word, g.count
                )
            } else {
                format!("“{}” is not in the dictionary.", g.display_word)
            };
            issues.push(Issue {
                id: format!("iss-sp-{}", issues.len()),
                block_id: g.first_block_id,
                range: g.first_range,
                kind: IssueKind::Unsure,
                reason,
                suggestions: g.suggestions,
                state: IssueState::Open,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Run;

    #[test]
    fn iso8859_2_decodes_slovenian_letters() {
        // č=0xE8, š=0xB9, ž=0xBE, Č=0xC8, Š=0xA9, Ž=0xAE
        let bytes = [0xE8, 0xB9, 0xBE, 0xC8, 0xA9, 0xAE];
        assert_eq!(decode_iso8859_2(&bytes), "čšžČŠŽ");
    }

    #[test]
    fn sl_si_dictionary_loads_and_checks_real_words() {
        let dict_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dictionaries");
        if !dict_dir.join("sl_SI.dic").is_file() {
            return;
        }
        let checker = HunspellChecker::load_from_dir(&dict_dir).unwrap();
        assert!(checker.check("živijo"));
        assert!(checker.check("koži"));
        assert!(checker.check("pridejo"));
        assert!(checker.check("sprožijo"));
        assert!(checker.check("flora"));
        assert!(!checker.check("fiora"));
        assert!(!checker.check("aostitelia"));
        assert!(!checker.suggest("fiora", 3).is_empty());
    }

    #[test]
    fn spellcheck_groups_repeated_unknown_words() {
        struct MockSpell;
        impl SpellChecker for MockSpell {
            fn check(&self, w: &str) -> bool {
                w != "aostitelia"
            }
            fn suggest(&self, _w: &str, _m: usize) -> Vec<String> {
                vec!["gostitelja".to_string()]
            }
        }
        let mk_blk = |id: &str, txt: &str| Block {
            id: id.to_string(),
            kind: BlockKind::Paragraph,
            level: 0,
            runs: vec![Run {
                text: txt.to_string(),
                bold: false,
                italic: false,
                highlight: None,
                color: None,
            }],
            source_refs: Vec::new(),
            alternatives: Vec::new(),
            edited_by_user: false,
            cut_off: false,
        };
        let blocks = vec![
            mk_blk("b1", "Sistem aostitelia."),
            mk_blk("b2", "Drugi aostitelia."),
        ];
        let mut issues = Vec::new();
        check_document_spelling(&blocks, &mut issues, &MockSpell, &HashSet::new());
        assert_eq!(issues.len(), 1);
        assert!(issues[0].reason.contains("2 times"));
        assert_eq!(issues[0].suggestions, vec!["gostitelja"]);
    }
}
