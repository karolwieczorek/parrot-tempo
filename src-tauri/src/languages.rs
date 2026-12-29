//! The languages speech can read in, the engines that read them, and which
//! saved language reads a text.
//!
//! Settings keep a list of saved languages, in the order the tray menu lists
//! them. Each one says which engine reads it and in which voice. With
//! auto-detect on, each text is read in the saved language it is written in,
//! or in the first one when that can't be told. With it off, every text is
//! read in one of them: the first, unless the tray menu chose another.

use std::fmt;

use serde::{Deserialize, Serialize};
use specta::Type;
use whatlang::{Detector, Lang};

use crate::managers::model::EngineType;
use crate::model_families::kokoro::phonemizer::voice_lang;

/// The code of "Use System Language": whatever language the system is set to.
pub const SYSTEM: &str = "system";
pub const SYSTEM_NAME: &str = "Use System Language";

/// Every engine, in the order one is chosen for a language that more than
/// one of them reads and the user hasn't chosen for.
pub const ENGINES: [EngineType; 2] = [EngineType::Kokoro, EngineType::Supertonic];

/// Supertonic's voices. Each of them speaks every language Supertonic reads.
const SUPERTONIC_VOICES: [&str; 10] = ["F1", "F2", "F3", "F4", "F5", "M1", "M2", "M3", "M4", "M5"];

/// How Kokoro reads a language: with voices of its own.
#[derive(Debug, PartialEq, Eq)]
struct KokoroLanguage {
    /// The language as Kokoro's voices know it (see `voice_lang`).
    lang: &'static str,
    /// Voice name prefixes to try when no voice is chosen, in order: the
    /// default voice where there is one, then any voice of the language.
    default_voices: &'static [&'static str],
    /// The voices Kokoro ships for it, the ones that read best first.
    voices: &'static [&'static str],
}

/// A language at least one engine reads.
#[derive(Debug, PartialEq, Eq)]
pub struct Language {
    /// How settings save and show it: "en-GB".
    pub code: &'static str,
    pub name: &'static str,
    /// What detection calls it. Detection can't tell US from UK English, so
    /// both are "English".
    pub detected_name: &'static str,
    detected_as: Lang,
    /// sentencex's code, for splitting a text into sentences. A language
    /// sentencex has no rules for is split by the rules of a close one.
    pub sentences: &'static str,
    /// Set when Kokoro reads it.
    kokoro: Option<KokoroLanguage>,
    /// Set when Supertonic reads it: the code its language tag takes.
    /// Supertonic has one English and one Portuguese, so both English
    /// entries read as "en" and Portuguese (Brazil) as "pt".
    supertonic: Option<&'static str>,
}

/// A language only Supertonic reads.
const fn supertonic(
    code: &'static str,
    name: &'static str,
    detected_as: Lang,
    sentences: &'static str,
) -> Language {
    Language {
        code,
        name,
        detected_name: name,
        detected_as,
        sentences,
        kokoro: None,
        supertonic: Some(code),
    }
}

/// Every language that can be saved, by name: the order settings offers
/// them in.
pub static LANGUAGES: [Language; 33] = [
    supertonic("ar", "Arabic", Lang::Ara, "ar"),
    supertonic("bg", "Bulgarian", Lang::Bul, "bg"),
    // sentencex has no Croatian rules; English ones split it.
    supertonic("hr", "Croatian", Lang::Hrv, "en"),
    // sentencex reads Czech by its Slovak rules.
    supertonic("cs", "Czech", Lang::Ces, "sk"),
    supertonic("da", "Danish", Lang::Dan, "da"),
    supertonic("nl", "Dutch", Lang::Nld, "nl"),
    Language {
        code: "en-US",
        name: "English (US)",
        detected_name: "English",
        detected_as: Lang::Eng,
        sentences: "en",
        kokoro: Some(KokoroLanguage {
            lang: "en-us",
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
        }),
        supertonic: Some("en"),
    },
    Language {
        code: "en-GB",
        name: "English (UK)",
        detected_name: "English",
        detected_as: Lang::Eng,
        sentences: "en",
        kokoro: Some(KokoroLanguage {
            lang: "en-gb",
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
        }),
        supertonic: Some("en"),
    },
    supertonic("et", "Estonian", Lang::Est, "en"),
    supertonic("fi", "Finnish", Lang::Fin, "fi"),
    Language {
        code: "fr",
        name: "French",
        detected_name: "French",
        detected_as: Lang::Fra,
        sentences: "fr",
        kokoro: Some(KokoroLanguage {
            lang: "fr",
            default_voices: &["ff_"],
            voices: &["ff_siwis"],
        }),
        supertonic: Some("fr"),
    },
    supertonic("de", "German", Lang::Deu, "de"),
    supertonic("el", "Greek", Lang::Ell, "el"),
    Language {
        code: "hi",
        name: "Hindi",
        detected_name: "Hindi",
        detected_as: Lang::Hin,
        sentences: "hi",
        kokoro: Some(KokoroLanguage {
            lang: "hi",
            default_voices: &["hf_", "hm_"],
            voices: &["hf_alpha", "hf_beta", "hm_omega", "hm_psi"],
        }),
        supertonic: Some("hi"),
    },
    supertonic("hu", "Hungarian", Lang::Hun, "en"),
    supertonic("id", "Indonesian", Lang::Ind, "en"),
    Language {
        code: "it",
        name: "Italian",
        detected_name: "Italian",
        detected_as: Lang::Ita,
        sentences: "it",
        kokoro: Some(KokoroLanguage {
            lang: "it",
            default_voices: &["if_", "im_"],
            voices: &["if_sara", "im_nicola"],
        }),
        supertonic: Some("it"),
    },
    Language {
        code: "ja",
        name: "Japanese",
        detected_name: "Japanese",
        detected_as: Lang::Jpn,
        sentences: "ja",
        kokoro: Some(KokoroLanguage {
            lang: "ja",
            default_voices: &["jf_", "jm_"],
            voices: &[
                "jf_alpha",
                "jf_gongitsune",
                "jf_nezumi",
                "jf_tebukuro",
                "jm_kumo",
            ],
        }),
        supertonic: Some("ja"),
    },
    supertonic("ko", "Korean", Lang::Kor, "en"),
    supertonic("lv", "Latvian", Lang::Lav, "en"),
    supertonic("lt", "Lithuanian", Lang::Lit, "en"),
    Language {
        code: "zh",
        name: "Mandarin",
        detected_name: "Mandarin",
        detected_as: Lang::Cmn,
        sentences: "zh",
        kokoro: Some(KokoroLanguage {
            lang: "cmn",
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
        }),
        supertonic: None,
    },
    supertonic("pl", "Polish", Lang::Pol, "pl"),
    Language {
        code: "pt-BR",
        name: "Portuguese (Brazil)",
        detected_name: "Portuguese",
        detected_as: Lang::Por,
        sentences: "pt",
        kokoro: Some(KokoroLanguage {
            lang: "pt-br",
            default_voices: &["pf_", "pm_"],
            voices: &["pf_dora", "pm_alex", "pm_santa"],
        }),
        supertonic: Some("pt"),
    },
    supertonic("ro", "Romanian", Lang::Ron, "en"),
    supertonic("ru", "Russian", Lang::Rus, "ru"),
    supertonic("sk", "Slovak", Lang::Slk, "sk"),
    supertonic("sl", "Slovenian", Lang::Slv, "en"),
    Language {
        code: "es",
        name: "Spanish",
        detected_name: "Spanish",
        detected_as: Lang::Spa,
        sentences: "es",
        kokoro: Some(KokoroLanguage {
            lang: "es",
            default_voices: &["ef_", "em_"],
            voices: &["ef_dora", "em_alex", "em_santa"],
        }),
        supertonic: Some("es"),
    },
    supertonic("sv", "Swedish", Lang::Swe, "en"),
    supertonic("tr", "Turkish", Lang::Tur, "en"),
    supertonic("uk", "Ukrainian", Lang::Ukr, "uk"),
    supertonic("vi", "Vietnamese", Lang::Vie, "en"),
];

