//! The chip of an ID in a view of the host.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{Fill, Styled as _, TestAppContext, rgb};
use triad_embed::{IdKind, LocalOffset, Options, gpui_kit, id_chip};

/// The background of the chip of each kind after `init` with the settings `text`.
fn fills(cx: &mut TestAppContext, text: &str, mode: ThemeMode) -> [Option<Fill>; 2] {
    let directory = tempfile::tempdir().expect("a directory");
    let file = directory.path().join("config.triad");
    std::fs::write(&file, text).expect("a settings file");
    cx.update(|cx| {
        gpui_kit::init(cx);
        let options = Options {
            settings_file: Some(file),
            host_keys: &[],
            language: None,
            time_offset: LocalOffset::UTC,
            diff_font_size: None,
            journal_dir: None,
            watch_files: false,
            write_queue: None,
            identity: None,
        };
        triad_embed::init(options, cx);
        Theme::change(mode, None, cx);
        [IdKind::Change, IdKind::Commit]
            .map(|kind| id_chip("kxqvmnop", Some(2), kind, cx).style().background.clone())
    })
}

/// No window of triad opens before the host draws the chip.
#[gpui_kit::test]
fn a_chip_has_the_colours_of_the_settings(cx: &mut TestAppContext) {
    let text = "color-change-id = #112233\ncolor-commit-id = light:#445566,dark:#778899\n";
    let expected = [0x11_22_33, 0x77_88_99].map(|hex| Some(rgb(hex).into()));
    assert_eq!(fills(cx, text, ThemeMode::Dark), expected);
}

/// `docs/STYLE.md` § Controls: purple for a change, blue for a commit.
#[gpui_kit::test]
fn a_chip_has_the_default_colours_of_its_kind(cx: &mut TestAppContext) {
    let expected = [0xec_da_fb, 0xd8_e3_fb].map(|hex| Some(rgb(hex).into()));
    assert_eq!(fills(cx, "", ThemeMode::Light), expected);
}
