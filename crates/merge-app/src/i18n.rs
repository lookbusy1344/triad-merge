//! The windows' text in each language (spec §6.5). Each language has a Project Fluent
//! catalogue, `locales/<tag>.ftl`, built into the binary. [`crate::strings`] is the only
//! caller: it names a message and its arguments, and this module formats it in the language
//! the run chose. A message missing from a catalogue, or one that fails to format, falls back
//! to English (`DESIGN.md` §E3.6).

use std::borrow::Cow;
use std::sync::OnceLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use gpui_kit::SharedString;
use merge_config::settings::UiLanguage;
use unic_langid::{LanguageIdentifier, langid};

/// A language with a catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Locale {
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
    pub(crate) const ALL: [Self; 14] = [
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

    /// The catalogue's text.
    const fn source(self) -> &'static str {
        match self {
            Self::En => include_str!("../locales/en.ftl"),
            Self::Es => include_str!("../locales/es.ftl"),
            Self::ZhCn => include_str!("../locales/zh-CN.ftl"),
            Self::ZhTw => include_str!("../locales/zh-TW.ftl"),
            Self::Ja => include_str!("../locales/ja.ftl"),
            Self::De => include_str!("../locales/de.ftl"),
            Self::Fr => include_str!("../locales/fr.ftl"),
            Self::PtBr => include_str!("../locales/pt-BR.ftl"),
            Self::Ru => include_str!("../locales/ru.ftl"),
            Self::Nl => include_str!("../locales/nl.ftl"),
            Self::Ko => include_str!("../locales/ko.ftl"),
            Self::Pl => include_str!("../locales/pl.ftl"),
            Self::Sv => include_str!("../locales/sv.ftl"),
            Self::Uk => include_str!("../locales/uk.ftl"),
        }
    }

    /// The language whose plural rules the catalogue follows.
    fn id(self) -> LanguageIdentifier {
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
    const fn tag(self) -> &'static str {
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

    /// The language tagged `tag` exactly, as gpui-component asks for it.
    fn of_tag(tag: &str) -> Option<Self> {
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
    pub(crate) fn choose(setting: UiLanguage, system: Option<&str>) -> Self {
        Self::of_setting(setting).or_else(|| system.and_then(Self::of_system)).unwrap_or(Self::En)
    }

    /// Its catalogue, parsed on first use.
    fn bundle(self) -> &'static Bundle {
        static BUNDLES: [OnceLock<Bundle>; Locale::ALL.len()] =
            [const { OnceLock::new() }; Locale::ALL.len()];
        BUNDLES[self as usize].get_or_init(|| bundle(self))
    }
}

type Bundle = FluentBundle<FluentResource>;

/// The catalogue of `locale`. A syntax error drops only the entry it is in, so the rest of
/// the catalogue still serves; `tests` keep every catalogue free of them.
fn bundle(locale: Locale) -> Bundle {
    let resource =
        FluentResource::try_new(locale.source().to_owned()).unwrap_or_else(|(resource, errors)| {
            tracing::error!(
                ?locale,
                ?errors,
                "the catalogue has syntax errors; its other messages serve"
            );
            resource
        });
    let mut bundle = FluentBundle::new_concurrent(vec![locale.id()]);
    // No right-to-left language yet: isolation marks would only show as stray characters.
    bundle.set_use_isolating(false);
    if let Err(errors) = bundle.add_resource(resource) {
        tracing::error!(
            ?locale,
            ?errors,
            "the catalogue repeats messages; the first of each serves"
        );
    }
    bundle
}

/// The language of this run's windows. English until [`set_locale`].
static LOCALE: OnceLock<Locale> = OnceLock::new();

/// Fix the language of this run's windows. A run sets it once, before its first window;
/// a second call keeps the first language.
pub(crate) fn set_locale(locale: Locale) {
    if LOCALE.set(locale).is_ok() {
        gpui_kit::component::_rust_i18n_extend(&ComponentText, COMPONENT_NAMESPACE);
        gpui_kit::component::set_locale(locale.tag());
    } else if current() != locale {
        tracing::warn!(?locale, kept = ?current(), "the language is already set; it stays");
    }
}

/// The language of this run's windows.
pub(crate) fn current() -> Locale {
    LOCALE.get().copied().unwrap_or(Locale::En)
}

/// The namespace triad's text takes in gpui-component's catalogue: it asks for
/// `triad.Input.Replace` where its own text says `Input.Replace`.
const COMPONENT_NAMESPACE: &str = "triad";

/// The windows' catalogues, lent to gpui-component for the text of its that the windows show
/// (`strings::component_message`). gpui-component asks here first, then falls back to its own
/// catalogue, which holds English for every key.
struct ComponentText;