/// The language that reads when nothing else fits. Every engine reads it.
fn english() -> &'static Language {
    Language::from_code("en-US").expect("English (US) is in the table")
}

/// The voices an engine's model is assumed to have until it has loaded and
/// said which it has, sorted.
pub fn standard_voices(engine: &EngineType) -> Vec<String> {
    let mut voices: Vec<String> = match engine {
        EngineType::Kokoro => LANGUAGES
            .iter()
            .filter_map(|language| language.kokoro.as_ref())
            .flat_map(|kokoro| kokoro.voices.iter().map(|voice| voice.to_string()))
            .collect(),
        EngineType::Supertonic => SUPERTONIC_VOICES.iter().map(|v| v.to_string()).collect(),
    };
    voices.sort_unstable();
    voices
}

/// How an engine is called where the user reads it.
pub fn engine_name(engine: &EngineType) -> &'static str {
    match engine {
        EngineType::Kokoro => "Kokoro",
        EngineType::Supertonic => "Supertonic 3",
    }
}

/// "Female 1" for Supertonic's "F1". `None` for a voice that isn't one of
/// its numbered voices.
pub fn numbered_voice_label(voice: &str) -> Option<String> {
    let mut chars = voice.chars();
    let gender = match chars.next()? {
        'F' => "Female",
        'M' => "Male",
        _ => return None,
    };
    let number = chars.as_str();
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("{gender} {number}"))
}

/// The engines that are installed, each with the voices of its model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Installed(Vec<(EngineType, Vec<String>)>);

impl Installed {
    /// `engines` with the voices each one's model has, sorted. An engine
    /// that hasn't said which voices it has is taken to have its standard
    /// ones.
    pub fn new(engines: impl IntoIterator<Item = (EngineType, Vec<String>)>) -> Self {
        let mut installed: Vec<(EngineType, Vec<String>)> = Vec::new();
        for (engine, voices) in engines {
            if installed.iter().any(|(listed, _)| *listed == engine) {
                continue;
            }
            let voices = if voices.is_empty() {
                standard_voices(&engine)
            } else {
                voices
            };
            installed.push((engine, voices));
        }
        Installed(installed)
    }

    /// `engines` with their standard voices.
    pub fn standard(engines: &[EngineType]) -> Self {
        Self::new(engines.iter().map(|engine| (engine.clone(), Vec::new())))
    }

    pub fn has(&self, engine: &EngineType) -> bool {
        self.0.iter().any(|(listed, _)| listed == engine)
    }

    /// The voices of `engine`'s model. Empty when it isn't installed.
    pub fn voices(&self, engine: &EngineType) -> &[String] {
        self.0
            .iter()
            .find(|(listed, _)| listed == engine)
            .map_or(&[], |(_, voices)| voices.as_slice())
    }

    /// The installed engines that read `language`, in the order of
    /// [`ENGINES`].
    pub fn engines_for(&self, language: &Language) -> Vec<EngineType> {
        ENGINES
            .iter()
            .filter(|engine| self.has(engine) && language.is_read_by(engine))
            .cloned()
            .collect()
    }

    pub fn reads(&self, language: &Language) -> bool {
        !self.engines_for(language).is_empty()
    }
}

impl Language {
    /// The language saved as `code`.
    pub fn from_code(code: &str) -> Option<&'static Language> {
        LANGUAGES.iter().find(|language| language.code == code)
    }

    /// The language a locale or language tag stands for: "es-MX" is Spanish
    /// and "en-AU" is English (US). `None` when no engine reads it.
    pub fn from_tag(tag: &str) -> Option<&'static Language> {
        let tag = tag.trim().to_ascii_lowercase().replace('_', "-");
        let base = tag.split('-').next().unwrap_or_default();
        let code = match (tag.as_str(), base) {
            ("en-gb" | "en-uk", _) => "en-GB",
            (_, "en") => "en-US",
            (_, "jp") => "ja",
            (_, "pt") => "pt-BR",
            (_, "zh" | "cmn" | "yue") => "zh",
            (_, base) => base,
        };
        Language::from_code(code)
    }

    /// The language the Kokoro voice `voice` speaks. Kokoro reads with a
    /// voice it can't place as US English.
    pub fn of_voice(voice: &str) -> &'static Language {
        // `voice_lang` looks at the first two bytes.
        let lang = if voice.is_ascii() {
            voice_lang(voice)
        } else {
            "en-us"
        };
        LANGUAGES
            .iter()
            .find(|language| {
                language
                    .kokoro
                    .as_ref()
                    .is_some_and(|kokoro| kokoro.lang == lang)
            })
            .unwrap_or_else(english)
    }

    pub fn is_read_by(&self, engine: &EngineType) -> bool {
        self.engine_code(engine).is_some()
    }

    /// Every engine that reads this language, in the order of [`ENGINES`].
    pub fn engines(&self) -> Vec<EngineType> {
        ENGINES
            .iter()
            .filter(|engine| self.is_read_by(engine))
            .cloned()
            .collect()
    }

    /// What `engine` calls this language: "en-us" for Kokoro, "en" for
    /// Supertonic. `None` when the engine doesn't read it.
    pub fn engine_code(&self, engine: &EngineType) -> Option<&'static str> {
        match engine {
            EngineType::Kokoro => self.kokoro.as_ref().map(|kokoro| kokoro.lang),
            EngineType::Supertonic => self.supertonic,
        }
    }

    /// The voices of `engine` that read this language among `available`,
    /// the voices its model has. Kokoro: the language's own, the ones that
    /// read best first, then the model's others. Supertonic: all of them.
    pub fn voices(&self, engine: &EngineType, available: &[String]) -> Vec<String> {
        match engine {
            EngineType::Kokoro => {
                let Some(kokoro) = &self.kokoro else {
                    return Vec::new();
                };
                let mut voices: Vec<String> = kokoro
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
            EngineType::Supertonic if self.supertonic.is_some() => available.to_vec(),
            EngineType::Supertonic => Vec::new(),
        }
    }

    /// The voice of `engine` that reads this language: `chosen` when the
    /// model has it and it reads this language, else the default voice.
    /// `available` is sorted. A Kokoro model without a voice for the
    /// language reads with an English one.
    pub fn voice(&self, engine: &EngineType, chosen: Option<&str>, available: &[String]) -> String {
        let voices = self.voices(engine, available);
        let chosen = chosen
            .map(str::trim)
            .filter(|chosen| !chosen.is_empty())
            .and_then(|chosen| voices.iter().find(|v| v.eq_ignore_ascii_case(chosen)));
        if let Some(voice) = chosen {
            return voice.clone();
        }
        match engine {
            EngineType::Kokoro => {
                let own = self.kokoro.as_ref().map_or(&[][..], |k| k.default_voices);
                let english = english()
                    .kokoro
                    .as_ref()
                    .map_or(&[][..], |k| k.default_voices);
                own.iter()
                    .chain(english)
                    .find_map(|prefix| available.iter().find(|v| v.starts_with(prefix)))
                    .or(available.first())
                    .cloned()
                    .unwrap_or_else(|| "af_heart".to_string())
            }
            EngineType::Supertonic => available
                .first()
                .cloned()
                .unwrap_or_else(|| SUPERTONIC_VOICES[0].to_string()),
        }
    }
}

