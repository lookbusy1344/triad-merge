//! The Windows programs hold the app icon, which Explorer and the taskbar show (spec §3).

use std::fs;
use std::ops::Range;
use std::path::Path;

const PROGRAMS: [&str; 2] =
    [env!("CARGO_BIN_EXE_triad-merge"), env!("CARGO_BIN_EXE_triad-merge-gui")];

/// The parts of the ICO format that give the place of each image.
const COUNT: Range<usize> = 4..6;
const ENTRIES_START: usize = 6;
const ENTRY_LEN: usize = 16;
const IMAGE_LEN: Range<usize> = 8..12;
const IMAGE_START: Range<usize> = 12..16;

fn number(bytes: &[u8]) -> usize {
    bytes.iter().rev().fold(0, |value, byte| value << 8 | usize::from(*byte))
}

/// The bytes of each image in the ICO file `icon`.
fn images(icon: &[u8]) -> Vec<&[u8]> {
    icon[ENTRIES_START..]
        .as_chunks::<ENTRY_LEN>()
        .0
        .iter()
        .take(number(&icon[COUNT]))
        .map(|entry| {
            let start = number(&entry[IMAGE_START]);
            &icon[start..start + number(&entry[IMAGE_LEN])]
        })
        .collect()
}

#[test]
#[cfg_attr(not(windows), ignore = "only a Windows program holds its icon")]
fn each_program_holds_every_size_of_the_app_icon() {
    let icon = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../images/triad.ico"))
        .expect("the icon reads");
    let images = images(&icon);
    assert_eq!(images.len(), 7);
    for program in PROGRAMS {
        let bytes = fs::read(program).expect("the program reads");
        let held =
            images.iter().filter(|image| memchr::memmem::find(&bytes, image).is_some()).count();
        assert_eq!(held, images.len(), "{program}");
    }
}
