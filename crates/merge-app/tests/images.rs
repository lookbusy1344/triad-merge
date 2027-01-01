//! Headless tests of the image window (spec §6.1): two versions of an image side by side,
//! as `diff LEFT RIGHT` and the directory window open it.

use std::io::Cursor;

use gpui_kit::{Role, TestAppContext, px};
use merge_app::ExitCode;
use merge_app::decorations::TITLE_BAR_ID;
use merge_app::image_window::{
    self, ImagePair, ImageSide, ImageStart, ImageWindow, MAX_SIDE, heading_id, pane_id, shown_id,
};
use merge_config::settings::{DEFAULT_COLOURS, Theme};

use crate::common::tool_window::{SIDE, UNDER_TITLE_BAR, assert_title};
use crate::common::{bounds, label, press_and_wait as press, role, viewport_width};

/// A `width` × `height` image of one colour, encoded as `format`.
pub fn encoded(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
    let pixels = image::RgbImage::from_pixel(width, height, image::Rgb([200, 40, 40]));
    let mut bytes = Cursor::new(Vec::new());
    pixels.write_to(&mut bytes, format).expect("the image encodes");
    bytes.into_inner()
}

pub fn png(width: u32, height: u32) -> Vec<u8> {
    encoded(width, height, image::ImageFormat::Png)
}

/// The details of an image in its pane heading (spec §6.1).
pub fn details(format: &str, width: u32, height: u32, bytes: &[u8]) -> String {
    format!("{format} · {width} × {height} · {} bytes", bytes.len())
}

pub(crate) fn side(title: &str, bytes: Option<Vec<u8>>) -> ImageSide {
    ImageSide { title: title.to_owned(), bytes }
}

pub(crate) type Started = crate::common::Started<ImageWindow>;

pub(crate) fn open(cx: &mut TestAppContext, left: ImageSide, right: ImageSide) -> Started {
    let pair = ImagePair { title: "img/a.png".to_owned(), sides: [left, right] }.decode();
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(800.));
    let start = ImageStart {
        pair,
        size,
        theme: Theme::Light,
        colours: DEFAULT_COLOURS,
        text: crate::common::settings().typography.size,
    };
    crate::common::start_tool(cx, start, image_window::start)
}

fn shown(cx: &mut TestAppContext, started: &Started, side: usize) -> String {
    cx.read(|cx| started.view.read(cx).shown(side).to_owned())
}

#[gpui_kit::test]
fn each_pane_shows_its_title_and_its_image_s_format_size_and_bytes(cx: &mut TestAppContext) {
    let (old, new) = (png(3, 2), encoded(5, 4, image::ImageFormat::Jpeg));
    let started =
        open(cx, side("left/a.png", Some(old.clone())), side("right/a.png", Some(new.clone())));
    let window = started.window;
    assert_eq!(label(cx, window, TITLE_BAR_ID), "img/a.png");
    assert_eq!(label(cx, window, heading_id(0)), "left/a.png");
    assert_eq!(label(cx, window, heading_id(1)), "right/a.png");
    // STYLE.md § Pane headings.
    assert_eq!(bounds(cx, window, heading_id(0)).size.height, px(26.));
    assert_eq!(shown(cx, &started, 0), details("PNG", 3, 2, &old));
    assert_eq!(shown(cx, &started, 1), details("JPEG", 5, 4, &new));
    assert_eq!(role(cx, window, shown_id(0)), Some(Role::Image));
    assert_eq!(
        label(cx, window, shown_id(1)),
        format!("right/a.png · {}", details("JPEG", 5, 4, &new))
    );
    let sizes = cx.read(|cx| [0, 1].map(|side| started.view.read(cx).image_size(side)));
    assert_eq!(sizes, [Some((3, 2)), Some((5, 4))]);
}

#[gpui_kit::test]
fn a_side_with_no_file_says_so(cx: &mut TestAppContext) {
    let started = open(cx, side("img/a.png (no file)", None), side("right/a.png", Some(png(3, 2))));
    assert_eq!(shown(cx, &started, 0), "No file");
    assert_eq!(role(cx, started.window, shown_id(0)), Some(Role::Status));
    assert_eq!(label(cx, started.window, heading_id(0)), "img/a.png (no file)");
    assert_eq!(cx.read(|cx| started.view.read(cx).image_size(0)), None);
}