/// What "Use System Language" stands for on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemLanguage {
    /// The system's locale as settings show it: "en-US", "pl-PL". Empty when
    /// the system doesn't say.
    pub locale: String,
    /// The system's language, when it is one an engine reads.
    own: Option<&'static Language>,
}

impl SystemLanguage {
    pub fn from_locale(locale: Option<&str>) -> Self {
        let locale = locale.unwrap_or_default().trim().replace('_', "-");
        SystemLanguage {
            own: Language::from_tag(&locale),
            locale,
        }
    }

    /// The language this computer is set to.
    pub fn current() -> Self {
        Self::from_locale(tauri_plugin_os::locale().as_deref())
    }

    /// The language that reads for it: the system's, or English when no
    /// installed engine reads the system's.
    pub fn language(&self, installed: &Installed) -> &'static Language {
        self.own
            .filter(|language| installed.reads(language))
            .unwrap_or_else(english)
    }

    /// No installed engine reads the system's language, so English reads.
    pub fn fallback(&self, installed: &Installed) -> bool {
        !self.own.is_some_and(|language| installed.reads(language))
    }
}

/// A language the user saved, with the engine and the voice that read it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct SavedLanguage {
    /// "system", or a language's code such as "en-GB".
    pub code: String,
    /// The engine that reads it. `None`: the first installed engine that
    /// reads the language.
    #[serde(default, deserialize_with = "known_engine")]
    pub engine: Option<EngineType>,
    /// The voice that reads it. `None`: the engine's default voice for the
    /// language.
    #[serde(default)]
    pub voice: Option<String>,
}

/// Reads a stored engine. One this version doesn't know, saved by a newer
/// version, is no engine: the rest of the list is kept.
fn known_engine<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<EngineType>, D::Error> {
    let stored = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(stored.and_then(|value| serde_json::from_value(value).ok()))
}

/// How a saved language is read: by which engine, in which voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub language: &'static Language,
    pub engine: EngineType,
    /// What the engine calls the language.
    pub engine_language: &'static str,
    pub voice: String,
    /// False when no installed engine reads the language: `engine` is then
    /// the one that would, once it is installed, and nothing can be read.
    pub installed: bool,
}

impl Reading {
    /// What to tell the user when the language can't be read.
    pub fn not_installed_message(&self) -> String {
        format!(
            "{} is read by {}, which isn't installed. Download it in Settings > Models, or choose another voice model for {} in Settings > Languages.",
            self.language.name,
            engine_name(&self.engine),
            self.language.name,
        )
    }
}

impl SavedLanguage {
    pub fn new(code: &str) -> Self {
        SavedLanguage {
            code: code.to_string(),
            engine: None,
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
    pub fn language(&self, system: &SystemLanguage, installed: &Installed) -> &'static Language {
        if self.is_system() {
            system.language(installed)
        } else {
            Language::from_code(&self.code).unwrap_or_else(english)
        }
    }

    /// How this entry is read. The engine is the saved one while it is
    /// installed and reads the language, else the first installed engine
    /// that does: a language only one installed engine reads is read by it.
    pub fn reading(&self, system: &SystemLanguage, installed: &Installed) -> Reading {
        let language = self.language(system, installed);
        let able = installed.engines_for(language);
        let saved = self.engine.as_ref();
        let engine = saved
            .filter(|engine| able.contains(engine))
            .or(able.first())
            .cloned();
        let is_installed = engine.is_some();
        let engine = engine
            .or_else(|| saved.filter(|e| language.is_read_by(e)).cloned())
            .or_else(|| language.engines().into_iter().next())
            .unwrap_or(EngineType::Kokoro);
        let standard;
        let available = if is_installed {
            installed.voices(&engine)
        } else {
            standard = standard_voices(&engine);
            &standard
        };
        // A voice chosen for another engine doesn't carry over.
        let chosen = self
            .voice
            .as_deref()
            .filter(|_| saved.is_none_or(|saved| *saved == engine));
        Reading {
            language,
            engine_language: language.engine_code(&engine).unwrap_or(language.code),
            voice: language.voice(&engine, chosen, available),
            engine,
            installed: is_installed,
        }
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
/// the first entry an installed engine reads. Without it, `chosen` reads, or
/// the first entry when nothing was chosen.
pub fn pick(
    saved: &[SavedLanguage],
    auto_detect: bool,
    chosen: Option<&str>,
    text: &str,
    system: &SystemLanguage,
    installed: &Installed,
) -> Pick {
    if !auto_detect {
        return Pick {
            index: position(saved, chosen),
            detected: false,
        };
    }
    let languages: Vec<&Language> = saved
        .iter()
        .map(|entry| entry.language(system, installed))
        .collect();
    let mut allowed: Vec<Lang> = Vec::new();
    for language in &languages {
        if !allowed.contains(&language.detected_as) {
            allowed.push(language.detected_as);
        }
    }
    let detected = detect(text, &allowed)
        .and_then(|lang| languages.iter().position(|l| l.detected_as == lang));
    let first_readable = || {
        languages
            .iter()
            .position(|language| installed.reads(language))
            .unwrap_or(0)
    };
    Pick {
        index: detected.unwrap_or_else(first_readable),
        detected: detected.is_some(),
    }
}

/// The saved language that reads `text` and how it is read: `pick`, then
/// that entry's engine, voice and language. `None` when nothing is saved.
pub fn route(
    saved: &[SavedLanguage],
    auto_detect: bool,
    chosen: Option<&str>,
    text: &str,
    system: &SystemLanguage,
    installed: &Installed,
) -> Option<(Pick, Reading)> {
    let pick = pick(saved, auto_detect, chosen, text, system, installed);
    let entry = saved.get(pick.index)?;
    Some((pick, entry.reading(system, installed)))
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
    /// The voice doesn't read the language, or the model doesn't have it.
    WrongVoice,
    /// No installed engine reads the language.
    NoEngine,
    /// The engine isn't installed or doesn't read the language.
    WrongEngine,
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
            ListError::NoEngine => "No installed voice model reads this language",
            ListError::WrongEngine => {
                "This voice model isn't installed or doesn't read this language"
            }
        })
    }
}

