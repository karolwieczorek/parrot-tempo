//! The languages speech can read in, and which of them reads a text.
//!
//! Settings keep a list of saved languages, in the order the tray menu lists
//! them. With auto-detect on, each text is read in the saved language it is
//! written in, or in the first one when that can't be told. With it off,
//! every text is read in one of them: the first, unless the tray menu chose
//! another.

use std::fmt;

use serde::{Deserialize, Serialize};
use specta::Type;
use whatlang::{Detector, Lang};

use crate::model_families::kokoro::phonemizer::voice_lang;

/// The code of "Use System Language": whatever language the system is set to.
pub const SYSTEM: &str = "system";
pub const SYSTEM_NAME: &str = "Use System Language";

/// A language Kokoro has voices for.
#[derive(Debug, PartialEq, Eq)]
pub struct Language {
    /// How settings save and show it: "en-GB".
    pub code: &'static str,
    pub name: &'static str,
    /// What detection calls it. Detection can't tell US from UK English, so
    /// both are "English".
    pub detected_name: &'static str,
    detected_as: Lang,
    /// The language as Kokoro's voices know it (see `voice_lang`).
    kokoro: &'static str,
    /// sentencex's code, for splitting a text into sentences.
    pub sentences: &'static str,
    /// Voice name prefixes to try when no voice is chosen, in order: the
    /// default voice where there is one, then any voice of the language.
    default_voices: &'static [&'static str],
    /// The voices Kokoro ships for it, the ones that read best first.
    voices: &'static [&'static str],
}

/// Every language that can be saved, in the order settings offers them.
pub static LANGUAGES: [Language; 9] = [
    Language {
        code: "en-US",
        name: "English (US)",
        detected_name: "English",
        detected_as: Lang::Eng,
        kokoro: "en-us",
        sentences: "en",
        default_voices: &["af_heart", "af_", "am_"],
        voices: &[
            "af_heart",
            "af_bella",
            "af_nicole",
            "af_sarah",
            "af_aoede",
            "am_michael",
            "am_fenrir",
            "am_puck",
        ],
    },
    Language {
        code: "en-GB",
        name: "English (UK)",
        detected_name: "English",
        detected_as: Lang::Eng,
        kokoro: "en-gb",
        sentences: "en",
        default_voices: &["bm_lewis", "bf_", "bm_"],
        voices: &[
            "bf_emma",
            "bf_isabella",
            "bm_george",
            "bm_fable",
            "bm_lewis",
            "bf_alice",
            "bf_lily",
            "bm_daniel",
        ],
    },
    Language {
        code: "es",
        name: "Spanish",
        detected_name: "Spanish",
        detected_as: Lang::Spa,
        kokoro: "es",
        sentences: "es",
        default_voices: &["ef_", "em_"],
        voices: &["ef_dora", "em_alex", "em_santa"],
    },
    Language {
        code: "fr",
        name: "French",
        detected_name: "French",
        detected_as: Lang::Fra,
        kokoro: "fr",
        sentences: "fr",
        default_voices: &["ff_"],
        voices: &["ff_siwis"],
    },
    Language {
        code: "hi",
        name: "Hindi",
        detected_name: "Hindi",
        detected_as: Lang::Hin,
        kokoro: "hi",
        sentences: "hi",
        default_voices: &["hf_", "hm_"],
        voices: &["hf_alpha", "hf_beta", "hm_omega", "hm_psi"],
    },
    Language {
        code: "it",
        name: "Italian",
        detected_name: "Italian",
        detected_as: Lang::Ita,
        kokoro: "it",
        sentences: "it",
        default_voices: &["if_", "im_"],
        voices: &["if_sara", "im_nicola"],
    },
    Language {
        code: "ja",
        name: "Japanese",
        detected_name: "Japanese",
        detected_as: Lang::Jpn,
        kokoro: "ja",
        sentences: "ja",
        default_voices: &["jf_", "jm_"],
        voices: &[
            "jf_alpha",
            "jf_gongitsune",
            "jf_nezumi",
            "jf_tebukuro",
            "jm_kumo",
        ],
    },
    Language {
        code: "pt-BR",
        name: "Portuguese (Brazil)",
        detected_name: "Portuguese",
        detected_as: Lang::Por,
        kokoro: "pt-br",
        sentences: "pt",
        default_voices: &["pf_", "pm_"],
        voices: &["pf_dora", "pm_alex", "pm_santa"],
    },
    Language {
        code: "zh",
        name: "Mandarin",
        detected_name: "Mandarin",
        detected_as: Lang::Cmn,
        kokoro: "cmn",
        sentences: "zh",
        default_voices: &["zf_", "zm_"],
        voices: &[
            "zf_xiaobei",
            "zf_xiaoni",
            "zf_xiaoxiao",
            "zf_xiaoyi",
            "zm_yunjian",
            "zm_yunxi",
            "zm_yunxia",
            "zm_yunyang",
        ],
    },
];

/// The language that reads when nothing else fits.
fn english() -> &'static Language {
    &LANGUAGES[0]
}

/// Kokoro's standard voices, sorted. The model says which voices it has
/// once it has loaded; until then these are assumed.
pub fn standard_voices() -> Vec<String> {
    let mut voices: Vec<String> = LANGUAGES
        .iter()
        .flat_map(|language| language.voices.iter().map(|voice| voice.to_string()))
        .collect();
    voices.sort_unstable();
    voices
}

