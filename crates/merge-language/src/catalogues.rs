//! The catalogues of one application, and the format of a message.

use std::borrow::Cow;
use std::sync::OnceLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};

use crate::Locale;

type Bundle = FluentBundle<FluentResource>;

/// One Project Fluent catalogue for each [`Locale`]. Keep it in a `static`: a message without
/// arguments borrows its text from here.
pub struct Catalogues {
    source: fn(Locale) -> &'static str,
    bundles: [OnceLock<Bundle>; Locale::ALL.len()],
}

impl Catalogues {
    /// The catalogues whose text `source` gives. Each is parsed on first use.
    #[must_use]
    pub const fn new(source: fn(Locale) -> &'static str) -> Self {
        Self { source, bundles: [const { OnceLock::new() }; Locale::ALL.len()] }
    }

    /// The text of the catalogue of `locale`.
    #[cfg(feature = "testing")]
    pub(crate) fn source(&self, locale: Locale) -> &'static str {
        (self.source)(locale)
    }

    fn bundle(&self, locale: Locale) -> &Bundle {
        self.bundles[locale as usize].get_or_init(|| bundle(locale, (self.source)(locale)))
    }

    /// Message `id` with `args` in `locale`, else in English, else the id itself.
    pub fn format_in(
        &'static self,
        locale: Locale,
        id: &str,
        args: &[(&str, Arg<'_>)],
    ) -> Cow<'static, str> {
        self.try_format(locale, id, args)
            .or_else(|| {
                tracing::warn!(
                    ?locale,
                    id,
                    "no such message, or it failed to format; English serves"
                );
                self.try_format(Locale::En, id, args)
            })
            .unwrap_or_else(|| {
                tracing::error!(id, "no English message; its id serves");
                Cow::Owned(id.to_owned())
            })
    }

    /// Message `id` in `locale`, when the catalogue has it and it formats without error.
    pub(crate) fn try_format(
        &'static self,
        locale: Locale,
        id: &str,
        args: &[(&str, Arg<'_>)],
    ) -> Option<Cow<'static, str>> {
        let bundle = self.bundle(locale);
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
}

/// The catalogue of `locale`. A syntax error drops only the entry that has it.
fn bundle(locale: Locale, source: &str) -> Bundle {
    let resource =
        FluentResource::try_new(source.to_owned()).unwrap_or_else(|(resource, errors)| {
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

/// A value that a message puts in its text.
#[derive(Debug, Clone, Copy)]
pub enum Arg<'a> {
    /// A text. Its hidden characters show as escapes.
    Text(&'a str),
    /// A count, which also selects the plural form.
    Count(usize),
}

impl<'a, T: AsRef<str> + ?Sized> From<&'a T> for Arg<'a> {
    fn from(text: &'a T) -> Self {
        Self::Text(text.as_ref())
    }
}

impl From<usize> for Arg<'_> {
    fn from(count: usize) -> Self {
        Self::Count(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static CATALOGUES: Catalogues = Catalogues::new(|locale| match locale {
        Locale::En => {
            "close = Close\nopen = Open\ntitle = History of “{ $path }”\n\
             files = { $count ->\n    [one] { $count } file\n   *[other] { $count } files\n }\n"
        }
        Locale::Pl => {
            "close = Zamknij\ntitle = Historia { $file }\n\
             files = { $count ->\n    [one] { $count } plik\n    [few] { $count } pliki\n   \
             *[many] { $count } plików\n }\n"
        }
        Locale::De => "close = Schließen\n= broken\nopen = Öffnen\n",
        _ => "",
    });

    fn text(locale: Locale, id: &str) -> Cow<'static, str> {
        CATALOGUES.format_in(locale, id, &[])
    }

    #[test]
    fn a_message_without_arguments_borrows_from_its_catalogue() {
        assert!(matches!(text(Locale::Pl, "close"), Cow::Borrowed("Zamknij")));
    }

    #[test]
    fn a_message_that_a_catalogue_does_not_have_shows_in_english() {
        assert_eq!(text(Locale::Pl, "open"), "Open");
        assert_eq!(text(Locale::Ja, "close"), "Close");
    }

    #[test]
    fn a_message_that_cannot_format_shows_in_english() {
        // The Polish message names a variable that the caller does not give.
        let title = CATALOGUES.format_in(Locale::Pl, "title", &[("path", "a.rs".into())]);
        assert_eq!(title, "History of “a.rs”");
    }

    #[test]
    fn a_message_that_english_cannot_give_shows_its_id() {
        assert_eq!(text(Locale::Pl, "no-such-message"), "no-such-message");
        assert_eq!(text(Locale::En, "title"), "title");
    }

    #[test]
    fn a_syntax_error_drops_only_its_own_entry() {
        assert_eq!(text(Locale::De, "close"), "Schließen");
        assert_eq!(text(Locale::De, "open"), "Öffnen");
    }

    #[test]
    fn a_count_picks_the_plural_form_of_the_language() {
        let files = |locale, count: usize| {
            CATALOGUES.format_in(locale, "files", &[("count", count.into())])
        };
        assert_eq!(files(Locale::En, 1), "1 file");
        assert_eq!(files(Locale::En, 21), "21 files");
        assert_eq!(files(Locale::Pl, 1), "1 plik");
        assert_eq!(files(Locale::Pl, 22), "22 pliki");
        assert_eq!(files(Locale::Pl, 12), "12 plików");
    }

    #[test]
    fn hidden_characters_in_a_text_show_as_escapes_without_isolation_marks() {
        let title = CATALOGUES.format_in(Locale::En, "title", &[("path", "a\u{202E}b".into())]);
        assert_eq!(title, r"History of “a\u202eb”");
    }
}
