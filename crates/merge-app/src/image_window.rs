//! The image window (spec §6.1): two versions of an image side by side, read-only. A side
//! with no file says so. A side that does not decode, or is too large to draw, shows why.
//! Escape, Cancel, Save & Exit or the close button end it with 0, as the diff window does.
//!
//! It follows the image viewer of Zed (`crates/image_viewer`): each image on a checkerboard
//! that shows its transparent pixels, inside a 1 px border, with its size, format and byte
//! count. The panes have the headings of the diff window.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crate::scale::at_base;
use gpui_kit::Rems;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    KeyBinding, ObjectFit, ParentElement as _, Pixels, Render, RenderImage, Role, SharedString,
    Size, StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _,
    Window, canvas, checkerboard, div, img, px, size,
};
use merge_config::settings::{Colours, Theme};
use merge_session::image::{self, ImageFormat};

use crate::decorations::Fit;
use crate::pick_list;
use crate::tool_window::{self, SIDE};
use crate::window::{HEADING_HEIGHT, HEADING_SIDE, Opening};
use crate::{ExitCode, Finish, strings};
use merge_core::merge3::{LEFT, RIGHT};

/// The key context of the panes, where Escape closes the window.
const CONTEXT: &str = "TriadImageWindow";

/// Bind Escape, which closes the window as Cancel does.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", crate::Cancel, Some(CONTEXT))]);
}

const BODY_ID: &str = "image-body";

/// The id of the pane of `side`, 0 for the left and 1 for the right.
#[must_use]
pub fn pane_id(side: usize) -> ElementId {
    ElementId::Name(format!("image-pane-{side}").into())
}

/// The id of the heading of `side`'s pane.
#[must_use]
pub fn heading_id(side: usize) -> ElementId {
    ElementId::Name(format!("image-heading-{side}").into())
}

/// The id of what `side`'s pane shows: its image, or why it shows none.
#[must_use]
pub fn shown_id(side: usize) -> ElementId {
    ElementId::Name(format!("image-shown-{side}").into())
}

/// The space round an image in its pane, the side space of the header.
const IMAGE_INSET: Rems = SIDE;
/// The side of a checkerboard square: half of Zed's `BASE_SQUARE_SIZE`, because Zed
/// zooms its images and this window shows them at their own size or smaller.
const CHECKER_SQUARE: f32 = 16.;
/// The 1 px border of the diff window's panes, round each image as Zed draws one.
const IMAGE_BORDER: Pixels = px(1.);
/// The border between the panes, as in the diff window.
const PANE_DIVIDER: Pixels = px(1.);
/// The space between a pane heading's title and its details, as in the diff window.
const HEADING_GAP: Rems = at_base(8.);

/// The largest width or height the window draws: the smallest texture size the renderers
/// of GPUI support on every platform (`DESIGN.md` §A6.12).
pub const MAX_SIDE: u32 = 8192;

/// One side of an image pair: its title, and its bytes, none when the side has no file.
#[derive(Debug, Clone)]
pub struct ImageSide {
    pub title: String,
    pub bytes: Option<Vec<u8>>,
}

/// Two versions of an image, and the title of the window: its path.
#[derive(Debug, Clone)]
pub struct ImagePair {
    pub title: String,
    pub sides: [ImageSide; 2],
}

impl ImagePair {
    /// Decode each side for the window. This costs a full decode of each image, so a caller
    /// on the UI thread calls it in a background task.
    #[must_use]
    pub fn decode(self) -> DecodedPair {
        let ImagePair { title, sides } = self;
        let panes = sides.map(|ImageSide { title, bytes }| (title, Shown::of(bytes)));
        DecodedPair { title, panes }
    }
}

/// An [`ImagePair`] with each side decoded, or the reason it shows no image.
#[derive(Debug)]
pub struct DecodedPair {
    title: String,
    panes: [(String, Shown); 2],
}