impl Language {
    /// The language saved as `code`.
    pub fn from_code(code: &str) -> Option<&'static Language> {
        LANGUAGES.iter().find(|language| language.code == code)
    }

    /// The language a locale or language tag stands for: "es-MX" is Spanish
    /// and "en-AU" is English (US). `None` when Kokoro has no voice for it.
    pub fn from_tag(tag: &str) -> Option<&'static Language> {
        let tag = tag.trim().to_ascii_lowercase().replace('_', "-");
        let base = tag.split('-').next().unwrap_or_default();
        let code = match (tag.as_str(), base) {
            ("en-gb" | "en-uk", _) => "en-GB",
            (_, "en") => "en-US",
            (_, "es") => "es",
            (_, "fr") => "fr",
            (_, "hi") => "hi",
            (_, "it") => "it",
            (_, "ja" | "jp") => "ja",
            (_, "pt") => "pt-BR",
            (_, "zh" | "cmn" | "yue") => "zh",
            _ => return None,
        };
        Language::from_code(code)
    }

    /// The language the voice `voice` speaks. Kokoro reads with a voice it
    /// can't place as US English.
    pub fn of_voice(voice: &str) -> &'static Language {
        // `voice_lang` looks at the first two bytes.
        let kokoro = if voice.is_ascii() {
            voice_lang(voice)
        } else {
            english().kokoro
        };
        LANGUAGES
            .iter()
            .find(|language| language.kokoro == kokoro)
            .unwrap_or_else(english)
    }

    /// This language's voices among `available`: the ones that read best
    /// first, then the model's others.
    pub fn voices(&self, available: &[String]) -> Vec<String> {
        let mut voices: Vec<String> = self
            .voices
            .iter()
            .filter(|voice| available.iter().any(|a| a == *voice))
            .map(|voice| voice.to_string())
            .collect();
        for voice in available {
            if Language::of_voice(voice) == self && !voices.contains(voice) {
                voices.push(voice.clone());
            }
        }
        voices
    }

    /// The voice that reads this language: `chosen` when the model has it
    /// and it speaks this language, else the language's default voice.
    /// `available` is sorted. A model without a voice for the language reads
    /// with an English one.
    pub fn voice(&self, chosen: Option<&str>, available: &[String]) -> String {
        let chosen = chosen
            .map(str::trim)
            .filter(|chosen| !chosen.is_empty())
            .and_then(|chosen| available.iter().find(|v| v.eq_ignore_ascii_case(chosen)))
            .filter(|voice| Language::of_voice(voice) == self);
        if let Some(voice) = chosen {
            return voice.clone();
        }
        self.default_voices
            .iter()
            .chain(english().default_voices)
            .find_map(|prefix| available.iter().find(|v| v.starts_with(prefix)))
            .or(available.first())
            .cloned()
            .unwrap_or_else(|| "af_heart".to_string())
    }
}

/// What "Use System Language" stands for on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemLanguage {
    /// The system's locale as settings show it: "en-US", "pl-PL". Empty when
    /// the system doesn't say.
    pub locale: String,
    /// The language that reads for it.
    pub language: &'static Language,
    /// Kokoro has no voice for the system's language, so English reads.
    pub fallback: bool,
}

impl SystemLanguage {
    pub fn from_locale(locale: Option<&str>) -> Self {
        let locale = locale.unwrap_or_default().trim().replace('_', "-");
        let language = Language::from_tag(&locale);
        SystemLanguage {
            locale,
            language: language.unwrap_or_else(english),
            fallback: language.is_none(),
        }
    }

    /// The language this computer is set to.
    pub fn current() -> Self {
        Self::from_locale(tauri_plugin_os::locale().as_deref())
    }
}

/// A language the user saved, with the voice that reads it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct SavedLanguage {
    /// "system", or a language's code such as "en-GB".
    pub code: String,
    /// The voice that reads it. `None`: the language's default voice.
    #[serde(default)]
    pub voice: Option<String>,
}

impl SavedLanguage {
    pub fn new(code: &str) -> Self {
        SavedLanguage {
            code: code.to_string(),
            voice: None,
        }
    }

    pub fn system() -> Self {
        Self::new(SYSTEM)
    }

    pub fn is_system(&self) -> bool {
        self.code == SYSTEM
    }

    /// The language this entry reads in.
    pub fn language(&self, system: &SystemLanguage) -> &'static Language {
        if self.is_system() {
            system.language
        } else {
            Language::from_code(&self.code).unwrap_or_else(english)
        }
    }

    /// The voice that reads this entry, of the voices the model has.
    pub fn voice(&self, system: &SystemLanguage, available: &[String]) -> String {
        self.language(system)
            .voice(self.voice.as_deref(), available)
    }
}

/// How much of a text detection looks at: enough to tell its language, and
/// it keeps a long text from delaying its own reading.
const DETECTED_CHARS: usize = 1000;

/// The language `text` is written in, when that can be told with confidence
/// and it is one of `allowed`.
fn detect(text: &str, allowed: &[Lang]) -> Option<Lang> {
    let end = text
        .char_indices()
        .nth(DETECTED_CHARS)
        .map_or(text.len(), |(index, _)| index);
    let info = Detector::with_allowlist(allowed.to_vec()).detect(&text[..end])?;
    // A script only one language is written in is reported whatever the
    // allowlist says, so the answer is checked against it too.
    (info.is_reliable() && allowed.contains(&info.lang())).then(|| info.lang())
}

/// Which saved language reads a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    /// Its position in the saved languages.
    pub index: usize,
    /// The text's language was detected. Otherwise the language is the one
    /// that reads when detection is off or unsure.
    pub detected: bool,
}

