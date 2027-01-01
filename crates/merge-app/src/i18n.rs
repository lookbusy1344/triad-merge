//! The text of the windows in each language (spec §6.5). Each language has a Project Fluent
//! catalogue, `locales/<tag>.ftl`, built into the binary. [`crate::strings`] names a message
//! and its arguments, and `merge_language` formats it in the language of the process
//! (`DESIGN.md` §E3.6).

use std::borrow::Cow;
use std::sync::Once;

use gpui_kit::SharedString;
use merge_language::Catalogues;
pub(crate) use merge_language::{Arg, Locale, current};

static CATALOGUES: Catalogues = Catalogues::new(source);

/// The text of each catalogue.
fn source(locale: Locale) -> &'static str {
    match locale {
        Locale::En => include_str!("../locales/en.ftl"),
        Locale::Es => include_str!("../locales/es.ftl"),
        Locale::ZhCn => include_str!("../locales/zh-CN.ftl"),
        Locale::ZhTw => include_str!("../locales/zh-TW.ftl"),
        Locale::Ja => include_str!("../locales/ja.ftl"),
        Locale::De => include_str!("../locales/de.ftl"),
        Locale::Fr => include_str!("../locales/fr.ftl"),
        Locale::PtBr => include_str!("../locales/pt-BR.ftl"),
        Locale::Ru => include_str!("../locales/ru.ftl"),
        Locale::Nl => include_str!("../locales/nl.ftl"),
        Locale::Ko => include_str!("../locales/ko.ftl"),
        Locale::Pl => include_str!("../locales/pl.ftl"),
        Locale::Sv => include_str!("../locales/sv.ftl"),
        Locale::Uk => include_str!("../locales/uk.ftl"),
    }
}

/// Fix the language of this process, and give the text of triad to gpui-component in it. A
/// host can fix the language first, which then stays.
pub(crate) fn set_locale(locale: Locale) {
    static COMPONENT: Once = Once::new();
    merge_language::fix(locale);
    COMPONENT.call_once(|| {
        gpui_kit::component::_rust_i18n_extend(&ComponentText, COMPONENT_NAMESPACE);
        gpui_kit::component::set_locale(current().tag());
    });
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
    CATALOGUES.format_in(locale, id, args)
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
    use std::collections::BTreeSet;

    use merge_language::testing;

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
                other => other.tag().to_owned(),
            })
            .into_iter()
            .collect();
        assert_eq!(listed, expected.iter().map(String::as_str).collect());
    }

    /// The variables that are a count.
    const COUNTS: [&str; 11] = [
        "count",
        "number",
        "region",
        "regions",
        "line",
        "last",
        "kept",
        "sides",
        "unresolved",
        "actual",
        "mib",
    ];

    #[test]
    fn every_catalogue_holds_the_english_messages_with_the_same_variables() {
        testing::assert_same_messages(&CATALOGUES);
    }

    #[test]
    fn every_catalogue_parses_into_a_bundle_without_repeats() {
        testing::assert_no_repeats(&CATALOGUES);
    }

    #[test]
    fn every_message_formats_in_every_language_for_every_plural_form() {
        testing::assert_all_format(&CATALOGUES, &COUNTS);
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
    fn the_tests_run_in_english() {
        assert_eq!(current(), Locale::En);
        assert_eq!(t!("close"), "Close");
        assert_eq!(t!("count-files", count = 3_usize), "3 files");
    }
}