/// What the window opens with.
pub struct ImageStart {
    pub pair: DecodedPair,
    /// The size the window opens at: the `window-size` setting, as for the diff window.
    pub size: Size<Pixels>,
    pub theme: Theme,
    pub colours: Colours,
    /// The base size: the text of the panes.
    pub text: Pixels,
}

/// What a pane shows.
#[derive(Debug)]
enum Shown {
    /// The image, decoded: one frame, turned as its EXIF orientation says. `width` and
    /// `height` are the size of that frame.
    Image { image: Arc<RenderImage>, width: u32, height: u32, details: SharedString },
    /// The side has no file: the note that says so.
    NoFile(SharedString),
    /// Why the side shows no image.
    Unreadable(SharedString),
}

impl Shown {
    /// Decode `bytes`: their header first, then a side past [`MAX_SIDE`] shows why and is
    /// never decoded.
    fn of(bytes: Option<Vec<u8>>) -> Self {
        let Some(bytes) = bytes else { return Self::NoFile(strings::image_no_file()) };
        let Some(format) = image::sniff(&bytes) else {
            return Self::Unreadable(strings::image_unknown());
        };
        let unreadable = |error: ::image::ImageError| {
            Self::Unreadable(strings::image_unreadable(&error.to_string()).into())
        };
        match reader(&bytes, format).into_dimensions() {
            Err(error) => return unreadable(error),
            Ok((width, height)) if width > MAX_SIDE || height > MAX_SIDE => {
                return Self::Unreadable(strings::image_too_large(width, height, MAX_SIDE).into());
            }
            Ok(_) => {}
        }
        match decode(&bytes, format) {
            Err(error) => unreadable(error),
            Ok(frame) => {
                let (width, height) = frame.dimensions();
                Self::Image {
                    details: strings::image_details(format.name(), width, height, bytes.len())
                        .into(),
                    image: Arc::new(RenderImage::new([::image::Frame::new(frame)])),
                    width,
                    height,
                }
            }
        }
    }
}

/// A reader of `bytes` as `format`.
fn reader(bytes: &[u8], format: ImageFormat) -> ::image::ImageReader<std::io::Cursor<&[u8]>> {
    ::image::ImageReader::with_format(std::io::Cursor::new(bytes), decoder_format(format))
}

/// The pixels GPUI draws for `bytes`: the first frame of an animation, turned as the EXIF
/// orientation says, in GPUI's BGRA order. The decoder refuses a side past [`MAX_SIDE`].
fn decode(bytes: &[u8], format: ImageFormat) -> ::image::ImageResult<::image::RgbaImage> {
    use ::image::ImageDecoder as _;
    let mut reader = reader(bytes, format);
    let mut limits = ::image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = ::image::DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let mut frame = image.into_rgba8();
    for pixel in frame.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(frame)
}

/// The format that the `image` crate reads `format` with.
const fn decoder_format(format: ImageFormat) -> ::image::ImageFormat {
    match format {
        ImageFormat::Png => ::image::ImageFormat::Png,
        ImageFormat::Jpeg => ::image::ImageFormat::Jpeg,
        ImageFormat::Gif => ::image::ImageFormat::Gif,
        ImageFormat::Webp => ::image::ImageFormat::WebP,
        ImageFormat::Bmp => ::image::ImageFormat::Bmp,
        ImageFormat::Tiff => ::image::ImageFormat::Tiff,
        ImageFormat::Ico => ::image::ImageFormat::Ico,
    }
}

struct Pane {
    title: SharedString,
    shown: Shown,
    /// The space the image had in the last frame, which sizes it in the next.
    room: Rc<Cell<Option<Size<Pixels>>>>,
}

/// The size of a `width` × `height` image inside its border, at its own size in pixels or
/// smaller, to fit `room` with its shape kept. Before the first layout, `room` is unknown and
/// the image takes its own size.
fn fitted(width: u32, height: u32, room: Option<Size<Pixels>>) -> Size<Pixels> {
    let natural = size(px(bordered(width)), px(bordered(height)));
    let Some(room) = room else { return natural };
    let scale = (room.width / natural.width).min(room.height / natural.height).min(1.);
    size(natural.width * scale, natural.height * scale)
}

