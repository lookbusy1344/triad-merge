//! Headless tests that each window a command opens first holds the `theme` setting (spec
//! §6.4). The windows list nothing here: no repository holds their directory.

use gpui_kit::TestAppContext;
use gpui_kit::component::ActiveTheme as _;
use merge_app::absorb_window::{self, AbsorbStart};
use merge_app::history_window::{self, HistoryStart};
use merge_app::stack_window::{self, StackStart};
use merge_app::{Opening, WindowSettings, open_dialog};
use merge_config::settings::Theme;
use merge_core::document::MergeOptions;
use merge_session::repository::Discovery;

use crate::common;

const NO_WATCH: bool = false;

/// Open a window under each theme, and check that it holds it. The test platform's system is
/// light, so each of the other two follows dark.
fn holds_its_theme<V: 'static>(
    cx: &mut TestAppContext,
    open: impl Fn(WindowSettings, &mut gpui_kit::App) -> Opening<V>,
) {
    cx.update(common::init);
    for (theme, dark) in
        [(Theme::Dark, true), (Theme::System, false), (Theme::Dark, true), (Theme::Light, false)]
    {
        let settings = WindowSettings { theme, ..WindowSettings::default() };
        let opening = cx.update(|cx| open(settings, cx));
        let _opened = common::opened(cx, opening);
        assert_eq!(cx.read(|cx| cx.theme().is_dark()), dark, "{theme:?}");
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn the_history_window_holds_the_theme_setting(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    holds_its_theme(cx, |settings, cx| {
        let start = HistoryStart {
            cwd: dir.path().to_owned(),
            path: "a.txt".into(),
            limit: None,
            listed: None,
            settings,
            discovery: Discovery::default(),
            watch: NO_WATCH,
        };
        history_window::start(start, crate::common::unrecorded(), cx)
    });
}

#[gpui_kit::test]
fn the_stack_window_holds_the_theme_setting(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    holds_its_theme(cx, |settings, cx| {
        let start = StackStart {
            cwd: dir.path().to_owned(),
            revset: None,
            options: MergeOptions::default(),
            listed: None,
            settings,
            discovery: Discovery::default(),
        };
        stack_window::start(start, crate::common::unrecorded(), cx)
    });
}

#[gpui_kit::test]
fn the_absorb_window_holds_the_theme_setting(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    holds_its_theme(cx, |settings, cx| {
        let start = AbsorbStart {
            json: false,
            notes: Vec::new(),
            cwd: dir.path().to_owned(),
            paths: Vec::new(),
            into: None,
            from: None,
            listed: None,
            handed: None,
            settings,
            discovery: Discovery::default(),
        };
        absorb_window::start(start, |_| {}, crate::common::unrecorded(), cx)
    });
}

#[gpui_kit::test]
fn the_open_dialog_holds_the_theme_setting(cx: &mut TestAppContext) {
    holds_its_theme(cx, |settings, cx| {
        open_dialog::open(settings, Discovery::default(), NO_WATCH, crate::common::unrecorded(), cx)
    });
}
