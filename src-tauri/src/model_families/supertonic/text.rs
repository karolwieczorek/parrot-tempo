//! Text preparation for Supertonic: cleanup, the language tag and the lookup
//! of each code point in `unicode_indexer.json`.
//!
//! Ported from `rust/src/helper.rs` of Supertone's Supertonic example
//! (<https://github.com/supertone-oss-archive/supertonic>, MIT License,
//! Copyright (c) 2025 Supertone Inc.). Unlike upstream, text the model
//! would read as markup is taken out and characters the model doesn't know
//! are dropped instead of being passed on as index -1.

use std::path::Path;

use unicode_normalization::UnicodeNormalization;

use super::model::SupertonicError;

/// The languages Supertonic 3 reads, by the code its language tag takes.
pub const LANGUAGES: &[&str] = &[
    "en", "ko", "ja", "ar", "bg", "cs", "da", "de", "el", "es", "et", "fi", "fr", "hi", "hr", "hu",
    "id", "it", "lt", "lv", "nl", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "tr", "uk", "vi",
];

/// The model's language code for a language code as the app writes it:
/// "pl", "en-US" and "pt_BR" all work. `None` for a language the model
/// doesn't read.
pub fn model_language(code: &str) -> Option<&'static str> {
    let primary = code
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    LANGUAGES.iter().copied().find(|lang| *lang == primary)
}

/// Maps code points to the model's token ids.
pub struct UnicodeIndexer {
    /// Token id by code point; -1 for a character the model doesn't know.
    ids: Vec<i64>,
}

impl UnicodeIndexer {
    pub fn load(path: &Path) -> Result<Self, SupertonicError> {
        let json = std::fs::read(path).map_err(|e| SupertonicError::file(path, e))?;
        let ids: Vec<i64> =
            serde_json::from_slice(&json).map_err(|e| SupertonicError::parse(path, e))?;
        Ok(Self { ids })
    }

    #[cfg(test)]
    pub fn from_supported(chars: &str) -> Self {
        let mut ids = vec![-1; 0x500];
        for (id, c) in chars.chars().enumerate() {
            ids[c as usize] = id as i64;
        }
        Self { ids }
    }

    fn id(&self, c: char) -> Option<i64> {
        self.ids.get(c as usize).copied().filter(|id| *id >= 0)
    }

    /// The token ids of `text` read in `language` (a code from
    /// [`LANGUAGES`]). Empty when the text has nothing to say.
    pub fn encode(&self, text: &str, language: &str) -> Vec<i64> {
        let cleaned = self.clean(text, language);
        if !cleaned.chars().any(char::is_alphanumeric) {
            return Vec::new();
        }
        // The tag is written here, after the user's own angle brackets are
        // gone, so it is the only markup the model sees.
        format!("<{language}>{cleaned}</{language}>")
            .chars()
            .filter_map(|c| self.id(c))
            .collect()
    }