#[gpui_kit::test]
fn a_side_wider_or_taller_than_the_limit_shows_why_and_the_limit_itself_shows(
    cx: &mut TestAppContext,
) {
    let started = open(
        cx,
        side("wide.png", Some(png(MAX_SIDE + 1, 1))),
        side("tall.png", Some(png(1, MAX_SIDE + 1))),
    );
    assert_eq!(
        shown(cx, &started, 0),
        "8193 × 1 pixels: past the limit of 8192 pixels for each side"
    );
    assert_eq!(
        shown(cx, &started, 1),
        "1 × 8193 pixels: past the limit of 8192 pixels for each side"
    );
    assert_eq!(role(cx, started.window, shown_id(0)), Some(Role::Alert));
    let at_limit = png(MAX_SIDE, 1);
    let started = open(cx, side("a.png", Some(at_limit.clone())), side("b.png", None));
    assert_eq!(shown(cx, &started, 0), details("PNG", MAX_SIDE, 1, &at_limit));
}

#[gpui_kit::test]
fn an_image_whose_header_does_not_read_shows_why(cx: &mut TestAppContext) {
    // The PNG signature, then a chunk too short to be the image header.
    let broken = b"\x89PNG\r\n\x1a\n\0\0\0".to_vec();
    let started = open(cx, side("a.png", Some(broken)), side("b.png", Some(png(1, 1))));
    let why = shown(cx, &started, 0);
    assert!(why.starts_with("Cannot read this image: "), "{why}");
    assert!(why.len() > "Cannot read this image: ".len(), "the reason follows: {why}");
    assert_eq!(role(cx, started.window, shown_id(0)), Some(Role::Alert));
    assert_eq!(cx.read(|cx| started.view.read(cx).image_size(0)), None);
}

#[gpui_kit::test]
fn bytes_of_no_image_format_show_why(cx: &mut TestAppContext) {
    let started = open(cx, side("a.png", Some(b"not an image\n".to_vec())), side("b.png", None));
    assert_eq!(shown(cx, &started, 0), "Not an image this window can show");
}

/// STYLE.md § Image window: the title bar over two panes of the same width, the right one
/// after a 1 px border; each pane's image at its own size, 12 px in from the pane's sides,
/// inside a 1 px border.
#[gpui_kit::test]
fn the_panes_split_the_window_under_the_title_bar(cx: &mut TestAppContext) {
    let started = open(cx, side("a.png", Some(png(30, 20))), side("b.png", Some(png(30, 20))));
    let window = started.window;
    let width = viewport_width(cx, window);
    assert_title(cx, window, None);
    let [left, right] = [0, 1].map(|side| bounds(cx, window, pane_id(side)));
    assert_eq!((left.left(), left.top()), (gpui_kit::px(0.), UNDER_TITLE_BAR));
    assert_eq!((right.right(), right.top()), (width, UNDER_TITLE_BAR));
    assert_eq!(left.right() + gpui_kit::px(1.), right.left(), "a 1 px border between them");
    assert_eq!(left.size.width, right.size.width);
    let image = bounds(cx, window, shown_id(0));
    let border = gpui_kit::px(2.);
    assert_eq!(
        (image.size.width, image.size.height),
        (gpui_kit::px(30.) + border, gpui_kit::px(20.) + border)
    );
    let off_centre = (image.center().x - left.center().x).abs();
    assert!(off_centre <= gpui_kit::px(0.5), "centred across the pane, to the half pixel");
}

/// An image larger than its pane shrinks to the pane, 12 px in from each side, and keeps
/// its shape.
#[gpui_kit::test]
fn an_image_larger_than_its_pane_fits_it(cx: &mut TestAppContext) {
    let started =
        open(cx, side("a.png", Some(png(4000, 2000))), side("b.png", Some(png(4000, 2000))));
    let window = started.window;
    let pane = bounds(cx, window, pane_id(0));
    let image = bounds(cx, window, shown_id(0));
    assert_eq!(image.left(), pane.left() + SIDE);
    assert_eq!(image.right(), pane.right() - SIDE);
    // The ratio of the image with its 1 px border on each side, within the half pixel that
    // layout rounds to.
    let height = image.size.width * (2000. + 2.) / (4000. + 2.);
    assert!((image.size.height - height).abs() <= gpui_kit::px(0.5), "{image:?}");
}

/// A two-frame GIF of `2 × 2` pixels: the first frame `first`, the second `second`.
fn animated_gif(first: [u8; 4], second: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let frames = [first, second]
        .map(|colour| image::Frame::new(image::RgbaImage::from_pixel(2, 2, image::Rgba(colour))));
    image::codecs::gif::GifEncoder::new(&mut bytes).encode_frames(frames).expect("the GIF encodes");
    bytes
}

/// The colour of pixel (0, 0) of each frame of `gif`, as the `image` crate decodes it.
fn frame_colours(gif: &[u8]) -> Vec<[u8; 4]> {
    use image::AnimationDecoder as _;
    image::codecs::gif::GifDecoder::new(Cursor::new(gif))
        .expect("the GIF decodes")
        .into_frames()
        .map(|frame| frame.expect("a frame decodes").buffer().get_pixel(0, 0).0)
        .collect()
}