/// Picks the saved language that reads `text`.
///
/// With `auto_detect` the text's language is detected among the saved ones:
/// a language saved more than once, as English can be (US, UK, the system's),
/// goes to its first entry, and a text whose language can't be told goes to
/// the first entry of all. Without it, `chosen` reads, or the first entry
/// when nothing was chosen.
pub fn pick(
    saved: &[SavedLanguage],
    auto_detect: bool,
    chosen: Option<&str>,
    text: &str,
    system: &SystemLanguage,
) -> Pick {
    if !auto_detect {
        return Pick {
            index: position(saved, chosen),
            detected: false,
        };
    }
    let languages: Vec<&Language> = saved.iter().map(|entry| entry.language(system)).collect();
    let mut allowed: Vec<Lang> = Vec::new();
    for language in &languages {
        if !allowed.contains(&language.detected_as) {
            allowed.push(language.detected_as);
        }
    }
    let detected = detect(text, &allowed)
        .and_then(|lang| languages.iter().position(|l| l.detected_as == lang));
    Pick {
        index: detected.unwrap_or(0),
        detected: detected.is_some(),
    }
}

/// Where the saved language `code` is in the list, or the first when it
/// isn't there.
pub fn position(saved: &[SavedLanguage], code: Option<&str>) -> usize {
    code.and_then(|code| saved.iter().position(|entry| entry.code == code))
        .unwrap_or(0)
}

/// Why the saved languages weren't changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListError {
    UnknownLanguage,
    AlreadySaved,
    NotSaved,
    /// The last saved language can't be removed: something has to read.
    LastLanguage,
    /// A new order must list every saved language once.
    NotTheSameLanguages,
    /// The voice doesn't speak the language, or the model doesn't have it.
    WrongVoice,
}

impl fmt::Display for ListError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            ListError::UnknownLanguage => "Unknown language",
            ListError::AlreadySaved => "This language is already saved",
            ListError::NotSaved => "This language isn't saved",
            ListError::LastLanguage => "The last language can't be removed",
            ListError::NotTheSameLanguages => "The order must list every saved language once",
            ListError::WrongVoice => "This voice doesn't read this language",
        })
    }
}

/// Saves the language `code` at the end of the list.
pub fn add(saved: &mut Vec<SavedLanguage>, code: &str) -> Result<(), ListError> {
    if code != SYSTEM && Language::from_code(code).is_none() {
        return Err(ListError::UnknownLanguage);
    }
    if saved.iter().any(|entry| entry.code == code) {
        return Err(ListError::AlreadySaved);
    }
    saved.push(SavedLanguage::new(code));
    Ok(())
}

/// Removes the saved language `code`, unless it is the only one left.
pub fn remove(saved: &mut Vec<SavedLanguage>, code: &str) -> Result<(), ListError> {
    let index = saved
        .iter()
        .position(|entry| entry.code == code)
        .ok_or(ListError::NotSaved)?;
    if saved.len() == 1 {
        return Err(ListError::LastLanguage);
    }
    saved.remove(index);
    Ok(())
}

/// Puts the saved languages in the order of `codes`, which must name each
/// of them once.
pub fn reorder(saved: &mut Vec<SavedLanguage>, codes: &[String]) -> Result<(), ListError> {
    let mut left = saved.clone();
    let mut ordered = Vec::with_capacity(saved.len());
    for code in codes {
        let index = left
            .iter()
            .position(|entry| entry.code == *code)
            .ok_or(ListError::NotTheSameLanguages)?;
        ordered.push(left.remove(index));
    }
    if !left.is_empty() {
        return Err(ListError::NotTheSameLanguages);
    }
    *saved = ordered;
    Ok(())
}

/// Makes `voice` the voice of the saved language `code`. It must be one of
/// that language's voices among `available`, the voices the model has.
pub fn set_voice(
    saved: &mut [SavedLanguage],
    code: &str,
    voice: &str,
    system: &SystemLanguage,
    available: &[String],
) -> Result<(), ListError> {
    let entry = saved
        .iter_mut()
        .find(|entry| entry.code == code)
        .ok_or(ListError::NotSaved)?;
    if !entry
        .language(system)
        .voices(available)
        .iter()
        .any(|v| v == voice)
    {
        return Err(ListError::WrongVoice);
    }
    entry.voice = Some(voice.to_string());
    Ok(())
}

/// Brings a list read from the settings file in order: drops the languages
/// this version doesn't know and the ones listed twice, and makes sure one
/// is left. Returns whether the list changed.
pub fn tidy(saved: &mut Vec<SavedLanguage>) -> bool {
    let before = saved.clone();
    let mut seen: Vec<String> = Vec::new();
    saved.retain(|entry| {
        let known = entry.is_system() || Language::from_code(&entry.code).is_some();
        let first = !seen.contains(&entry.code);
        seen.push(entry.code.clone());
        known && first
    });
    for entry in saved.iter_mut() {
        entry.voice = entry
            .voice
            .take()
            .map(|voice| voice.trim().to_string())
            .filter(|voice| !voice.is_empty());
    }
    if saved.is_empty() {
        saved.push(SavedLanguage::system());
    }
    *saved != before
}