impl ComponentText {
    fn key(key: &str) -> Option<&str> {
        key.strip_prefix(COMPONENT_NAMESPACE)?.strip_prefix('.')
    }
}

impl rust_i18n::Backend for ComponentText {
    fn available_locales(&self) -> Vec<Cow<'_, str>> {
        Locale::ALL.map(|locale| Cow::Borrowed(locale.tag())).into()
    }

    fn translate(&self, locale: &str, key: &str) -> Option<Cow<'_, str>> {
        let id = crate::strings::component_message(Self::key(key)?)?;
        Some(format_in(Locale::of_tag(locale)?, id, &[]))
    }

    fn messages_for_locale(&self, locale: &str) -> Option<Vec<(Cow<'_, str>, Cow<'_, str>)>> {
        let locale = Locale::of_tag(locale)?;
        let message = |key: &'static str| {
            let id = crate::strings::component_message(key)?;
            let text = format_in(locale, id, &[]);
            Some((Cow::Owned(format!("{COMPONENT_NAMESPACE}.{key}")), text))
        };
        crate::strings::COMPONENT_KEYS.into_iter().map(message).collect()
    }
}

/// A value a message places in its text.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Arg<'a> {
    Text(&'a str),
    /// A count, which also selects the plural form.
    Count(usize),
}

impl<'a> From<&'a str> for Arg<'a> {
    fn from(text: &'a str) -> Self {
        Self::Text(text)
    }
}

impl<'a> From<&'a String> for Arg<'a> {
    fn from(text: &'a String) -> Self {
        Self::Text(text)
    }
}

impl<'a> From<&'a SharedString> for Arg<'a> {
    fn from(text: &'a SharedString) -> Self {
        Self::Text(text)
    }
}

impl From<usize> for Arg<'_> {
    fn from(count: usize) -> Self {
        Self::Count(count)
    }
}

/// Message `id` without arguments in this run's language.
pub(crate) fn text(id: &str) -> SharedString {
    shared(format_in(current(), id, &[]))
}

/// `text` as a [`SharedString`], without a copy when it borrows from a catalogue.
pub(crate) fn shared(text: Cow<'static, str>) -> SharedString {
    match text {
        Cow::Borrowed(text) => SharedString::new_static(text),
        Cow::Owned(text) => text.into(),
    }
}

