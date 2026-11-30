use async_trait::async_trait;
use toprail_core::{CoreError, TranslationEngineKind, TranslationRequest, TranslationResult};

/// Pluggable developer translation engine (BYOK LLM / Ollama / DeepL / LibreTranslate / Local CLI).
///
/// Strictly NO Vocab / ECDICT / flashcard / dictionary scraping dependencies.
#[async_trait]
pub trait TranslateEngine: Send + Sync {
    fn kind(&self) -> TranslationEngineKind;

    async fn translate(&self, req: &TranslationRequest) -> Result<TranslationResult, CoreError>;
}

/// Pure-Rust language detection helper (Unicode script fast-path + `whatlang`).
pub fn detect_language(text: &str) -> Option<&'static str> {
    let mut han = 0usize;
    let mut kana = 0usize;
    let mut hangul = 0usize;
    let mut cyrillic = 0usize;

    for ch in text.chars() {
        let cp = ch as u32;
        match cp {
            0x3040..=0x30FF | 0x31F0..=0x31FF => kana += 1,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF => han += 1,
            0xAC00..=0xD7AF | 0x1100..=0x11FF => hangul += 1,
            0x0400..=0x04FF => cyrillic += 1,
            _ => {}
        }
    }

    if kana > 0 && kana * 10 >= han {
        return Some("ja");
    }
    if hangul > 0 && hangul >= han {
        return Some("ko");
    }
    if han > 0 {
        return Some("zh-CN");
    }
    if cyrillic > 0 {
        return Some("ru");
    }

    whatlang::detect_lang(text).map(|lang| match lang {
        whatlang::Lang::Eng => "en",
        whatlang::Lang::Deu => "de",
        whatlang::Lang::Fra => "fr",
        whatlang::Lang::Spa => "es",
        whatlang::Lang::Por => "pt-BR",
        whatlang::Lang::Rus => "ru",
        whatlang::Lang::Jpn => "ja",
        whatlang::Lang::Kor => "ko",
        whatlang::Lang::Cmn => "zh-CN",
        _ => "en",
    })
}

/// Translator coordinator holding recent in-memory history and dispatching to engines.
#[derive(Debug, Default)]
pub struct TranslatorService {
    history: Vec<TranslationResult>,
}

impl TranslatorService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn history(&self) -> &[TranslationResult] {
        &self.history
    }

    pub async fn translate(&mut self, req: &TranslationRequest) -> Result<TranslationResult, CoreError> {
        let _ = req;
        Err(CoreError::Unsupported {
            operation: "translator_engine_not_configured".into(),
        })
    }
}