/// The saved languages for settings from before there was a list. Those had
/// one language (`selected_language`, "auto" for the system's) and one voice
/// that, when set, read everything whatever the language said.
///
/// "Use System Language" is always in the new list. A language that was
/// chosen by name becomes an entry before it, so it still reads when a
/// text's language can't be told. The voice goes to the entry of the
/// language it speaks, which then comes first for the same reason.
pub fn migrate(
    selected_language: Option<&str>,
    selected_voice: Option<&str>,
    system: &SystemLanguage,
) -> Vec<SavedLanguage> {
    let mut saved = vec![SavedLanguage::system()];
    let named = selected_language
        .filter(|tag| !tag.trim().eq_ignore_ascii_case("auto"))
        .and_then(Language::from_tag)
        .filter(|language| *language != system.language);
    if let Some(language) = named {
        saved.insert(0, SavedLanguage::new(language.code));
    }
    let voice = selected_voice.map(str::trim).filter(|v| !v.is_empty());
    if let Some(voice) = voice {
        let language = Language::of_voice(voice);
        let mut entry = match saved.iter().position(|e| e.language(system) == language) {
            Some(index) => saved.remove(index),
            None => SavedLanguage::new(language.code),
        };
        entry.voice = Some(voice.to_string());
        saved.insert(0, entry);
    }
    saved
}

/// The saved languages as the Languages page shows them.
#[derive(Serialize, Type, Debug, Clone, PartialEq, Eq)]
pub struct LanguagesView {
    pub auto_detect: bool,
    /// The code of the saved language that reads everything while
    /// auto-detect is off.
    pub in_use: String,
    /// The system's locale: "en-US". Empty when the system doesn't say.
    pub system_locale: String,
    pub saved: Vec<SavedLanguageView>,
    /// The languages that can still be added, in the order they are offered.
    pub addable: Vec<LanguageOption>,
}

#[derive(Serialize, Type, Debug, Clone, PartialEq, Eq)]
pub struct SavedLanguageView {
    /// "system", or a language's code such as "en-GB".
    pub code: String,
    pub name: String,
    /// Shown under the name: the code, or the system's locale.
    pub tag: String,
    /// Only on "Use System Language", when Kokoro has no voice for the
    /// system's language: the name of the language that reads instead.
    pub fallback: Option<String>,
    /// The voice that reads it.
    pub voice: String,
    /// The voices of its language, to choose from.
    pub voices: Vec<String>,
}

#[derive(Serialize, Type, Debug, Clone, PartialEq, Eq)]
pub struct LanguageOption {
    pub code: String,
    pub name: String,
}