/// Saves the language `code` at the end of the list, read by the first
/// installed engine that reads it. "Use System Language" keeps no engine:
/// the language it stands for can change.
pub fn add(
    saved: &mut Vec<SavedLanguage>,
    code: &str,
    installed: &Installed,
) -> Result<(), ListError> {
    let mut entry = SavedLanguage::new(code);
    if code != SYSTEM {
        let language = Language::from_code(code).ok_or(ListError::UnknownLanguage)?;
        if saved.iter().any(|entry| entry.code == code) {
            return Err(ListError::AlreadySaved);
        }
        let engine = installed.engines_for(language).into_iter().next();
        entry.engine = Some(engine.ok_or(ListError::NoEngine)?);
    } else if saved.iter().any(|entry| entry.code == code) {
        return Err(ListError::AlreadySaved);
    }
    saved.push(entry);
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
/// the voices the engine that reads the language has for it. The engine is
/// saved with it: the voice is that engine's.
pub fn set_voice(
    saved: &mut [SavedLanguage],
    code: &str,
    voice: &str,
    system: &SystemLanguage,
    installed: &Installed,
) -> Result<(), ListError> {
    let entry = saved
        .iter_mut()
        .find(|entry| entry.code == code)
        .ok_or(ListError::NotSaved)?;
    let reading = entry.reading(system, installed);
    if !reading.installed {
        return Err(ListError::NoEngine);
    }
    let voices = reading
        .language
        .voices(&reading.engine, installed.voices(&reading.engine));
    if !voices.iter().any(|v| v == voice) {
        return Err(ListError::WrongVoice);
    }
    entry.engine = Some(reading.engine);
    entry.voice = Some(voice.to_string());
    Ok(())
}

/// Makes `engine` read the saved language `code`. It must be installed and
/// read the language. The voice starts over at the engine's default: voices
/// belong to one engine.
pub fn set_engine(
    saved: &mut [SavedLanguage],
    code: &str,
    engine: &EngineType,
    system: &SystemLanguage,
    installed: &Installed,
) -> Result<(), ListError> {
    let entry = saved
        .iter_mut()
        .find(|entry| entry.code == code)
        .ok_or(ListError::NotSaved)?;
    let language = entry.language(system, installed);
    if !installed.engines_for(language).contains(engine) {
        return Err(ListError::WrongEngine);
    }
    if entry.reading(system, installed).engine != *engine {
        entry.voice = None;
    }
    entry.engine = Some(engine.clone());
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

/// Gives a list from before languages said which engine reads them its
/// engine: Kokoro, the only engine there was, so every voice in the list is
/// one of Kokoro's. Returns whether the list changed.
pub fn adopt_kokoro(saved: &mut [SavedLanguage]) -> bool {
    let mut changed = false;
    for entry in saved.iter_mut().filter(|entry| entry.engine.is_none()) {
        entry.engine = Some(EngineType::Kokoro);
        changed = true;
    }
    changed
}

/// The saved languages for settings from before there was a list. Those had
/// one language (`selected_language`, "auto" for the system's) and one voice
/// that, when set, read everything whatever the language said. Kokoro was
/// the only engine then, and the list is the one it gave when it was.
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
    let kokoro = Installed::standard(&[EngineType::Kokoro]);
    let mut saved = vec![SavedLanguage::system()];
    let named = selected_language
        .filter(|tag| !tag.trim().eq_ignore_ascii_case("auto"))
        .and_then(Language::from_tag)
        .filter(|language| kokoro.reads(language))
        .filter(|language| *language != system.language(&kokoro));
    if let Some(language) = named {
        saved.insert(0, SavedLanguage::new(language.code));
    }
    let voice = selected_voice.map(str::trim).filter(|v| !v.is_empty());
    if let Some(voice) = voice {
        let language = Language::of_voice(voice);
        let speaks = |entry: &SavedLanguage| entry.language(system, &kokoro) == language;
        let mut entry = match saved.iter().position(speaks) {
            Some(index) => saved.remove(index),
            None => SavedLanguage::new(language.code),
        };
        entry.voice = Some(voice.to_string());
        saved.insert(0, entry);
    }
    adopt_kokoro(&mut saved);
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
    /// The languages that can still be added, in the order they are offered:
    /// the ones an installed engine reads.
    pub addable: Vec<LanguageOption>,
    /// The engines that are installed.
    pub installed: Vec<EngineType>,
}

#[derive(Serialize, Type, Debug, Clone, PartialEq, Eq)]
pub struct SavedLanguageView {
    /// "system", or a language's code such as "en-GB".
    pub code: String,
    pub name: String,
    /// Shown under the name: the code, or the system's locale.
    pub tag: String,
    /// Only on "Use System Language", when no installed engine reads the
    /// system's language: the name of the language that reads instead.
    pub fallback: Option<String>,
    /// The engine that reads it.
    pub engine: EngineType,
    /// The installed engines that read it, to choose from.
    pub engines: Vec<EngineType>,
    /// False when no installed engine reads it: `engine` is the one that
    /// would, and texts in this language can't be read until it is installed.
    pub engine_installed: bool,
    /// The voice that reads it.
    pub voice: String,
    /// The engine's voices for it, to choose from.
    pub voices: Vec<String>,
}

#[derive(Serialize, Type, Debug, Clone, PartialEq, Eq)]
pub struct LanguageOption {
    pub code: String,
    pub name: String,
}

/// What the Languages page shows for these settings.
pub fn view(
    saved: &[SavedLanguage],
    auto_detect: bool,
    chosen: Option<&str>,
    system: &SystemLanguage,
    installed: &Installed,
) -> LanguagesView {
    let is_saved = |code: &str| saved.iter().any(|entry| entry.code == code);
    let option = |code: &str, name: &str| LanguageOption {
        code: code.to_string(),
        name: name.to_string(),
    };
    let readable = LANGUAGES.iter().filter(|l| installed.reads(l));
    let addable = [option(SYSTEM, SYSTEM_NAME)]
        .into_iter()
        .chain(readable.map(|l| option(l.code, l.name)))
        .filter(|option| !is_saved(&option.code))
        .collect();
    let rows = saved
        .iter()
        .map(|entry| {
            let reading = entry.reading(system, installed);
            let language = reading.language;
            let is_system = entry.is_system();
            let fallback = is_system && system.fallback(installed);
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
                fallback: fallback.then(|| language.name.to_string()),
                engines: installed.engines_for(language),
                engine_installed: reading.installed,
                voices: if reading.installed {
                    language.voices(&reading.engine, installed.voices(&reading.engine))
                } else {
                    Vec::new()
                },
                voice: reading.voice,
                engine: reading.engine,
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
        installed: ENGINES
            .iter()
            .filter(|engine| installed.has(engine))
            .cloned()
            .collect(),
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
    const GERMAN: &str = "Die Regierung hat neue wirtschaftliche Maßnahmen für das nächste Jahr \
                          angekündigt, aber viele Menschen wissen noch nicht, was sie davon halten sollen.";
    const RUSSIAN: &str = "Правительство объявило о новых экономических мерах на следующий год, \
                           но многие люди до сих пор не знают, что о них думать.";
    const KOREAN: &str = "정부는 내년을 위한 새로운 경제 대책을 발표했지만 많은 사람들은 아직 어떻게 생각해야 할지 모릅니다.";

    fn us() -> SystemLanguage {
        SystemLanguage::from_locale(Some("en-US"))
    }

    const KOKORO: EngineType = EngineType::Kokoro;
    const SUPERTONIC: EngineType = EngineType::Supertonic;

    /// Only Kokoro is installed, as before there was a second engine.
    fn kokoro() -> Installed {
        Installed::standard(&[KOKORO])
    }

    fn supertonic_only() -> Installed {
        Installed::standard(&[SUPERTONIC])
    }

    fn both() -> Installed {
        Installed::standard(&ENGINES)
    }

    /// `pick` with only Kokoro installed.
    fn pick(
        saved: &[SavedLanguage],
        auto_detect: bool,
        chosen: Option<&str>,
        text: &str,
        system: &SystemLanguage,
    ) -> Pick {
        super::pick(saved, auto_detect, chosen, text, system, &kokoro())
    }

    /// The voice that reads `entry` with only Kokoro installed.
    fn voice_of(entry: &SavedLanguage, system: &SystemLanguage) -> String {
        entry.reading(system, &kokoro()).voice
    }

    fn language(code: &str) -> &'static Language {
        Language::from_code(code).unwrap()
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
    fn the_languages_of_both_engines_can_be_saved() {
        // Kokoro's nine and Supertonic's 31, merged by language.
        assert_eq!(LANGUAGES.len(), 33);
        let names: Vec<&str> = LANGUAGES.iter().map(|language| language.name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        // By name, with US English before UK English.
        sorted.swap(6, 7);
        assert_eq!(names, sorted);
        for language in &LANGUAGES {
            assert_eq!(Language::from_code(language.code), Some(language));
            assert!(!language.engines().is_empty(), "{}", language.code);
        }
        assert_eq!(Language::from_code("klingon"), None);
        assert_eq!(Language::from_code("EN-us"), None);
    }

    #[test]
    fn kokoro_reads_its_nine_languages_with_voices_of_their_own() {
        let read: Vec<&str> = LANGUAGES
            .iter()
            .filter(|language| language.is_read_by(&KOKORO))
            .map(|language| language.code)
            .collect();
        assert_eq!(
            read,
            ["en-US", "en-GB", "fr", "hi", "it", "ja", "zh", "pt-BR", "es"]
        );
        let voices = standard_voices(&KOKORO);
        for code in read {
            let language = language(code);
            let kokoro = language.kokoro.as_ref().unwrap();
            // Every language has its own voices, and its default is one.
            assert!(!kokoro.voices.is_empty(), "{code}");
            for voice in kokoro.voices {
                assert_eq!(Language::of_voice(voice), language, "{voice}");
            }
            let default = language.voice(&KOKORO, None, &voices);
            assert_eq!(Language::of_voice(&default), language);
        }
        assert_eq!(language("zh").engine_code(&KOKORO), Some("cmn"));
        assert_eq!(language("en-GB").engine_code(&KOKORO), Some("en-gb"));
        assert_eq!(language("pl").engine_code(&KOKORO), None);
        assert!(language("pl").voices(&KOKORO, &voices).is_empty());
    }

    #[test]
    fn supertonic_reads_its_31_languages_in_every_voice() {
        use crate::model_families::supertonic::text;
        let mut codes: Vec<&str> = LANGUAGES
            .iter()
            .filter_map(|language| language.engine_code(&SUPERTONIC))
            .collect();
        codes.sort_unstable();
        // Both English entries read as Supertonic's one English.
        codes.dedup();
        let mut model = text::LANGUAGES.to_vec();
        model.sort_unstable();
        assert_eq!(codes, model);
        for language in &LANGUAGES {
            if let Some(code) = language.engine_code(&SUPERTONIC) {
                // The engine takes the code as it is.
                assert_eq!(text::model_language(code), Some(code));
            }
        }
        assert_eq!(language("en-US").engine_code(&SUPERTONIC), Some("en"));
        assert_eq!(language("en-GB").engine_code(&SUPERTONIC), Some("en"));
        assert_eq!(language("pt-BR").engine_code(&SUPERTONIC), Some("pt"));
        // Mandarin is Kokoro's alone.
        assert_eq!(language("zh").engines(), [KOKORO]);
        assert_eq!(language("pl").engines(), [SUPERTONIC]);
        assert_eq!(language("es").engines(), [KOKORO, SUPERTONIC]);

        let voices = standard_voices(&SUPERTONIC);
        assert_eq!(voices.len(), 10);
        let polish = language("pl");
        assert_eq!(polish.voices(&SUPERTONIC, &voices), voices);
        assert_eq!(polish.voice(&SUPERTONIC, None, &voices), "F1");
        assert_eq!(polish.voice(&SUPERTONIC, Some("m3"), &voices), "M3");
        assert_eq!(polish.voice(&SUPERTONIC, Some("af_heart"), &voices), "F1");
        assert_eq!(polish.voice(&SUPERTONIC, None, &[]), "F1");
        assert!(language("zh").voices(&SUPERTONIC, &voices).is_empty());
    }

    #[test]
    fn supertonic_voices_are_shown_by_gender_and_number() {
        assert_eq!(numbered_voice_label("F1").as_deref(), Some("Female 1"));
        assert_eq!(numbered_voice_label("M5").as_deref(), Some("Male 5"));
        assert_eq!(numbered_voice_label("M12").as_deref(), Some("Male 12"));
        for other in ["af_heart", "F", "Fx", "f1", "X1", "", "Mąż"] {
            assert_eq!(numbered_voice_label(other), None, "{other}");
        }
    }

    #[test]
    fn every_language_can_be_detected_and_split_into_sentences() {
        // The codes sentencex has rules of its own for ("zh" is split by
        // the rules its fallback chain ends in).
        const SPLIT: [&str; 19] = [
            "ar", "bg", "da", "de", "el", "en", "es", "fi", "fr", "hi", "it", "ja", "nl", "pl",
            "pt", "ru", "sk", "uk", "zh",
        ];
        for language in &LANGUAGES {
            assert!(SPLIT.contains(&language.sentences), "{}", language.code);
            // whatlang knows the language: it can be put on an allowlist.
            assert!(
                Lang::all().contains(&language.detected_as),
                "{}",
                language.code
            );
        }
        // Only the two English entries share a detected language.
        let mut detected: Vec<&str> = LANGUAGES.iter().map(|l| l.detected_as.code()).collect();
        detected.sort_unstable();
        detected.dedup();
        assert_eq!(detected.len(), LANGUAGES.len() - 1);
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
        assert_eq!(code("pl-PL"), Some("pl"));
        assert_eq!(code("de"), Some("de"));
        assert_eq!(code("ko_KR"), Some("ko"));
        assert_eq!(code("jp"), Some("ja"));
        assert_eq!(code("system"), None);
        assert_eq!(code("xx-YY"), None);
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
        assert_eq!(sentences("pl"), "pl");
        // Languages sentencex has no rules for.
        assert_eq!(sentences("cs"), "sk");
        assert_eq!(sentences("ko"), "en");
        assert_eq!(sentences("sv"), "en");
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
        let voice = |code: &str| language(code).voice(&KOKORO, None, &voices);
        assert_eq!(voice("en-US"), "af_heart");
        assert_eq!(voice("en-GB"), "bm_lewis");
        // A model without a voice for the language reads with English.
        assert_eq!(voice("fr"), "af_heart");
    }

    #[test]
    fn the_first_voice_reads_when_the_default_is_missing() {
        let voices = strings(&["af_alloy", "af_bella", "bf_alice"]);
        let voice = |code: &str| language(code).voice(&KOKORO, None, &voices);
        assert_eq!(voice("en-US"), "af_alloy");
        assert_eq!(voice("en-GB"), "bf_alice");
        assert_eq!(english().voice(&KOKORO, None, &[]), "af_heart");
    }

    #[test]
    fn a_chosen_voice_reads_only_its_own_language() {
        let voices = strings(&["af_heart", "af_sarah", "ff_siwis", "jf_alpha", "jf_nezumi"]);
        let japanese = language("ja");
        assert_eq!(
            japanese.voice(&KOKORO, Some("jf_nezumi"), &voices),
            "jf_nezumi"
        );
        assert_eq!(
            japanese.voice(&KOKORO, Some("JF_Nezumi"), &voices),
            "jf_nezumi"
        );
        // A voice of another language, and one the model doesn't have.
        assert_eq!(
            japanese.voice(&KOKORO, Some("af_sarah"), &voices),
            "jf_alpha"
        );
        assert_eq!(
            japanese.voice(&KOKORO, Some("jf_tebukuro"), &voices),
            "jf_alpha"
        );
        assert_eq!(japanese.voice(&KOKORO, Some("  "), &voices), "jf_alpha");
    }

    #[test]
    fn a_language_lists_only_its_own_voices() {
        let known = strings(&["af_bella", "af_heart", "af_zoe", "am_puck", "bf_emma"]);
        // The ones that read best first, then the model's others.
        assert_eq!(
            english().voices(&KOKORO, &known),
            ["af_heart", "af_bella", "am_puck", "af_zoe"]
        );
        let british = language("en-GB");
        assert_eq!(british.voices(&KOKORO, &known), ["bf_emma"]);
        assert!(language("ja").voices(&KOKORO, &known).is_empty());
        // Kokoro reads a voice it can't place as US English.
        assert_eq!(Language::of_voice("custom"), english());
        assert_eq!(Language::of_voice("żółw"), english());
    }

    #[test]
    fn standard_voices_are_sorted_and_unique() {
        for engine in ENGINES {
            let voices = standard_voices(&engine);
            let mut tidy = voices.clone();
            tidy.sort_unstable();
            tidy.dedup();
            assert_eq!(voices, tidy);
            assert!(!voices.is_empty());
        }
    }

    // --- Use System Language --------------------------------------------

    #[test]
    fn the_system_language_reads_in_its_own_language() {
        let system = SystemLanguage::from_locale(Some("ja_JP"));
        assert_eq!(system.locale, "ja-JP");
        assert_eq!(system.language(&kokoro()).code, "ja");
        assert!(!system.fallback(&kokoro()));
        assert_eq!(
            SavedLanguage::system().language(&system, &kokoro()).code,
            "ja"
        );

        let british = SystemLanguage::from_locale(Some("en-GB"));
        assert_eq!(british.language(&kokoro()).code, "en-GB");
        assert_eq!(voice_of(&SavedLanguage::system(), &british), "bm_lewis");
    }

    #[test]
    fn a_system_language_no_installed_engine_reads_falls_back_to_english() {
        let polish = SystemLanguage::from_locale(Some("pl-PL"));
        assert_eq!(polish.locale, "pl-PL");
        assert_eq!(polish.language(&kokoro()).code, "en-US");
        assert!(polish.fallback(&kokoro()));
        assert_eq!(voice_of(&SavedLanguage::system(), &polish), "af_heart");

        // The page says so on the row.
        let page = view(&saved(&[SYSTEM]), true, None, &polish, &kokoro());
        assert_eq!(page.system_locale, "pl-PL");
        assert_eq!(page.saved[0].tag, "pl-PL");
        assert_eq!(page.saved[0].fallback.as_deref(), Some("English (US)"));
        assert!(page.saved[0].voices.iter().all(|v| v.starts_with('a')));

        // A system that doesn't say its language reads in English too.
        let unknown = SystemLanguage::from_locale(None);
        assert_eq!(unknown.language(&both()).code, "en-US");
        assert!(unknown.fallback(&both()));
        assert_eq!(unknown.locale, "");
    }

    #[test]
    fn the_system_language_reads_once_an_engine_that_reads_it_is_installed() {
        let polish = SystemLanguage::from_locale(Some("pl-PL"));
        assert_eq!(polish.language(&both()).code, "pl");
        assert!(!polish.fallback(&both()));
        let reading = SavedLanguage::system().reading(&polish, &both());
        assert_eq!(reading.engine, SUPERTONIC);
        assert_eq!(reading.engine_language, "pl");
        assert_eq!(reading.voice, "F1");
        assert!(reading.installed);
        let page = view(&saved(&[SYSTEM]), true, None, &polish, &both());
        assert_eq!(page.saved[0].fallback, None);
        assert_eq!(page.saved[0].tag, "pl-PL");

        // A Kokoro voice chosen while English read for it doesn't fit, and
        // Kokoro saved as its engine doesn't read Polish.
        let mut entry = SavedLanguage::system();
        entry.engine = Some(KOKORO);
        entry.voice = Some("af_bella".to_string());
        assert_eq!(entry.reading(&polish, &kokoro()).voice, "af_bella");
        let reading = entry.reading(&polish, &both());
        assert_eq!((reading.engine, reading.voice.as_str()), (SUPERTONIC, "F1"));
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
        assert_eq!(add(&mut list, "ja", &kokoro()), Ok(()));
        assert_eq!(add(&mut list, "en-GB", &kokoro()), Ok(()));
        assert_eq!(codes(&list), [SYSTEM, "ja", "en-GB"]);
        assert_eq!(
            add(&mut list, "ja", &kokoro()),
            Err(ListError::AlreadySaved)
        );
        assert_eq!(
            add(&mut list, SYSTEM, &kokoro()),
            Err(ListError::AlreadySaved)
        );
        assert_eq!(
            add(&mut list, "klingon", &kokoro()),
            Err(ListError::UnknownLanguage)
        );
        // A language no installed engine reads.
        assert_eq!(add(&mut list, "pl", &kokoro()), Err(ListError::NoEngine));
        assert_eq!(codes(&list), [SYSTEM, "ja", "en-GB"]);
        // A language is saved with the engine that reads it; "Use System
        // Language" isn't, since what it stands for can change.
        assert_eq!(list[0].engine, None);
        assert_eq!(list[1].engine, Some(KOKORO));
        assert_eq!(add(&mut list, "pl", &both()), Ok(()));
        assert_eq!(list[3].engine, Some(SUPERTONIC));
        // Kokoro reads a language both engines read until the user says
        // otherwise.
        assert_eq!(add(&mut list, "es", &both()), Ok(()));
        assert_eq!(list[4].engine, Some(KOKORO));
        assert_eq!(add(&mut list, "fr", &supertonic_only()), Ok(()));
        assert_eq!(list[5].engine, Some(SUPERTONIC));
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
        assert_eq!(add(&mut list, SYSTEM, &kokoro()), Ok(()));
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
        let installed = kokoro();
        let mut list = saved(&[SYSTEM, "es"]);
        assert_eq!(
            set_voice(&mut list, "es", "em_alex", &us(), &installed),
            Ok(())
        );
        assert_eq!(list[1].voice.as_deref(), Some("em_alex"));
        // The voice is the engine's, so the engine is saved with it.
        assert_eq!(list[1].engine, Some(KOKORO));
        assert_eq!(
            set_voice(&mut list, SYSTEM, "af_bella", &us(), &installed),
            Ok(())
        );
        assert_eq!(voice_of(&list[0], &us()), "af_bella");

        let wrong = Err(ListError::WrongVoice);
        assert_eq!(
            set_voice(&mut list, "es", "af_bella", &us(), &installed),
            wrong
        );
        assert_eq!(
            set_voice(&mut list, SYSTEM, "bf_emma", &us(), &installed),
            wrong
        );
        assert_eq!(
            set_voice(&mut list, "es", "ef_nobody", &us(), &installed),
            wrong
        );
        // A voice of the other engine.
        assert_eq!(set_voice(&mut list, "es", "F1", &us(), &both()), wrong);
        assert_eq!(
            set_voice(&mut list, "ja", "jf_alpha", &us(), &installed),
            Err(ListError::NotSaved)
        );
        assert_eq!(list[1].voice.as_deref(), Some("em_alex"));

        // When the system's language changes, its voice no longer fits and
        // the new language's default reads.
        let japanese = SystemLanguage::from_locale(Some("ja-JP"));
        assert_eq!(voice_of(&list[0], &japanese), "jf_alpha");
    }

    // --- engines --------------------------------------------------------

    fn entry_of(code: &str, engine: Option<EngineType>, voice: Option<&str>) -> SavedLanguage {
        SavedLanguage {
            code: code.to_string(),
            engine,
            voice: voice.map(str::to_string),
        }
    }

    #[test]
    fn a_language_is_read_by_the_engine_saved_for_it() {
        let spanish = entry_of("es", Some(SUPERTONIC), Some("M2"));
        let reading = spanish.reading(&us(), &both());
        assert_eq!(reading.language.code, "es");
        assert_eq!(reading.engine, SUPERTONIC);
        assert_eq!(reading.engine_language, "es");
        assert_eq!(reading.voice, "M2");
        assert!(reading.installed);

        let mandarin = entry_of("zh", Some(KOKORO), Some("zm_yunxi"));
        let reading = mandarin.reading(&us(), &both());
        assert_eq!(reading.engine, KOKORO);
        assert_eq!(reading.engine_language, "cmn");
        assert_eq!(reading.voice, "zm_yunxi");

        // English (UK) by Supertonic is Supertonic's one English.
        let british = entry_of("en-GB", Some(SUPERTONIC), None);
        let reading = british.reading(&us(), &both());
        assert_eq!(
            (reading.engine_language, reading.voice.as_str()),
            ("en", "F1")
        );
    }

    #[test]
    fn a_language_without_a_saved_engine_is_read_by_the_first_installed_one() {
        let spanish = SavedLanguage::new("es");
        assert_eq!(spanish.reading(&us(), &both()).engine, KOKORO);
        assert_eq!(spanish.reading(&us(), &kokoro()).engine, KOKORO);
        let reading = spanish.reading(&us(), &supertonic_only());
        assert_eq!(reading.engine, SUPERTONIC);
        assert_eq!(reading.voice, "F1");
        assert!(reading.installed);
    }

    #[test]
    fn the_only_installed_engine_that_reads_a_language_reads_it() {
        // Kokoro was saved and has been deleted since: Supertonic reads
        // Spanish too, in its own default voice.
        let spanish = entry_of("es", Some(KOKORO), Some("em_alex"));
        let reading = spanish.reading(&us(), &supertonic_only());
        assert_eq!(reading.engine, SUPERTONIC);
        assert_eq!(reading.voice, "F1");
        assert!(reading.installed);
        // Kokoro back, so is its voice.
        let reading = spanish.reading(&us(), &both());
        assert_eq!(
            (reading.engine, reading.voice.as_str()),
            (KOKORO, "em_alex")
        );
        // An engine saved for a language it doesn't read.
        let polish = entry_of("pl", Some(KOKORO), None);
        assert_eq!(polish.reading(&us(), &both()).engine, SUPERTONIC);
    }

    #[test]
    fn a_language_whose_engine_is_not_installed_cannot_be_read() {
        // Supertonic was deleted: nothing else reads Polish.
        let polish = entry_of("pl", Some(SUPERTONIC), Some("M3"));
        let reading = polish.reading(&us(), &kokoro());
        assert!(!reading.installed);
        assert_eq!(reading.language.code, "pl");
        assert_eq!(reading.engine, SUPERTONIC);
        assert_eq!(reading.voice, "M3");
        let message = reading.not_installed_message();
        assert!(message.contains("Polish"), "{message}");
        assert!(message.contains("Supertonic 3"), "{message}");

        // Mandarin with only Supertonic installed, and anything with no
        // engine installed at all.
        let mandarin = SavedLanguage::new("zh");
        let reading = mandarin.reading(&us(), &supertonic_only());
        assert_eq!((reading.engine, reading.installed), (KOKORO, false));
        let nothing = Installed::default();
        let reading = SavedLanguage::system().reading(&us(), &nothing);
        assert_eq!((reading.engine, reading.installed), (KOKORO, false));
        assert_eq!(reading.voice, "af_heart");

        // The page says so, offers no voices, and keeps the row.
        let list = vec![SavedLanguage::system(), polish];
        let page = view(&list, true, None, &us(), &kokoro());
        assert!(page.saved[0].engine_installed);
        let row = &page.saved[1];
        assert!(!row.engine_installed);
        assert_eq!(row.engine, SUPERTONIC);
        assert!(row.engines.is_empty());
        assert!(row.voices.is_empty());
        assert_eq!(row.voice, "M3");
        // Its voice can't be changed until the engine is back.
        let mut list = list;
        assert_eq!(
            set_voice(&mut list, "pl", "M1", &us(), &kokoro()),
            Err(ListError::NoEngine)
        );
        assert_eq!(
            set_engine(&mut list, "pl", &SUPERTONIC, &us(), &kokoro()),
            Err(ListError::WrongEngine)
        );
    }

    #[test]
    fn the_engine_of_a_language_can_be_changed_to_another_that_reads_it() {
        let mut list = vec![
            entry_of("es", Some(KOKORO), Some("em_alex")),
            entry_of("zh", Some(KOKORO), None),
            SavedLanguage::system(),
        ];
        assert_eq!(
            set_engine(&mut list, "es", &SUPERTONIC, &us(), &both()),
            Ok(())
        );
        // The voice starts over: Kokoro's isn't one of Supertonic's.
        assert_eq!(list[0], entry_of("es", Some(SUPERTONIC), None));
        assert_eq!(list[0].reading(&us(), &both()).voice, "F1");
        assert_eq!(set_voice(&mut list, "es", "M4", &us(), &both()), Ok(()));
        // Choosing the engine that already reads keeps the voice.
        assert_eq!(
            set_engine(&mut list, "es", &SUPERTONIC, &us(), &both()),
            Ok(())
        );
        assert_eq!(list[0].voice.as_deref(), Some("M4"));
        assert_eq!(
            set_engine(&mut list, SYSTEM, &SUPERTONIC, &us(), &both()),
            Ok(())
        );
        assert_eq!(list[2].reading(&us(), &both()).engine, SUPERTONIC);

        let wrong = Err(ListError::WrongEngine);
        // Supertonic doesn't read Mandarin, and isn't always installed.
        assert_eq!(
            set_engine(&mut list, "zh", &SUPERTONIC, &us(), &both()),
            wrong
        );
        assert_eq!(
            set_engine(&mut list, "es", &KOKORO, &us(), &supertonic_only()),
            wrong
        );
        assert_eq!(
            set_engine(&mut list, "fr", &KOKORO, &us(), &both()),
            Err(ListError::NotSaved)
        );
    }

    // --- routing --------------------------------------------------------

    #[test]
    fn each_text_goes_to_the_engine_of_its_language() {
        let list = vec![
            SavedLanguage::system(),
            entry_of("zh", Some(KOKORO), None),
            entry_of("pl", Some(SUPERTONIC), Some("M1")),
            entry_of("es", Some(SUPERTONIC), None),
        ];
        let read = |text: &str| {
            let (pick, reading) = route(&list, true, None, text, &us(), &both()).unwrap();
            assert!(pick.detected, "{text}");
            (reading.engine, reading.engine_language, reading.voice)
        };
        assert_eq!(read(ENGLISH), (KOKORO, "en-us", "af_heart".to_string()));
        assert_eq!(read(MANDARIN), (KOKORO, "cmn", "zf_xiaobei".to_string()));
        assert_eq!(read(POLISH), (SUPERTONIC, "pl", "M1".to_string()));
        assert_eq!(read(SPANISH), (SUPERTONIC, "es", "F1".to_string()));

        // Without auto-detect the chosen language's engine reads everything.
        let (pick, reading) = route(&list, false, Some("pl"), ENGLISH, &us(), &both()).unwrap();
        assert_eq!((pick.index, pick.detected), (2, false));
        assert_eq!(reading.engine, SUPERTONIC);
        assert_eq!(route(&[], true, None, ENGLISH, &us(), &both()), None);
    }

    #[test]
    fn only_saved_languages_are_detected_whatever_the_engines_read() {
        // Polish isn't saved, so a Polish text is read in a saved language
        // even with Supertonic installed.
        let list = saved(&["es", SYSTEM]);
        let pick = super::pick(&list, true, None, POLISH, &us(), &both());
        assert!(pick.index < list.len());
        let list = saved(&["es", SYSTEM, "pl", "de", "ru", "ko"]);
        for (text, code) in [
            (POLISH, "pl"),
            (GERMAN, "de"),
            (RUSSIAN, "ru"),
            (KOREAN, "ko"),
            (SPANISH, "es"),
            (ENGLISH, SYSTEM),
        ] {
            let pick = super::pick(&list, true, None, text, &us(), &both());
            assert_eq!(list[pick.index].code, code, "{text}");
            assert!(pick.detected, "{text}");
        }
    }

    #[test]
    fn a_text_in_a_language_that_cannot_be_read_is_not_read_in_another() {
        // Supertonic was deleted. A Polish text still goes to Polish, so the
        // user is told why it isn't read.
        let list = vec![
            entry_of("pl", Some(SUPERTONIC), None),
            SavedLanguage::system(),
        ];
        let (pick, reading) = route(&list, true, None, POLISH, &us(), &kokoro()).unwrap();
        assert_eq!((pick.index, pick.detected), (0, true));
        assert!(!reading.installed);
        // A text whose language can't be told skips it: the first language
        // that can be read reads.
        let (pick, reading) = route(&list, true, None, "12345", &us(), &kokoro()).unwrap();
        assert_eq!((pick.index, pick.detected), (1, false));
        assert!(reading.installed);
        assert_eq!(reading.engine, KOKORO);
        // With nothing readable the first entry says why.
        let (pick, reading) = route(&list[..1], true, None, "12345", &us(), &kokoro()).unwrap();
        assert_eq!(pick.index, 0);
        assert!(!reading.installed);
        // Auto-detect off: the chosen language reads, or says it can't.
        let (pick, reading) = route(&list, false, Some("pl"), ENGLISH, &us(), &kokoro()).unwrap();
        assert_eq!(pick.index, 0);
        assert!(!reading.installed);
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

    /// An entry as settings from before the second engine become: Kokoro's.
    fn entry(code: &str, voice: Option<&str>) -> SavedLanguage {
        entry_of(code, Some(KOKORO), voice)
    }

    #[test]
    fn a_list_from_before_the_second_engine_becomes_kokoros() {
        let mut list = saved(&[SYSTEM, "es", "ja"]);
        list[1].voice = Some("em_alex".to_string());
        let before = list.clone();
        assert!(adopt_kokoro(&mut list));
        assert_eq!(
            list,
            [
                entry(SYSTEM, None),
                entry("es", Some("em_alex")),
                entry("ja", None)
            ]
        );
        assert!(!adopt_kokoro(&mut list));
        // It reads as it did, with Kokoro alone and next to Supertonic.
        for installed in [kokoro(), both()] {
            for (old, new) in before.iter().zip(&list) {
                let reading = new.reading(&us(), &installed);
                assert_eq!(reading, old.reading(&us(), &kokoro()));
                assert_eq!(reading.engine, KOKORO);
            }
        }
        // An engine that was chosen since is kept.
        let mut list = vec![
            entry_of("es", Some(SUPERTONIC), None),
            SavedLanguage::new("fr"),
        ];
        assert!(adopt_kokoro(&mut list));
        assert_eq!(list[0].engine, Some(SUPERTONIC));
        assert_eq!(list[1].engine, Some(KOKORO));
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
        // A language Kokoro, the only engine there was, can't read in.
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
            assert_eq!(voice_of(&list[0], &us()), expected, "{language}");
            assert!(!tidy(&mut list.clone()));
        }
    }

    // --- the page -------------------------------------------------------

    #[test]
    fn the_page_lists_the_saved_languages_and_the_ones_to_add() {
        let mut list = saved(&[SYSTEM, "en-GB", "es", "ja"]);
        list[1].voice = Some("bf_emma".to_string());
        let page = view(&list, true, None, &us(), &kokoro());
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
                "Mandarin",
                "Portuguese (Brazil)",
            ]
        );
        assert_eq!(page.installed, [KOKORO]);
        for row in &page.saved {
            assert_eq!((&row.engine, row.engine_installed), (&KOKORO, true));
            assert_eq!(row.engines, [KOKORO]);
        }
    }

    #[test]
    fn the_page_offers_every_language_of_the_installed_engines() {
        let list = vec![
            SavedLanguage::system(),
            entry_of("es", Some(SUPERTONIC), Some("M2")),
            entry_of("zh", None, None),
            entry_of("pl", None, None),
        ];
        let page = view(&list, true, None, &us(), &both());
        assert_eq!(page.installed, [KOKORO, SUPERTONIC]);
        // "Use System Language" is saved, as are three of the 33.
        assert_eq!(page.addable.len(), 30);
        assert!(page.addable.iter().any(|option| option.code == "de"));
        let rows: Vec<(&str, &EngineType, &str, usize)> = page
            .saved
            .iter()
            .map(|row| {
                (
                    row.code.as_str(),
                    &row.engine,
                    row.voice.as_str(),
                    row.engines.len(),
                )
            })
            .collect();
        // The engine can be chosen where both read the language.
        assert_eq!(
            rows,
            [
                (SYSTEM, &KOKORO, "af_heart", 2),
                ("es", &SUPERTONIC, "M2", 2),
                ("zh", &KOKORO, "zf_xiaobei", 1),
                ("pl", &SUPERTONIC, "F1", 1),
            ]
        );
        assert_eq!(page.saved[1].voices, standard_voices(&SUPERTONIC));

        // With Supertonic alone Mandarin isn't offered, and with nothing
        // installed only "Use System Language" is.
        let page = view(&saved(&["es"]), true, None, &us(), &supertonic_only());
        assert_eq!(page.addable.len(), 32);
        assert!(!page.addable.iter().any(|option| option.code == "zh"));
        let page = view(&saved(&["es"]), true, None, &us(), &Installed::default());
        assert_eq!(page.addable.len(), 1);
    }

    #[test]
    fn a_removed_system_language_can_be_added_again() {
        let page = view(&saved(&["es"]), true, None, &us(), &kokoro());
        assert_eq!(page.addable[0].code, SYSTEM);
        assert_eq!(page.addable[0].name, "Use System Language");
        assert_eq!(page.addable.len(), 9);
    }

    #[test]
    fn the_page_says_which_language_reads_while_auto_detect_is_off() {
        let list = saved(&[SYSTEM, "es", "ja"]);
        let voices = kokoro();
        assert_eq!(view(&list, false, None, &us(), &voices).in_use, SYSTEM);
        assert_eq!(view(&list, false, Some("ja"), &us(), &voices).in_use, "ja");
        assert_eq!(
            view(&list, false, Some("fr"), &us(), &voices).in_use,
            SYSTEM
        );
    }
}