    /// The text as the model should read it, without the language tag.
    fn clean(&self, text: &str, language: &str) -> String {
        let mut out = String::with_capacity(text.len() + 1);
        for c in text.nfkd() {
            match c {
                // The model reads <en>, <laugh> and the like as markup, so
                // angle brackets in the text never reach it.
                '<' | '>' => out.push(' '),
                '_' | '[' | ']' | '|' | '/' | '#' | '\u{2192}' | '\u{2190}' => out.push(' '),
                // En dash, em dash, non-breaking hyphen.
                '\u{2013}' | '\u{2014}' | '\u{2011}' => out.push('-'),
                '\u{201C}' | '\u{201D}' => out.push('"'),
                '\u{2018}' | '\u{2019}' | '\u{00B4}' | '`' => out.push('\''),
                '\\' => {}
                '@' if language == "en" => out.push_str(" at "),
                '@' => out.push(' '),
                c if c.is_whitespace() => out.push(' '),
                // Emoji, symbols and scripts the model wasn't trained on.
                c if self.id(c).is_none() => {}
                c => out.push(c),
            }
        }
        if language == "en" {
            out = out
                .replace("e.g.,", "for example, ")
                .replace("i.e.,", "that is, ");
        }

        let mut out = out.split_whitespace().collect::<Vec<_>>().join(" ");
        for mark in [",", ".", "!", "?", ";", ":", "'"] {
            out = out.replace(&format!(" {mark}"), mark);
        }
        while out.contains("\"\"") {
            out = out.replace("\"\"", "\"");
        }
        while out.contains("''") {
            out = out.replace("''", "'");
        }

        // The model expects a sentence to end in punctuation.
        const ENDINGS: &str =
            ".!?;:,'\")]}\u{2026}\u{3002}\u{300D}\u{300F}\u{3011}\u{3009}\u{300B}\u{203A}\u{00BB}";
        if out.chars().last().is_some_and(|c| !ENDINGS.contains(c)) {
            out.push('.');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn indexer() -> UnicodeIndexer {
        // Combining ogonek and acute stand for what NFKD leaves of "ą", "ó".
        UnicodeIndexer::from_supported(
            "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 .,!?;:'\"-()<>/\u{0328}\u{0301}\u{0142}",
        )
    }

    fn decode(indexer: &UnicodeIndexer, ids: &[i64]) -> String {
        ids.iter()
            .map(|id| {
                let code = indexer.ids.iter().position(|i| i == id).unwrap();
                char::from_u32(code as u32).unwrap()
            })
            .collect()
    }

    fn encoded(text: &str, language: &str) -> String {
        let indexer = indexer();
        decode(&indexer, &indexer.encode(text, language))
    }

    #[test]
    fn wraps_text_in_its_language_tag() {
        assert_eq!(encoded("Hello there.", "en"), "<en>Hello there.</en>");
    }

    #[test]
    fn adds_a_period_to_text_without_ending_punctuation() {
        assert_eq!(encoded("Hello there", "en"), "<en>Hello there.</en>");
        assert_eq!(encoded("Really?", "en"), "<en>Really?</en>");
    }

    #[test]
    fn user_text_cannot_add_markup() {
        assert_eq!(
            encoded("Wait <laugh> no </en><ko> really", "en"),
            "<en>Wait laugh no en ko really.</en>"
        );
        let text = encoded("a < b > c <<x>>", "pl");
        assert_eq!(text, "<pl>a b c x.</pl>");
    }

    #[test]
    fn fullwidth_angle_brackets_cannot_add_markup() {
        // NFKD turns the fullwidth forms into plain angle brackets.
        assert_eq!(
            encoded("go \u{FF1C}laugh\u{FF1E} on", "en"),
            "<en>go laugh on.</en>"
        );
    }

    #[test]
    fn decomposes_accented_letters_and_drops_unknown_characters() {
        assert_eq!(
            encoded("Mąka \u{1F600} ół\u{4E2D}", "pl"),
            "<pl>Ma\u{0328}ka o\u{0301}\u{0142}.</pl>"
        );
    }

    #[test]
    fn tidies_spaces_quotes_and_dashes() {
        assert_eq!(
            encoded("So \u{2014} \u{201C}yes\u{201D} ,  it  works !\n", "en"),
            "<en>So - \"yes\", it works!</en>"
        );
    }

    #[test]
    fn reads_at_signs_as_words_only_in_english() {
        assert_eq!(encoded("me@home", "en"), "<en>me at home.</en>");
        assert_eq!(encoded("ja@dom", "pl"), "<pl>ja dom.</pl>");
    }

    #[test]
    fn text_with_nothing_to_say_is_empty() {
        let indexer = indexer();
        assert!(indexer.encode("", "en").is_empty());
        assert!(indexer.encode("  \u{1F600} ... <> ", "en").is_empty());
    }

    #[test]
    fn language_codes_map_to_the_models() {
        assert_eq!(model_language("pl"), Some("pl"));
        assert_eq!(model_language("en-US"), Some("en"));
        assert_eq!(model_language("pt_BR"), Some("pt"));
        assert_eq!(model_language("zh"), None);
        assert_eq!(model_language("system"), None);
    }
}