/// The window draws one frame of an animated image, the first, so that an animation holds
/// the memory of one frame.
#[gpui_kit::test]
fn an_animated_image_shows_its_first_frame(cx: &mut TestAppContext) {
    let gif = animated_gif([255, 0, 0, 255], [0, 0, 255, 255]);
    let colours = frame_colours(&gif);
    assert_eq!(colours.len(), 2);
    assert_ne!(colours[0], colours[1], "the frames must differ for the test to find the first");
    let started = open(cx, side("a.gif", Some(gif.clone())), side("b.gif", None));
    assert_eq!(shown(cx, &started, 0), details("GIF", 2, 2, &gif));
    let (frames, pixel) = cx.read(|cx| {
        let drawn = started.view.read(cx).drawn(0).expect("an image");
        (drawn.frame_count(), drawn.as_bytes(0).expect("a frame")[..4].to_vec())
    });
    assert_eq!(frames, 1);
    // GPUI draws BGRA.
    let [r, g, b, a] = colours[0];
    assert_eq!(pixel, [b, g, r, a]);
}

/// EXIF orientation 6: the camera stored the image turned, and a viewer turns it 90° clockwise.
const ROTATE_90: u8 = 6;

/// A JPEG of `width` × `height` pixels with an EXIF block that gives `orientation`.
fn jpeg_with_orientation(width: u32, height: u32, orientation: u8) -> Vec<u8> {
    let jpeg = encoded(width, height, image::ImageFormat::Jpeg);
    // A big-endian TIFF header, then one IFD entry: tag 0x0112, SHORT, count 1, the value.
    let tiff = [
        b'M',
        b'M',
        0,
        42,
        0,
        0,
        0,
        8,
        0,
        1,
        0x01,
        0x12,
        0,
        3,
        0,
        0,
        0,
        1,
        0,
        orientation,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    let payload = [b"Exif\0\0".as_slice(), &tiff].concat();
    let length =
        u16::try_from(payload.len() + 2).expect("the segment fits its length field").to_be_bytes();
    // The APP1 segment goes after the start-of-image marker, the first 2 bytes.
    [&jpeg[..2], &[0xff, 0xe1], &length, &payload, &jpeg[2..]].concat()
}

/// A photo stored turned shows upright, and its pane fits its upright size.
#[gpui_kit::test]
fn a_photo_with_an_exif_orientation_shows_and_fits_upright(cx: &mut TestAppContext) {
    let photo = jpeg_with_orientation(40, 20, ROTATE_90);
    let started = open(cx, side("a.jpg", Some(photo.clone())), side("b.jpg", None));
    assert_eq!(shown(cx, &started, 0), details("JPEG", 20, 40, &photo));
    assert_eq!(cx.read(|cx| started.view.read(cx).image_size(0)), Some((20, 40)));
    let drawn = cx.read(|cx| started.view.read(cx).drawn(0).expect("an image").size(0));
    assert_eq!((drawn.width.0, drawn.height.0), (20, 40));
    let image = bounds(cx, started.window, shown_id(0));
    let border = gpui_kit::px(2.);
    assert_eq!(
        (image.size.width, image.size.height),
        (gpui_kit::px(20.) + border, gpui_kit::px(40.) + border)
    );
}

/// A PNG whose header reads but whose pixel data is damaged: one byte of its image data
/// changed, so that the checksum of the chunk fails.
fn damaged_png() -> Vec<u8> {
    let mut bytes = png(16, 16);
    let data = bytes.windows(4).position(|tag| tag == b"IDAT").expect("an IDAT chunk") + 4;
    bytes[data + 2] ^= 0xff;
    bytes
}

#[gpui_kit::test]
fn an_image_whose_pixels_do_not_decode_shows_why(cx: &mut TestAppContext) {
    let started = open(cx, side("a.png", Some(damaged_png())), side("b.png", Some(png(1, 1))));
    let why = shown(cx, &started, 0);
    assert!(why.starts_with("Cannot read this image: "), "{why}");
    assert!(why.len() > "Cannot read this image: ".len(), "the reason follows: {why}");
    assert_eq!(role(cx, started.window, shown_id(0)), Some(Role::Alert));
    assert_eq!(cx.read(|cx| started.view.read(cx).image_size(0)), None);
}

#[gpui_kit::test]
fn escape_closes_the_window_with_0(cx: &mut TestAppContext) {
    let started = open(cx, side("a.png", Some(png(1, 1))), side("b.png", Some(png(2, 2))));
    press(cx, started.window, "escape");
    assert_eq!(started.finished.codes(), [ExitCode::Resolved]);
}
