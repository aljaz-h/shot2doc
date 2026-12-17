use std::collections::HashSet;

use super::engine::CharVocab;

/// Default allowed characters for Slovenian + English technical/medical text:
/// - Basic Latin A-Z, a-z
/// - Slovenian & neighbouring letters: č š ž Č Š Ž ć đ Ć Đ
/// - Digits 0-9 and space
/// - Punctuation, common symbols, and arrows
pub const DEFAULT_ALLOWED_CHARS: &str = concat!(
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz",
    "čšžČŠŽćđĆĐ",
    "0123456789 ",
    ".,;:!?-–—()[]{}/\\'\"„“”‚‘’«»+=*%&@#°±×÷≤≥<>_|~^€$§…·•▪○●²³µμ",
    "→←↑↓↔⇒⇐➜➔➤"
);

#[derive(Debug, Clone)]
pub struct AllowedCharset {
    chars: HashSet<char>,
}

impl AllowedCharset {
    pub fn default_slovenian() -> Self {
        Self::from_str(DEFAULT_ALLOWED_CHARS)
    }

    pub fn from_str(s: &str) -> Self {
        Self {
            chars: s.chars().collect(),
        }
    }

    pub fn contains(&self, ch: char) -> bool {
        self.chars.contains(&ch)
    }

    /// Builds a boolean mask over `vocab` (`true` = class allowed during CTC decoding).
    /// Class `0` (CTC blank) and `" "` are always allowed.
    pub fn mask_for_vocab(&self, vocab: &CharVocab) -> Vec<bool> {
        let mut mask = vec![false; vocab.len()];
        if !mask.is_empty() {
            mask[0] = true; // CTC blank
        }
        for idx in 1..vocab.len() {
            let entry = vocab.get(idx);
            if entry == " " {
                mask[idx] = true;
                continue;
            }
            let mut chs = entry.chars();
            if let (Some(ch), None) = (chs.next(), chs.next()) {
                mask[idx] = self.chars.contains(&ch);
            }
        }
        mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_charset_keeps_slovenian_and_rejects_turkish_or_accented_o() {
        let vocab = CharVocab::from_metadata_text("a\nč\nš\nž\nć\nđ\nż\nó\n→\n你").unwrap();
        let mask = AllowedCharset::default_slovenian().mask_for_vocab(&vocab);
        // 0=blank, 1=a, 2=č, 3=š, 4=ž, 5=ć, 6=đ, 7=ż, 8=ó, 9=→, 10=你, 11=' '
        assert!(mask[0]);
        assert!(mask[1]);
        assert!(mask[2]);
        assert!(mask[3]);
        assert!(mask[4]);
        assert!(mask[5]);
        assert!(mask[6]);
        assert!(!mask[7]); // ż rejected
        assert!(!mask[8]); // ó rejected
        assert!(mask[9]); // → allowed
        assert!(!mask[10]); // 你 rejected
        assert!(mask[11]); // ' ' allowed
    }
}