pub struct ImageWindow {
    close: tool_window::Close,
    /// The window's focus, so that its keys reach it.
    focus: FocusHandle,
    fit: Fit,
    title: SharedString,
    panes: [Pane; 2],
}

/// Open the window on `start`. `finish` gets the end of the run.
///
/// The task fails when the platform refuses the window.
pub fn start(start: ImageStart, finish: Finish, cx: &mut App) -> Opening<ImageWindow> {
    let ImageStart { pair: DecodedPair { title, panes }, size: window_size, theme, colours, text } =
        start;
    let title = strings::visible(&title.into());
    let panes = panes.map(|(title, shown)| Pane {
        title: strings::visible(&title.into()),
        shown,
        room: Rc::default(),
    });
    tool_window::open(
        tool_window::Look {
            theme,
            colours,
            text,
            size: window_size.map(Into::into),
            title: Some(title.clone()),
        },
        |this: &mut ImageWindow, _, cx| this.close_requested(cx),
        &finish.clone(),
        cx,
        move |focus, cx| {
            cx.on_release(ImageWindow::release_images).detach();
            ImageWindow {
                close: tool_window::Close::new(finish),
                focus,
                fit: Fit::default(),
                title,
                panes,
            }
        },
    )
}

/// Open the window on `pair` with `settings`' theme, as a diff window opens: its end goes
/// to `finish`.
pub(crate) fn open(
    pair: DecodedPair,
    settings: &crate::WindowSettings,
    finish: Finish,
    cx: &mut App,
) -> Opening<ImageWindow> {
    let start_with = ImageStart {
        pair,
        size: settings.window_size,
        theme: settings.theme,
        colours: settings.colours,
        text: settings.typography.size,
    };
    start(start_with, finish, cx)
}

impl ImageWindow {
    /// What `side`'s pane shows, in words: its details, `No file`, or why it shows no image.
    #[must_use]
    pub fn shown(&self, side: usize) -> &str {
        match &self.panes[side].shown {
            Shown::Image { details, .. } | Shown::NoFile(details) | Shown::Unreadable(details) => {
                details
            }
        }
    }

    /// The title of `side`'s pane.
    #[must_use]
    pub fn pane_title(&self, side: usize) -> &str {
        &self.panes[side].title
    }

    /// The pixels `side`'s pane draws, none when it shows no image.
    #[must_use]
    pub fn drawn(&self, side: usize) -> Option<&RenderImage> {
        match &self.panes[side].shown {
            Shown::Image { image, .. } => Some(image),
            Shown::NoFile(_) | Shown::Unreadable(_) => None,
        }
    }

    /// The width and height of `side`'s image, none when it shows none.
    #[must_use]
    pub fn image_size(&self, side: usize) -> Option<(u32, u32)> {
        match self.panes[side].shown {
            Shown::Image { width, height, .. } => Some((width, height)),
            Shown::NoFile(_) | Shown::Unreadable(_) => None,
        }
    }

    /// Remove each image from the texture atlas of the windows, which keeps an image until
    /// it is removed.
    fn release_images(&mut self, cx: &mut App) {
        for pane in &self.panes {
            if let Shown::Image { image, .. } = &pane.shown {
                cx.drop_image(Arc::clone(image), None);
            }
        }
    }