/// What the Languages page shows for these settings. `available` is the
/// voices the model has.
pub fn view(
    saved: &[SavedLanguage],
    auto_detect: bool,
    chosen: Option<&str>,
    system: &SystemLanguage,
    available: &[String],
) -> LanguagesView {
    let is_saved = |code: &str| saved.iter().any(|entry| entry.code == code);
    let option = |code: &str, name: &str| LanguageOption {
        code: code.to_string(),
        name: name.to_string(),
    };
    let addable = [option(SYSTEM, SYSTEM_NAME)]
        .into_iter()
        .chain(LANGUAGES.iter().map(|l| option(l.code, l.name)))
        .filter(|option| !is_saved(&option.code))
        .collect();
    let rows = saved
        .iter()
        .map(|entry| {
            let language = entry.language(system);
            let is_system = entry.is_system();
            SavedLanguageView {
                code: entry.code.clone(),
                name: if is_system {
                    SYSTEM_NAME
                } else {
                    language.name
                }
                .to_string(),
                tag: if is_system && !system.locale.is_empty() {
                    system.locale.clone()
                } else {
                    language.code.to_string()
                },
                fallback: (is_system && system.fallback).then(|| language.name.to_string()),
                voice: entry.voice(system, available),
                voices: language.voices(available),
            }
        })
        .collect();
    LanguagesView {
        auto_detect,
        in_use: saved
            .get(position(saved, chosen))
            .map(|entry| entry.code.clone())
            .unwrap_or_default(),
        system_locale: system.locale.clone(),
        saved: rows,
        addable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: &str = "The quick brown fox jumps over the lazy dog, and then it runs \
                           back home because the weather is getting worse every hour.";
    const SPANISH: &str = "El gobierno anunció nuevas medidas económicas para el próximo año, \
                           y muchas personas todavía no saben qué pensar sobre ellas.";
    const FRENCH: &str = "Le gouvernement a annoncé de nouvelles mesures économiques pour \
                          l'année prochaine, et beaucoup de gens ne savent pas encore quoi en penser.";
    const JAPANESE: &str = "政府は来年の新しい経済対策を発表しましたが、多くの人はまだどう考えればよいのか分かりません。";
    const MANDARIN: &str = "政府宣布了明年的新经济措施，但是很多人还不知道应该怎么看待这些措施。";
    const HINDI: &str = "सरकार ने अगले साल के लिए नए आर्थिक उपायों की घोषणा की है, लेकिन बहुत से लोग अभी नहीं जानते कि क्या सोचें।";
    const POLISH: &str = "Rząd ogłosił nowe środki gospodarcze na przyszły rok, ale wiele osób \
                          wciąż nie wie, co o nich myśleć.";

    fn us() -> SystemLanguage {
        SystemLanguage::from_locale(Some("en-US"))
    }

    fn saved(codes: &[&str]) -> Vec<SavedLanguage> {
        codes.iter().map(|code| SavedLanguage::new(code)).collect()
    }

    fn codes(saved: &[SavedLanguage]) -> Vec<&str> {
        saved.iter().map(|entry| entry.code.as_str()).collect()
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    /// The code of the saved language that reads `text` with auto-detect on.
    fn reads(list: &[SavedLanguage], text: &str, system: &SystemLanguage) -> String {
        list[pick(list, true, None, text, system).index]
            .code
            .clone()
    }

    // --- the languages --------------------------------------------------

    #[test]
    fn the_nine_kokoro_languages_can_be_saved() {
        let names: Vec<&str> = LANGUAGES.iter().map(|language| language.name).collect();
        assert_eq!(
            names,
            [
                "English (US)",
                "English (UK)",
                "Spanish",
                "French",
                "Hindi",
                "Italian",
                "Japanese",
                "Portuguese (Brazil)",
                "Mandarin",
            ]
        );
        for language in &LANGUAGES {
            assert_eq!(Language::from_code(language.code), Some(language));
            // Every language has its own voices, and its default is one.
            assert!(!language.voices.is_empty(), "{}", language.code);
            for voice in language.voices {
                assert_eq!(Language::of_voice(voice), language, "{voice}");
            }
            let default = language.voice(None, &standard_voices());
            assert_eq!(Language::of_voice(&default), language);
        }
        assert_eq!(Language::from_code("pl"), None);
        assert_eq!(Language::from_code("EN-us"), None);
    }

    #[test]
    fn locales_map_to_the_language_that_reads_them() {
        let code = |tag: &str| Language::from_tag(tag).map(|language| language.code);
        assert_eq!(code("en-US"), Some("en-US"));
        assert_eq!(code("en_US"), Some("en-US"));
        assert_eq!(code("en-AU"), Some("en-US"));
        assert_eq!(code("en"), Some("en-US"));
        assert_eq!(code("en-GB"), Some("en-GB"));
        assert_eq!(code("es-AR"), Some("es"));
        assert_eq!(code("fr-CA"), Some("fr"));
        assert_eq!(code("hi-IN"), Some("hi"));
        assert_eq!(code("it-IT"), Some("it"));
        assert_eq!(code("ja-JP"), Some("ja"));
        assert_eq!(code("pt-PT"), Some("pt-BR"));
        assert_eq!(code("pt"), Some("pt-BR"));
        assert_eq!(code("zh-Hant"), Some("zh"));
        assert_eq!(code("zh-CN"), Some("zh"));
        assert_eq!(code("yue"), Some("zh"));
        assert_eq!(code("cmn"), Some("zh"));
        assert_eq!(code("pl-PL"), None);
        assert_eq!(code("de"), None);
        assert_eq!(code(""), None);
    }

    #[test]
    fn sentences_are_split_by_the_language_that_reads() {
        let sentences = |code: &str| Language::from_code(code).unwrap().sentences;
        assert_eq!(sentences("en-US"), "en");
        assert_eq!(sentences("en-GB"), "en");
        assert_eq!(sentences("pt-BR"), "pt");
        assert_eq!(sentences("zh"), "zh");
        assert_eq!(sentences("ja"), "ja");
        assert_eq!(sentences("hi"), "hi");
    }

    // --- voices ---------------------------------------------------------

    #[test]
    fn english_defaults_to_heart_and_lewis() {
        // Sorted like the real voice pack, where alloy and alice sort first.
        let voices = strings(&[
            "af_alloy",
            "af_bella",
            "af_heart",
            "am_adam",
            "bf_alice",
            "bf_emma",
            "bm_daniel",
            "bm_lewis",
        ]);
        let voice = |code: &str| Language::from_code(code).unwrap().voice(None, &voices);
        assert_eq!(voice("en-US"), "af_heart");
        assert_eq!(voice("en-GB"), "bm_lewis");
        // A model without a voice for the language reads with English.
        assert_eq!(voice("fr"), "af_heart");
    }

    #[test]
    fn the_first_voice_reads_when_the_default_is_missing() {
        let voices = strings(&["af_alloy", "af_bella", "bf_alice"]);
        let voice = |code: &str| Language::from_code(code).unwrap().voice(None, &voices);
        assert_eq!(voice("en-US"), "af_alloy");
        assert_eq!(voice("en-GB"), "bf_alice");
        assert_eq!(english().voice(None, &[]), "af_heart");
    }

    #[test]
    fn a_chosen_voice_reads_only_its_own_language() {
        let voices = strings(&["af_heart", "af_sarah", "ff_siwis", "jf_alpha", "jf_nezumi"]);
        let japanese = Language::from_code("ja").unwrap();
        assert_eq!(japanese.voice(Some("jf_nezumi"), &voices), "jf_nezumi");
        assert_eq!(japanese.voice(Some("JF_Nezumi"), &voices), "jf_nezumi");
        // A voice of another language, and one the model doesn't have.
        assert_eq!(japanese.voice(Some("af_sarah"), &voices), "jf_alpha");
        assert_eq!(japanese.voice(Some("jf_tebukuro"), &voices), "jf_alpha");
        assert_eq!(japanese.voice(Some("  "), &voices), "jf_alpha");
    }

    #[test]
    fn a_language_lists_only_its_own_voices() {
        let known = strings(&["af_bella", "af_heart", "af_zoe", "am_puck", "bf_emma"]);
        // The ones that read best first, then the model's others.
        assert_eq!(
            english().voices(&known),
            ["af_heart", "af_bella", "am_puck", "af_zoe"]
        );
        let british = Language::from_code("en-GB").unwrap();
        assert_eq!(british.voices(&known), ["bf_emma"]);
        assert!(Language::from_code("ja").unwrap().voices(&known).is_empty());
        // Kokoro reads a voice it can't place as US English.
        assert_eq!(Language::of_voice("custom"), english());
        assert_eq!(Language::of_voice("żółw"), english());
    }

    #[test]
    fn standard_voices_are_sorted_and_unique() {
        let voices = standard_voices();
        let mut tidy = voices.clone();
        tidy.sort_unstable();
        tidy.dedup();
        assert_eq!(voices, tidy);
    }

    // --- Use System Language --------------------------------------------

    #[test]
    fn the_system_language_reads_in_its_own_language() {
        let system = SystemLanguage::from_locale(Some("ja_JP"));
        assert_eq!(system.locale, "ja-JP");
        assert_eq!(system.language.code, "ja");
        assert!(!system.fallback);
        assert_eq!(SavedLanguage::system().language(&system).code, "ja");

        let british = SystemLanguage::from_locale(Some("en-GB"));
        assert_eq!(british.language.code, "en-GB");
        assert_eq!(
            SavedLanguage::system().voice(&british, &standard_voices()),
            "bm_lewis"
        );
    }

    #[test]
    fn a_system_language_without_a_kokoro_voice_falls_back_to_english() {
        let polish = SystemLanguage::from_locale(Some("pl-PL"));
        assert_eq!(polish.locale, "pl-PL");
        assert_eq!(polish.language.code, "en-US");
        assert!(polish.fallback);
        assert_eq!(
            SavedLanguage::system().voice(&polish, &standard_voices()),
            "af_heart"
        );

        // The page says so on the row.
        let page = view(&saved(&[SYSTEM]), true, None, &polish, &standard_voices());
        assert_eq!(page.system_locale, "pl-PL");
        assert_eq!(page.saved[0].tag, "pl-PL");
        assert_eq!(page.saved[0].fallback.as_deref(), Some("English (US)"));
        assert!(page.saved[0].voices.iter().all(|v| v.starts_with('a')));

        // A system that doesn't say its language reads in English too.
        let unknown = SystemLanguage::from_locale(None);
        assert_eq!(unknown.language.code, "en-US");
        assert!(unknown.fallback);
        assert_eq!(unknown.locale, "");
    }

    // --- detection ------------------------------------------------------

    #[test]
    fn each_text_is_read_in_the_saved_language_it_is_written_in() {
        let list = saved(&[SYSTEM, "es", "fr", "ja", "zh", "hi"]);
        for (text, code) in [
            (ENGLISH, SYSTEM),
            (SPANISH, "es"),
            (FRENCH, "fr"),
            (JAPANESE, "ja"),
            (MANDARIN, "zh"),
            (HINDI, "hi"),
        ] {
            let pick = pick(&list, true, None, text, &us());
            assert_eq!(list[pick.index].code, code, "{text}");
            assert!(pick.detected, "{text}");
        }
    }

    #[test]
    fn a_text_in_a_language_that_is_not_saved_is_read_in_a_saved_one() {
        // Only the saved languages are candidates: Japanese isn't one here.
        let list = saved(&["es", SYSTEM]);
        let japanese = pick(&list, true, None, JAPANESE, &us());
        assert_eq!(
            japanese,
            Pick {
                index: 0,
                detected: false
            }
        );
        // Polish is closer to neither, or to one of them: either way it is
        // read in a saved language.
        assert!(pick(&list, true, None, POLISH, &us()).index < list.len());
    }

    #[test]
    fn a_text_detection_is_unsure_about_goes_to_the_first_language() {
        for first in ["es", SYSTEM, "ja"] {
            let mut list = saved(&[SYSTEM, "es", "ja"]);
            let index = list.iter().position(|entry| entry.code == first).unwrap();
            list.swap(0, index);
            for text in ["", "   ", "12345", "OK", "?!"] {
                let pick = pick(&list, true, None, text, &us());
                assert_eq!(list[pick.index].code, first, "{text:?}");
                assert!(!pick.detected, "{text:?}");
            }
        }
    }

    #[test]
    fn english_goes_to_the_first_english_entry_in_list_order() {
        let us_first = saved(&["es", "en-US", "en-GB"]);
        assert_eq!(reads(&us_first, ENGLISH, &us()), "en-US");
        let uk_first = saved(&["es", "en-GB", "en-US"]);
        assert_eq!(reads(&uk_first, ENGLISH, &us()), "en-GB");
        // "Use System Language" counts as the language it stands for.
        let system_first = saved(&["es", SYSTEM, "en-GB"]);
        assert_eq!(reads(&system_first, ENGLISH, &us()), SYSTEM);
        let system_last = saved(&["es", "en-GB", SYSTEM]);
        assert_eq!(reads(&system_last, ENGLISH, &us()), "en-GB");
        // The other languages still go to their own entry.
        assert_eq!(reads(&uk_first, SPANISH, &us()), "es");
    }

    #[test]
    fn the_system_language_is_a_candidate_as_the_language_it_stands_for() {
        let japanese = SystemLanguage::from_locale(Some("ja-JP"));
        let list = saved(&["en-US", SYSTEM]);
        assert_eq!(reads(&list, JAPANESE, &japanese), SYSTEM);
        assert_eq!(reads(&list, ENGLISH, &japanese), "en-US");
        // Polish Windows reads English for now, so English is what it catches.
        let polish = SystemLanguage::from_locale(Some("pl-PL"));
        let list = saved(&["es", SYSTEM]);
        assert_eq!(reads(&list, ENGLISH, &polish), SYSTEM);
    }

    #[test]
    fn without_auto_detect_one_language_reads_everything() {
        let list = saved(&[SYSTEM, "es", "ja"]);
        for text in [ENGLISH, SPANISH, JAPANESE, ""] {
            // The first, unless the tray menu chose another.
            assert_eq!(
                pick(&list, false, None, text, &us()),
                Pick {
                    index: 0,
                    detected: false
                }
            );
            assert_eq!(pick(&list, false, Some("ja"), text, &us()).index, 2);
            // A chosen language that was removed since.
            assert_eq!(pick(&list, false, Some("fr"), text, &us()).index, 0);
        }
        // The choice means nothing while auto-detect is on.
        assert_eq!(pick(&list, true, Some("ja"), SPANISH, &us()).index, 1);
    }

    #[test]
    fn detection_of_a_long_text_stays_fast() {
        let text = format!("{ENGLISH} ").repeat(2000);
        let list = saved(&[SYSTEM, "es", "fr", "ja", "zh", "hi", "it", "pt-BR"]);
        let started = std::time::Instant::now();
        let pick = pick(&list, true, None, &text, &us());
        assert_eq!(
            pick,
            Pick {
                index: 0,
                detected: true
            }
        );
        // Far less in practice; the bound only catches reading all of it.
        assert!(started.elapsed() < std::time::Duration::from_millis(250));
    }

    // --- the saved list -------------------------------------------------

    #[test]
    fn languages_are_added_at_the_end_once() {
        let mut list = saved(&[SYSTEM]);
        assert_eq!(add(&mut list, "ja"), Ok(()));
        assert_eq!(add(&mut list, "en-GB"), Ok(()));
        assert_eq!(codes(&list), [SYSTEM, "ja", "en-GB"]);
        assert_eq!(add(&mut list, "ja"), Err(ListError::AlreadySaved));
        assert_eq!(add(&mut list, SYSTEM), Err(ListError::AlreadySaved));
        assert_eq!(add(&mut list, "pl"), Err(ListError::UnknownLanguage));
        assert_eq!(codes(&list), [SYSTEM, "ja", "en-GB"]);
    }

    #[test]
    fn the_last_language_cannot_be_removed() {
        let mut list = saved(&[SYSTEM, "es"]);
        assert_eq!(remove(&mut list, "fr"), Err(ListError::NotSaved));
        // "Use System Language" can go like any other, and come back.
        assert_eq!(remove(&mut list, SYSTEM), Ok(()));
        assert_eq!(codes(&list), ["es"]);
        assert_eq!(remove(&mut list, "es"), Err(ListError::LastLanguage));
        assert_eq!(codes(&list), ["es"]);
        assert_eq!(add(&mut list, SYSTEM), Ok(()));
        assert_eq!(remove(&mut list, "es"), Ok(()));
        assert_eq!(remove(&mut list, SYSTEM), Err(ListError::LastLanguage));
        assert_eq!(codes(&list), [SYSTEM]);
    }

    #[test]
    fn a_new_order_keeps_every_language_and_its_voice() {
        let mut list = saved(&[SYSTEM, "es", "ja"]);
        list[1].voice = Some("em_alex".to_string());
        assert_eq!(reorder(&mut list, &strings(&["ja", SYSTEM, "es"])), Ok(()));
        assert_eq!(codes(&list), ["ja", SYSTEM, "es"]);
        assert_eq!(list[2].voice.as_deref(), Some("em_alex"));

        let same = Err(ListError::NotTheSameLanguages);
        for wrong in [
            strings(&["ja", SYSTEM]),
            strings(&["ja", SYSTEM, "es", "fr"]),
            strings(&["ja", "ja", "es"]),
            strings(&["ja", SYSTEM, "es", "es"]),
            strings(&[]),
        ] {
            assert_eq!(reorder(&mut list, &wrong), same, "{wrong:?}");
        }
        assert_eq!(codes(&list), ["ja", SYSTEM, "es"]);
    }

    #[test]
    fn a_language_takes_only_a_voice_of_its_own() {
        let voices = standard_voices();
        let mut list = saved(&[SYSTEM, "es"]);
        assert_eq!(
            set_voice(&mut list, "es", "em_alex", &us(), &voices),
            Ok(())
        );
        assert_eq!(list[1].voice.as_deref(), Some("em_alex"));
        assert_eq!(
            set_voice(&mut list, SYSTEM, "af_bella", &us(), &voices),
            Ok(())
        );
        assert_eq!(list[0].voice(&us(), &voices), "af_bella");

        let wrong = Err(ListError::WrongVoice);
        assert_eq!(
            set_voice(&mut list, "es", "af_bella", &us(), &voices),
            wrong
        );
        assert_eq!(
            set_voice(&mut list, SYSTEM, "bf_emma", &us(), &voices),
            wrong
        );
        assert_eq!(
            set_voice(&mut list, "es", "ef_nobody", &us(), &voices),
            wrong
        );
        assert_eq!(
            set_voice(&mut list, "ja", "jf_alpha", &us(), &voices),
            Err(ListError::NotSaved)
        );
        assert_eq!(list[1].voice.as_deref(), Some("em_alex"));

        // When the system's language changes, its voice no longer fits and
        // the new language's default reads.
        let japanese = SystemLanguage::from_locale(Some("ja-JP"));
        assert_eq!(list[0].voice(&japanese, &voices), "jf_alpha");
    }

    #[test]
    fn a_stored_list_is_tidied() {
        let mut list = saved(&["es", "klingon", SYSTEM, "es"]);
        list[0].voice = Some("  ".to_string());
        list[2].voice = Some(" af_bella ".to_string());
        assert!(tidy(&mut list));
        assert_eq!(codes(&list), ["es", SYSTEM]);
        assert_eq!(list[0].voice, None);
        assert_eq!(list[1].voice.as_deref(), Some("af_bella"));
        assert!(!tidy(&mut list));

        // Something has to read.
        let mut empty = saved(&["klingon"]);
        assert!(tidy(&mut empty));
        assert_eq!(codes(&empty), [SYSTEM]);
    }

    // --- migration ------------------------------------------------------

    fn entry(code: &str, voice: Option<&str>) -> SavedLanguage {
        SavedLanguage {
            code: code.to_string(),
            voice: voice.map(str::to_string),
        }
    }

    #[test]
    fn settings_without_a_choice_become_use_system_language() {
        let only_system = vec![entry(SYSTEM, None)];
        assert_eq!(migrate(Some("auto"), None, &us()), only_system);
        assert_eq!(migrate(None, None, &us()), only_system);
        assert_eq!(migrate(Some("auto"), Some("  "), &us()), only_system);
    }

    #[test]
    fn the_old_voice_becomes_the_voice_of_use_system_language() {
        assert_eq!(
            migrate(Some("auto"), Some("af_bella"), &us()),
            [entry(SYSTEM, Some("af_bella"))]
        );
        // Polish Windows reads English, so an English voice is its voice.
        let polish = SystemLanguage::from_locale(Some("pl-PL"));
        assert_eq!(
            migrate(Some("auto"), Some("am_puck"), &polish),
            [entry(SYSTEM, Some("am_puck"))]
        );
    }

    #[test]
    fn a_language_chosen_by_name_becomes_its_own_entry() {
        assert_eq!(
            migrate(Some("es"), None, &us()),
            [entry("es", None), entry(SYSTEM, None)]
        );
        assert_eq!(
            migrate(Some("zh-Hans"), None, &us()),
            [entry("zh", None), entry(SYSTEM, None)]
        );
        assert_eq!(
            migrate(Some("en-gb"), None, &us()),
            [entry("en-GB", None), entry(SYSTEM, None)]
        );
        // The system's own language, chosen by name, is "Use System Language".
        assert_eq!(migrate(Some("en"), None, &us()), [entry(SYSTEM, None)]);
        // A language this version can't read in.
        assert_eq!(migrate(Some("de"), None, &us()), [entry(SYSTEM, None)]);
    }

    #[test]
    fn the_old_voice_goes_to_the_language_it_speaks() {
        // Chosen for the language that was chosen by name.
        assert_eq!(
            migrate(Some("es"), Some("em_alex"), &us()),
            [entry("es", Some("em_alex")), entry(SYSTEM, None)]
        );
        // The old voice read everything, whatever the language said, so its
        // language comes first.
        assert_eq!(
            migrate(Some("fr"), Some("af_bella"), &us()),
            [entry(SYSTEM, Some("af_bella")), entry("fr", None)]
        );
        // A voice of a language that wasn't chosen at all.
        assert_eq!(
            migrate(Some("auto"), Some("jf_alpha"), &us()),
            [entry("ja", Some("jf_alpha")), entry(SYSTEM, None)]
        );
    }

    #[test]
    fn migrated_settings_read_as_they_did() {
        let voices = standard_voices();
        for (language, voice, expected) in [
            ("auto", None, "af_heart"),
            ("auto", Some("af_bella"), "af_bella"),
            ("es", None, "ef_dora"),
            ("es", Some("em_alex"), "em_alex"),
            ("fr", Some("af_bella"), "af_bella"),
            ("auto", Some("jf_alpha"), "jf_alpha"),
        ] {
            let list = migrate(Some(language), voice, &us());
            // What reads when a text's language can't be told.
            assert_eq!(list[0].voice(&us(), &voices), expected, "{language}");
            assert!(!tidy(&mut list.clone()));
        }
    }

    // --- the page -------------------------------------------------------

    #[test]
    fn the_page_lists_the_saved_languages_and_the_ones_to_add() {
        let mut list = saved(&[SYSTEM, "en-GB", "es", "ja"]);
        list[1].voice = Some("bf_emma".to_string());
        let page = view(&list, true, None, &us(), &standard_voices());
        assert!(page.auto_detect);
        assert_eq!(page.system_locale, "en-US");
        let rows: Vec<(&str, &str, &str, &str)> = page
            .saved
            .iter()
            .map(|row| {
                (
                    row.code.as_str(),
                    row.name.as_str(),
                    row.tag.as_str(),
                    row.voice.as_str(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (SYSTEM, "Use System Language", "en-US", "af_heart"),
                ("en-GB", "English (UK)", "en-GB", "bf_emma"),
                ("es", "Spanish", "es", "ef_dora"),
                ("ja", "Japanese", "ja", "jf_alpha"),
            ]
        );
        assert!(page.saved.iter().all(|row| row.fallback.is_none()));
        // Each row offers its own language's voices.
        assert_eq!(page.saved[2].voices, ["ef_dora", "em_alex", "em_santa"]);
        assert!(page.saved[0].voices.iter().all(|v| v.starts_with('a')));
        let addable: Vec<&str> = page.addable.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(
            addable,
            [
                "English (US)",
                "French",
                "Hindi",
                "Italian",
                "Portuguese (Brazil)",
                "Mandarin",
            ]
        );
    }

    #[test]
    fn a_removed_system_language_can_be_added_again() {
        let page = view(&saved(&["es"]), true, None, &us(), &standard_voices());
        assert_eq!(page.addable[0].code, SYSTEM);
        assert_eq!(page.addable[0].name, "Use System Language");
        assert_eq!(page.addable.len(), 9);
    }

    #[test]
    fn the_page_says_which_language_reads_while_auto_detect_is_off() {
        let list = saved(&[SYSTEM, "es", "ja"]);
        let voices = standard_voices();
        assert_eq!(view(&list, false, None, &us(), &voices).in_use, SYSTEM);
        assert_eq!(view(&list, false, Some("ja"), &us(), &voices).in_use, "ja");
        assert_eq!(
            view(&list, false, Some("fr"), &us(), &voices).in_use,
            SYSTEM
        );
    }
}
