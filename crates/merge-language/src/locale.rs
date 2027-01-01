//! The languages of the windows, and the one that this process uses.

use std::sync::OnceLock;

use merge_config::settings::UiLanguage;
use unic_langid::{LanguageIdentifier, langid};

/// A language with a catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    Es,
    ZhCn,
    ZhTw,
    Ja,
    De,
    Fr,
    PtBr,
    Ru,
    Nl,
    Ko,
    Pl,
    Sv,
    Uk,
}

impl Locale {
    pub const ALL: [Self; 14] = [
        Self::En,
        Self::Es,
        Self::ZhCn,
        Self::ZhTw,
        Self::Ja,
        Self::De,
        Self::Fr,
        Self::PtBr,
        Self::Ru,
        Self::Nl,
        Self::Ko,
        Self::Pl,
        Self::Sv,
        Self::Uk,
    ];

    /// The language whose plural rules the catalogue follows.
    pub(crate) fn id(self) -> LanguageIdentifier {
        match self {
            Self::En => langid!("en"),
            Self::Es => langid!("es"),
            Self::ZhCn => langid!("zh-CN"),
            Self::ZhTw => langid!("zh-TW"),
            Self::Ja => langid!("ja"),
            Self::De => langid!("de"),
            Self::Fr => langid!("fr"),
            Self::PtBr => langid!("pt-BR"),
            Self::Ru => langid!("ru"),
            Self::Nl => langid!("nl"),
            Self::Ko => langid!("ko"),
            Self::Pl => langid!("pl"),
            Self::Sv => langid!("sv"),
            Self::Uk => langid!("uk"),
        }
    }

    /// The language's BCP 47 tag, as its catalogue's file is named.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::Ja => "ja",
            Self::De => "de",
            Self::Fr => "fr",
            Self::PtBr => "pt-BR",
            Self::Ru => "ru",
            Self::Nl => "nl",
            Self::Ko => "ko",
            Self::Pl => "pl",
            Self::Sv => "sv",
            Self::Uk => "uk",
        }
    }

    /// The language with exactly this `tag`.
    #[must_use]
    pub fn of_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|locale| locale.tag() == tag)
    }

    /// The language a setting holds; `auto` holds none.
    const fn of_setting(setting: UiLanguage) -> Option<Self> {
        match setting {
            UiLanguage::Auto => None,
            UiLanguage::En => Some(Self::En),
            UiLanguage::Es => Some(Self::Es),
            UiLanguage::ZhCn => Some(Self::ZhCn),
            UiLanguage::ZhTw => Some(Self::ZhTw),
            UiLanguage::Ja => Some(Self::Ja),
            UiLanguage::De => Some(Self::De),
            UiLanguage::Fr => Some(Self::Fr),
            UiLanguage::PtBr => Some(Self::PtBr),
            UiLanguage::Ru => Some(Self::Ru),
            UiLanguage::Nl => Some(Self::Nl),
            UiLanguage::Ko => Some(Self::Ko),
            UiLanguage::Pl => Some(Self::Pl),
            UiLanguage::Sv => Some(Self::Sv),
            UiLanguage::Uk => Some(Self::Uk),
        }
    }

    /// The catalogue for a system locale such as `pt-BR`, `de_DE.UTF-8` or `zh-Hant-TW`,
    /// matched by its language subtag: every Portuguese locale reads the Brazilian catalogue.
    /// Chinese takes its script, else its region: Hant, or Taiwan, Hong Kong or Macau
    /// without a script, reads the traditional catalogue; the rest the simplified. None for a
    /// language without one.
    fn of_system(locale: &str) -> Option<Self> {
        let tag = locale.split(['.', '@']).next()?.to_ascii_lowercase();
        let mut subtags = tag.split(['-', '_']);
        let language = subtags.next()?;
        match language {
            "en" => Some(Self::En),
            "es" => Some(Self::Es),
            "zh" => Some(Self::chinese(subtags)),
            "ja" => Some(Self::Ja),
            "de" => Some(Self::De),
            "fr" => Some(Self::Fr),
            "pt" => Some(Self::PtBr),
            "ru" => Some(Self::Ru),
            "nl" => Some(Self::Nl),
            "ko" => Some(Self::Ko),
            "pl" => Some(Self::Pl),
            "sv" => Some(Self::Sv),
            "uk" => Some(Self::Uk),
            _ => None,
        }
    }

    /// The Chinese catalogue for a locale's lowercase subtags after `zh`.
    fn chinese<'a>(subtags: impl Iterator<Item = &'a str>) -> Self {
        let mut traditional_region = false;
        for subtag in subtags {
            match subtag {
                "hant" => return Self::ZhTw,
                "hans" => return Self::ZhCn,
                "tw" | "hk" | "mo" => traditional_region = true,
                _ => {}
            }
        }
        if traditional_region { Self::ZhTw } else { Self::ZhCn }
    }

    /// The language `setting` names; under `auto`, the system's `locale`, else English.
    #[must_use]
    pub fn choose(setting: UiLanguage, system: Option<&str>) -> Self {
        Self::of_setting(setting).or_else(|| system.and_then(Self::of_system)).unwrap_or(Self::En)
    }
}

/// The language of this process. English until [`fix`].
static LOCALE: OnceLock<Locale> = OnceLock::new();

/// Fix the language of this process. Call it one time, before the first window. A later call
/// keeps the first language.
pub fn fix(locale: Locale) {
    if LOCALE.set(locale).is_err() && current() != locale {
        tracing::warn!(?locale, kept = ?current(), "the language is already set; it stays");
    }
}

/// The language of this process.
#[must_use]
pub fn current() -> Locale {
    LOCALE.get().copied().unwrap_or(Locale::En)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_language_stays() {
        assert_eq!(current(), Locale::En);
        fix(Locale::Ja);
        fix(Locale::De);
        assert_eq!(current(), Locale::Ja);
    }

    #[test]
    fn a_setting_names_its_language_and_auto_follows_the_system() {
        assert_eq!(Locale::choose(UiLanguage::Ja, Some("de-DE")), Locale::Ja);
        assert_eq!(Locale::choose(UiLanguage::En, Some("fr")), Locale::En);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("de-DE")), Locale::De);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("pt_PT.UTF-8")), Locale::PtBr);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("zh-Hant-TW")), Locale::ZhTw);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("zh_TW.UTF-8")), Locale::ZhTw);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("zh-HK")), Locale::ZhTw);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("zh-Hant")), Locale::ZhTw);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("zh-Hans-HK")), Locale::ZhCn);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("zh-SG")), Locale::ZhCn);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("zh")), Locale::ZhCn);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("ZH-cn")), Locale::ZhCn);
        assert_eq!(Locale::choose(UiLanguage::ZhTw, Some("zh-CN")), Locale::ZhTw);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("ko-KR")), Locale::Ko);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("pl_PL.UTF-8")), Locale::Pl);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("sv-FI")), Locale::Sv);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("uk-UA")), Locale::Uk);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("ru_RU@euro")), Locale::Ru);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("nl-BE")), Locale::Nl);
        assert_eq!(Locale::choose(UiLanguage::Nl, Some("en-GB")), Locale::Nl);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("it-IT")), Locale::En);
        assert_eq!(Locale::choose(UiLanguage::Auto, Some("")), Locale::En);
        assert_eq!(Locale::choose(UiLanguage::Auto, None), Locale::En);
    }
}