    fn close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        self.close.request(None, false, ExitCode::Resolved, cx)
    }

    fn render_pane(&self, side: usize, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let pane = &self.panes[side];
        let details = match &pane.shown {
            Shown::Image { details, .. } => Some(details.clone()),
            Shown::NoFile(_) | Shown::Unreadable(_) => None,
        };
        let heading = h_flex()
            .id(heading_id(side))
            .test_support()
            .role(Role::Heading)
            .aria_label(pane.title.clone())
            .gap(HEADING_GAP)
            .px(HEADING_SIDE)
            .h(HEADING_HEIGHT)
            .border_b_1()
            .border_color(theme.border)
            .bg(pick_list::shade(theme))
            .text_color(pick_list::shaded_muted(theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .child(pane.title.clone()),
            )
            .children(details.map(|details| div().flex_none().child(details)));
        let room = Rc::clone(&pane.room);
        let measure = canvas(
            move |bounds, window, _| {
                if room.replace(Some(bounds.size)) != Some(bounds.size) {
                    // The image takes its size from this frame's room in the next frame.
                    window.refresh();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let area = div().flex_1().min_h_0().p(IMAGE_INSET).child(
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(measure)
                .child(self.render_shown(side, cx)),
        );
        v_flex()
            .id(pane_id(side))
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(heading)
            .child(area)
    }

    fn render_shown(&self, side: usize, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let shown = div().id(shown_id(side)).test_support();
        match &self.panes[side].shown {
            Shown::Image { image, width, height, details } => {
                let fit = fitted(*width, *height, self.panes[side].room.get());
                shown
                    .role(Role::Image)
                    .aria_label(strings::image_label(&self.panes[side].title, details))
                    .flex_none()
                    .w(fit.width)
                    .h(fit.height)
                    .border(IMAGE_BORDER)
                    .border_color(theme.border)
                    .bg(checkerboard(theme.secondary, CHECKER_SQUARE))
                    .child(img(Arc::clone(image)).size_full().object_fit(ObjectFit::Contain))
                    .into_any_element()
            }
            Shown::NoFile(note) => shown
                .role(Role::Status)
                .aria_label(note.clone())
                .text_color(theme.muted_foreground)
                .child(note.clone())
                .into_any_element(),
            Shown::Unreadable(why) => crate::alert::style(
                shown.role(Role::Alert).aria_label(why.clone()).whitespace_normal(),
                theme.danger,
            )
            .child(why.clone())
            .into_any_element(),
        }
    }
}

/// `pixels` as a float, with the image's border on each side.
fn bordered(pixels: u32) -> f32 {
    f32_of(pixels) + 2. * f32::from(IMAGE_BORDER)
}

/// `pixels` as a float. Sizes stay at or under [`MAX_SIDE`], which a float holds exactly.
#[expect(clippy::cast_precision_loss, reason = "invariant: at most MAX_SIDE, exact in f32")]
fn f32_of(pixels: u32) -> f32 {
    pixels as f32
}

impl Render for ImageWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let no_buttons: [Div; 0] = [];
        let bar = tool_window::Bar {
            title: self.title.clone(),
            summary: None,
            note: None,
            buttons: no_buttons,
        };
        tool_window::frame(&self.fit, bar, window, cx, move |_, cx| {
            this.update(cx, ImageWindow::close_requested).unwrap_or(true)
        })
        .child(
            tool_window::body()
                .id(BODY_ID)
                .key_context(CONTEXT)
                .track_focus(&self.focus)
                .child(self.render_pane(LEFT, cx))
                .child(div().flex_none().w(PANE_DIVIDER).bg(cx.theme().border))
                .child(self.render_pane(RIGHT, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(width: f32, height: f32) -> Size<Pixels> {
        size(px(width), px(height))
    }

    #[test]
    fn an_image_smaller_than_its_room_takes_its_own_size_inside_its_border() {
        assert_eq!(fitted(30, 20, Some(room(500., 500.))), size(px(32.), px(22.)));
        assert_eq!(fitted(30, 20, None), size(px(32.), px(22.)));
    }

    #[test]
    fn an_image_wider_than_its_room_takes_the_room_s_width() {
        // 402 × 202 into 201 wide: half the size.
        assert_eq!(fitted(400, 200, Some(room(201., 500.))), size(px(201.), px(101.)));
    }

    #[test]
    fn an_image_taller_than_its_room_takes_the_room_s_height() {
        // 202 × 402 into 201 tall: half the size.
        assert_eq!(fitted(200, 400, Some(room(500., 201.))), size(px(101.), px(201.)));
    }

    #[test]
    fn an_image_exactly_its_room_s_size_keeps_it() {
        assert_eq!(fitted(98, 48, Some(room(100., 50.))), size(px(100.), px(50.)));
    }
}