/// Message `id` with `args` in this run's language.
pub(crate) fn format(id: &str, args: &[(&str, Arg<'_>)]) -> String {
    format_in(current(), id, args).into_owned()
}

/// Message `id` with `args` in `locale`, else in English, else the id itself.
pub(crate) fn format_in(locale: Locale, id: &str, args: &[(&str, Arg<'_>)]) -> Cow<'static, str> {
    try_format(locale, id, args)
        .or_else(|| {
            tracing::warn!(?locale, id, "no such message, or it failed to format; English serves");
            try_format(Locale::En, id, args)
        })
        .unwrap_or_else(|| {
            tracing::error!(id, "no English message; its id serves");
            Cow::Owned(id.to_owned())
        })
}

/// Message `id` in `locale`, when the catalogue has it and it formats without error.
fn try_format(locale: Locale, id: &str, args: &[(&str, Arg<'_>)]) -> Option<Cow<'static, str>> {
    let bundle = locale.bundle();
    let pattern = bundle.get_message(id)?.value()?;
    let args = (!args.is_empty()).then(|| {
        args.iter()
            .map(|&(name, arg)| {
                let value = match arg {
                    // A path, a label or a commit description: its hidden characters show
                    // as escapes (spec §5). The catalogues hold none of their own.
                    Arg::Text(text) => FluentValue::String(merge_core::unusual::escaped(text)),
                    Arg::Count(count) => FluentValue::from(count),
                };
                (name, value)
            })
            .collect::<FluentArgs<'_>>()
    });
    let mut errors = Vec::new();
    let text = bundle.format_pattern(pattern, args.as_ref(), &mut errors);
    errors.is_empty().then_some(text)
}

/// Message `id`, with arguments as `name = value` pairs, in this run's language: a
/// [`SharedString`] without arguments, a `String` with them.
macro_rules! t {
    ($id:literal) => {
        $crate::i18n::text($id)
    };
    ($id:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::format($id, &[$((stringify!($name), $crate::i18n::Arg::from($value))),+])
    };
}
pub(crate) use t;

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};

    use super::*;

    #[test]
    fn hidden_characters_in_a_text_argument_show_as_escapes() {
        // A path or a commit description goes into titles, banners and errors this way.
        let path = Arg::Text("a\u{202E}b\u{00A0}c");
        assert_eq!(
            format_in(Locale::En, "history-title", &[("path", path)]),
            r"History of “a\u202eb\u00a0c”"
        );
        assert_eq!(
            format_in(Locale::En, "history-title", &[("path", Arg::Text("src/a.rs"))]),
            "History of “src/a.rs”"
        );
    }

    #[test]
    fn gpui_component_reads_the_windows_text_for_the_keys_triad_lends() {
        use rust_i18n::Backend as _;
        assert_eq!(
            ComponentText.translate("pl", "triad.Input.Replace All").as_deref(),
            Some("Zamień wszystko")
        );
        assert_eq!(ComponentText.translate("ko", "triad.Input.Paste").as_deref(), Some("붙여넣기"));
        assert_eq!(ComponentText.translate("en", "triad.Input.Clear").as_deref(), Some("Clear"));
    }

    #[test]
    fn gpui_component_keeps_its_own_text_for_other_keys_languages_and_namespaces() {
        use rust_i18n::Backend as _;
        assert_eq!(ComponentText.translate("pl", "triad.Input.Show Password"), None);
        assert_eq!(ComponentText.translate("it", "triad.Input.Replace"), None);
        assert_eq!(ComponentText.translate("zh", "triad.Input.Replace"), None);
        assert_eq!(ComponentText.translate("pl", "Input.Replace"), None);
        assert_eq!(ComponentText.translate("pl", "triadInput.Replace"), None);
    }

    #[test]
    fn gpui_component_sees_every_key_triad_lends_in_every_language() {
        use rust_i18n::Backend as _;
        for locale in Locale::ALL {
            let messages = ComponentText.messages_for_locale(locale.tag()).expect("the language");
            let keys: Vec<_> = messages.iter().map(|(key, _)| key.as_ref()).collect();
            assert_eq!(keys.len(), crate::strings::COMPONENT_KEYS.len(), "{locale:?}");
            assert!(keys.contains(&"triad.Input.Replace"), "{locale:?}: {keys:?}");
        }
        assert_eq!(ComponentText.available_locales().len(), Locale::ALL.len());
    }

    /// The macOS bundle names each catalogue's language, so the system's own controls follow
    /// it. Apple names Chinese by script.
    #[test]
    fn the_macos_bundle_lists_every_language() {
        const SCRIPT: &str = include_str!("../../../script/macos-app");
        let start = SCRIPT.find("<key>CFBundleLocalizations</key>").expect("the key");
        let array = &SCRIPT[start..start + SCRIPT[start..].find("</array>").expect("its end")];
        let listed: BTreeSet<&str> = array
            .split("<string>")
            .skip(1)
            .map(|item| &item[..item.find("</string>").expect("a closed string")])
            .collect();
        let expected: BTreeSet<String> = Locale::ALL
            .map(|locale| match locale {
                Locale::ZhCn => "zh-Hans".to_owned(),
                Locale::ZhTw => "zh-Hant".to_owned(),
                other => other.id().to_string(),
            })
            .into_iter()
            .collect();
        assert_eq!(listed, expected.iter().map(String::as_str).collect());
    }

    /// Each message's variables, by id.
    fn messages(locale: Locale) -> BTreeMap<String, BTreeSet<String>> {
        let resource = FluentResource::try_new(locale.source().to_owned())
            .unwrap_or_else(|(_, errors)| panic!("{locale:?} has syntax errors: {errors:?}"));
        resource
            .entries()
            .filter_map(|entry| match entry {
                Entry::Message(message) => Some((
                    message.id.name.to_owned(),
                    message.value.as_ref().map_or_default(variables),
                )),
                _ => None,
            })
            .collect()
    }

    fn variables(pattern: &Pattern<&str>) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for element in &pattern.elements {
            if let PatternElement::Placeable { expression } = element {
                expression_variables(expression, &mut found);
            }
        }
        found
    }

    fn expression_variables(expression: &Expression<&str>, found: &mut BTreeSet<String>) {
        match expression {
            Expression::Inline(inline) => inline_variables(inline, found),
            Expression::Select { selector, variants } => {
                inline_variables(selector, found);
                for variant in variants {
                    found.extend(variables(&variant.value));
                }
            }
        }
    }

    fn inline_variables(inline: &InlineExpression<&str>, found: &mut BTreeSet<String>) {
        match inline {
            InlineExpression::VariableReference { id } => {
                found.insert(id.name.to_owned());
            }
            InlineExpression::Placeable { expression } => expression_variables(expression, found),
            _ => {}
        }
    }

    #[test]
    fn every_catalogue_holds_the_english_messages_with_the_same_variables() {
        let english = messages(Locale::En);
        assert!(english.len() > 200, "the English catalogue parsed whole: {}", english.len());
        for locale in Locale::ALL {
            assert_eq!(messages(locale), english, "{locale:?}");
        }
    }

    #[test]
    fn every_catalogue_parses_into_a_bundle_without_repeats() {
        for locale in Locale::ALL {
            let resource = FluentResource::try_new(locale.source().to_owned()).expect("parses");
            let mut bundle = FluentBundle::new_concurrent(vec![locale.id()]);
            assert_eq!(bundle.add_resource(resource).err(), None, "{locale:?}");
        }
    }

    /// Every message formats in every language, given a text for each variable and the
    /// counts that pick each plural form somewhere: 0, 1, 2, 5, 21 and 22.
    #[test]
    fn every_message_formats_in_every_language_for_every_plural_form() {
        for locale in Locale::ALL {
            for (id, names) in messages(locale) {
                for count in [0, 1, 2, 5, 21, 22] {
                    let args: Vec<(&str, Arg<'_>)> = names
                        .iter()
                        .map(|name| {
                            let arg = match name.as_str() {
                                "count" | "number" | "region" | "regions" | "line" | "last"
                                | "kept" | "sides" | "unresolved" | "actual" | "mib" => {
                                    Arg::Count(count)
                                }
                                _ => Arg::Text("x"),
                            };
                            (name.as_str(), arg)
                        })
                        .collect();
                    let formatted = try_format(locale, &id, &args);
                    assert!(
                        formatted.as_deref().is_some_and(|text| !text.trim().is_empty()),
                        "{locale:?} {id} with {count}: {formatted:?}"
                    );
                }
            }
        }
    }

    /// A message that ends in a shared term reads as one sentence, as spec §7.5 quotes it.
    #[test]
    fn a_shared_ending_reads_as_part_of_its_message() {
        let path = [("path", Arg::Text("a.txt"))];
        assert_eq!(
            format_in(Locale::En, "err-file-changed", &path),
            "a.txt changed on disk since triad read it; nothing is written"
        );
        assert_eq!(
            format_in(Locale::En, "err-stale-workspace", &path),
            "the working copy at a.txt is stale; run jj workspace update-stale and try again"
        );
        assert_eq!(
            format_in(Locale::En, "err-changed-since-split", &[]),
            "the repository changed since the split, which is not undone; see jj op log"
        );
        assert_eq!(
            format_in(Locale::En, "err-git-in-jj", &path),
            "a.txt is a jj repository, where triad merges with jj's semantics only; resolve with `jj resolve`"
        );
        assert_eq!(
            format_in(Locale::Uk, "err-changed-since-split", &[]),
            "репозиторій змінився після розділення, тому його не скасовано; див. jj op log"
        );
    }

    #[test]
    fn status_bar_counts_agree_with_a_count_of_one() {
        let count = |locale, id, count: usize| format_in(locale, id, &[("count", count.into())]);
        assert_eq!(count(Locale::Es, "word-merged", 1), "1 fusionado por palabra");
        assert_eq!(count(Locale::Es, "word-merged", 2), "2 fusionados por palabra");
        assert_eq!(count(Locale::Sv, "word-merged", 1), "1 sammanslagen ord för ord");
        assert_eq!(count(Locale::Sv, "word-merged", 2), "2 sammanslagna ord för ord");
        assert_eq!(count(Locale::Sv, "unresolved", 1), "1 olöst");
        assert_eq!(count(Locale::Sv, "unresolved", 0), "0 olösta");
    }

    #[test]
    fn a_count_picks_the_plural_form_of_its_language() {
        let lines =
            |locale, count: usize| format_in(locale, "lines-deleted", &[("count", count.into())]);
        assert_eq!(lines(Locale::En, 1), "1 line deleted");
        assert_eq!(lines(Locale::En, 2), "2 lines deleted");
        assert_eq!(lines(Locale::En, 0), "0 lines deleted");
        // Ukrainian has three forms: one (1, 21), few (2–4, 22) and many (0, 5–20).
        assert_eq!(lines(Locale::Uk, 1), "Видалено 1 рядок");
        assert_eq!(lines(Locale::Uk, 21), "Видалено 21 рядок");
        assert_eq!(lines(Locale::Uk, 22), "Видалено 22 рядки");
        assert_eq!(lines(Locale::Uk, 11), "Видалено 11 рядків");
        // Japanese has one form for every count.
        assert_eq!(lines(Locale::Ja, 1), "1 行削除");
        assert_eq!(lines(Locale::Ja, 7), "7 行削除");
        // French counts 0 as one.
        assert_eq!(lines(Locale::Fr, 0), "0 ligne supprimée");
        assert_eq!(lines(Locale::Fr, 2), "2 lignes supprimées");
        assert_eq!(lines(Locale::Nl, 1), "1 regel verwijderd");
        assert_eq!(lines(Locale::Nl, 0), "0 regels verwijderd");
        // Polish: one (1 only), few (2–4, 22–24 but not 12–14), many (0, 5–21).
        assert_eq!(lines(Locale::Pl, 1), "Usunięto 1 wiersz");
        assert_eq!(lines(Locale::Pl, 3), "Usunięto 3 wiersze");
        assert_eq!(lines(Locale::Pl, 12), "Usunięto 12 wierszy");
        assert_eq!(lines(Locale::Pl, 21), "Usunięto 21 wierszy");
        assert_eq!(lines(Locale::Pl, 22), "Usunięto 22 wiersze");
        // Korean has one form; Swedish two.
        assert_eq!(lines(Locale::Ko, 1), "1줄 삭제됨");
        assert_eq!(lines(Locale::Ko, 5), "5줄 삭제됨");
        assert_eq!(lines(Locale::Sv, 1), "1 rad borttagen");
        assert_eq!(lines(Locale::Sv, 0), "0 rader borttagna");
        assert_eq!(lines(Locale::ZhTw, 2), "已刪除 2 行");
        // Russian has the same three forms as Ukrainian.
        assert_eq!(lines(Locale::Ru, 1), "Удалена 1 строка");
        assert_eq!(lines(Locale::Ru, 21), "Удалена 21 строка");
        assert_eq!(lines(Locale::Ru, 3), "Удалено 3 строки");
        assert_eq!(lines(Locale::Ru, 22), "Удалено 22 строки");
        assert_eq!(lines(Locale::Ru, 5), "Удалено 5 строк");
        assert_eq!(lines(Locale::Ru, 11), "Удалено 11 строк");
    }

    #[test]
    fn an_exact_count_wins_over_its_plural_form() {
        let saved =
            |locale, count: usize| format_in(locale, "copy-saved", &[("count", count.into())]);
        assert_eq!(saved(Locale::En, 0), "Copy saved, resolved");
        assert_eq!(saved(Locale::En, 1), "Copy saved with 1 conflict");
        assert_eq!(saved(Locale::Fr, 0), "Copie enregistrée, résolue");
        assert_eq!(saved(Locale::Fr, 1), "Copie enregistrée avec 1 conflit");
    }

    #[test]
    fn a_message_places_text_without_isolation_marks() {
        assert_eq!(
            format_in(Locale::De, "history-title", &[("path", "src/a.rs".into())]),
            "Verlauf von „src/a.rs“"
        );
        assert_eq!(
            format_in(Locale::ZhCn, "history-title", &[("path", "src/a.rs".into())]),
            "“src/a.rs”的历史"
        );
    }

    #[test]
    fn korean_picks_the_particle_that_follows_the_vcs_name() {
        // 과 follows a final consonant (git), 와 a final vowel (jj).
        let unlike = |vcs| format_in(Locale::Ko, "diverge-case", &[("vcs", Arg::Text(vcs))]);
        assert_eq!(unlike("git"), "대소문자 무시, git과 다름");
        assert_eq!(unlike("jj"), "대소문자 무시, jj와 다름");
        let split = |vcs| format_in(Locale::Ko, "diverge-deep", &[("vcs", Arg::Text(vcs))]);
        assert_eq!(split("git"), "충돌 내부 분할, git과 다름");
        assert_eq!(split("jj"), "충돌 내부 분할, jj와 다름");
    }

    #[test]
    fn a_message_without_arguments_borrows_from_its_catalogue() {
        assert!(matches!(format_in(Locale::Ja, "close", &[]), Cow::Borrowed("閉じる")));
        assert!(matches!(format_in(Locale::Es, "menu-save", &[]), Cow::Borrowed("Guardar")));
    }

    #[test]
    fn a_missing_argument_falls_back_to_english_then_to_the_id() {
        // Without its path, the German message fails to format, and so does the English.
        assert_eq!(format_in(Locale::De, "history-title", &[]), "history-title");
        assert_eq!(format_in(Locale::Fr, "no-such-message", &[]), "no-such-message");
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

    #[test]
    fn the_tests_run_in_english() {
        assert_eq!(current(), Locale::En);
        assert_eq!(t!("close"), "Close");
        assert_eq!(t!("count-files", count = 3_usize), "3 files");
    }
}
