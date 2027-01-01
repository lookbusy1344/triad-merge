//! Checks of a full set of catalogues, for the tests of each crate that has one.

#![expect(clippy::panic, reason = "test support")]

use std::collections::{BTreeMap, BTreeSet};

use fluent_bundle::FluentResource;
use fluent_bundle::concurrent::FluentBundle;
use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};

use crate::{Arg, Catalogues, Locale};

/// The counts that pick each plural form of each language.
const COUNTS: [usize; 6] = [0, 1, 2, 5, 21, 22];

/// Each catalogue has the messages of the English one, with the same variables.
///
/// # Panics
/// If a catalogue has a syntax error, or its messages are different.
pub fn assert_same_messages(catalogues: &Catalogues) {
    let english = messages(catalogues, Locale::En);
    assert!(!english.is_empty(), "the English catalogue has no message");
    for locale in Locale::ALL {
        assert_eq!(messages(catalogues, locale), english, "{locale:?}");
    }
}

/// No catalogue has a message two times.
///
/// # Panics
/// If a catalogue has a syntax error, or repeats a message.
pub fn assert_no_repeats(catalogues: &Catalogues) {
    for locale in Locale::ALL {
        let mut bundle = FluentBundle::new_concurrent(vec![locale.id()]);
        let repeated = bundle.add_resource(resource(catalogues, locale)).err();
        assert!(repeated.is_none(), "{locale:?}: {repeated:?}");
    }
}

/// Each message formats in each language, with the counts that pick each plural form.
/// `counts` names the variables that are a count. Each other variable is a text.
///
/// # Panics
/// If a message does not format, or is empty.
pub fn assert_all_format(catalogues: &'static Catalogues, counts: &[&str]) {
    for locale in Locale::ALL {
        for (id, names) in messages(catalogues, locale) {
            for count in COUNTS {
                let args: Vec<(&str, Arg<'_>)> = names
                    .iter()
                    .map(|name| {
                        let is_count = counts.contains(&name.as_str());
                        (name.as_str(), if is_count { Arg::Count(count) } else { Arg::Text("x") })
                    })
                    .collect();
                let formatted = catalogues.try_format(locale, &id, &args);
                assert!(
                    formatted.as_deref().is_some_and(|text| !text.trim().is_empty()),
                    "{locale:?} {id} with {count}: {formatted:?}"
                );
            }
        }
    }
}

fn resource(catalogues: &Catalogues, locale: Locale) -> FluentResource {
    FluentResource::try_new(catalogues.source(locale).to_owned())
        .unwrap_or_else(|(_, errors)| panic!("{locale:?} has syntax errors: {errors:?}"))
}

/// Each message's variables, by id.
fn messages(catalogues: &Catalogues, locale: Locale) -> BTreeMap<String, BTreeSet<String>> {
    resource(catalogues, locale)
        .entries()
        .filter_map(|entry| match entry {
            Entry::Message(message) => {
                Some((message.id.name.to_owned(), message.value.as_ref().map_or_default(variables)))
            }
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
