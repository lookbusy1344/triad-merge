//! The open dialog (spec §6.1): a Merge tab with four file slots and a Diff tab with two,
//! then a merge or diff window.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use crate::scale::{self, at_base};
use gpui_kit::assets::IconName;
use gpui_kit::base::{Tab, Tabs};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Bounds, ClickEvent, Context, ElementId, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, PathPromptOptions, Pixels, Rems, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TestSupportExt as _, Window,
    WindowBounds, WindowOptions, div, prelude::FluentBuilder as _, rems,
};
use merge_core::document::Labels;
use merge_session::invocation::MergeFiles;
use merge_session::repository::{Discovery, Handoff};
use merge_syntax::language::Language;
use merge_view::status::FileNames;

use crate::decorations::{self, Fit};
use crate::diff_window::{self, Compared, DiffFile, DiffLookup, Origin};
use crate::load_error::LoadError;
use crate::notice::FileDialogError;
use crate::window::{Opening, WindowSettings};
use crate::{ExitCode, Finish, alert, form, ignore_closed_view, strings, toolbar};

const ROOT_ID: &str = "open-dialog";
const WINDOW_WIDTH: Rems = at_base(440.);
/// Tall enough for the four merge slots, the start button and `ERROR_LINES` of error.
const WINDOW_HEIGHT: Rems = at_base(236.);
/// The lines of error the dialog shows before the error scrolls.
const ERROR_LINES: f32 = 1.;
/// The slot names' column at its narrowest; a language with a longer name widens it.
const LABEL_WIDTH: Rems = at_base(52.);
/// The slot names' text size, `text_xs`.
const LABEL_TEXT: Rems = rems(0.75);
/// The room around a tab inside the tab strip, and between two tabs.
const TAB_INSET: Rems = at_base(2.);
const TAB_HEIGHT: Rems = at_base(22.);

/// The button that starts the merge or diff, also used by tests.
pub const START_ID: &str = "start-merge";
pub const ERROR_ID: &str = "open-error";
/// The mark that opens the About window, as in the toolbar.
pub use crate::toolbar::MARK_ID;
const TABS_ID: &str = "open-mode";

/// A file slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Base,
    Left,
    Right,
    Output,
}

const SLOTS: [Slot; 4] = [Slot::Base, Slot::Left, Slot::Right, Slot::Output];
const DIFF_SLOTS: [Slot; 2] = [Slot::Left, Slot::Right];

impl Slot {
    /// The slot's path field.
    #[must_use]
    pub fn id(self) -> ElementId {
        ElementId::Name(format!("slot-{self:?}").into())
    }

    /// The slot's name beside its field.
    #[must_use]
    pub fn label_id(self) -> ElementId {
        ElementId::Name(format!("label-{self:?}").into())
    }

    /// The slot's button that opens the platform's file picker.
    #[must_use]
    pub fn choose_id(self) -> ElementId {
        ElementId::Name(format!("choose-{self:?}").into())
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// The slot names' column: as wide as the longest name in the run's language, rounded up to a
/// whole pixel, and never narrower than [`LABEL_WIDTH`]. Every mode shares it, so the fields
/// stay put when the tab changes.
fn label_width(window: &Window) -> Pixels {
    let style = window.text_style();
    let size = LABEL_TEXT.to_pixels(window.rem_size());
    SLOTS
        .map(|slot| {
            let name = strings::slot_name(slot);
            let run = style.to_run(name.len());
            window.text_system().shape_line(name, size, &[run], None).width.ceil()
        })
        .into_iter()
        .fold(LABEL_WIDTH.to_pixels(window.rem_size()), Pixels::max)
}

/// What the dialog opens: a three-way merge or a two-way diff. Each has a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Merge,
    Diff,
}

const MODES: [Mode; 2] = [Mode::Merge, Mode::Diff];

impl Mode {
    /// The mode's tab.
    #[must_use]
    pub fn id(self) -> ElementId {
        ElementId::Name(format!("mode-{self:?}").into())
    }

    /// The slots the mode shows and fills, in order.
    fn slots(self) -> &'static [Slot] {
        match self {
            Self::Merge => &SLOTS,
            Self::Diff => &DIFF_SLOTS,
        }
    }
}

pub struct OpenDialog {
    fields: [Entity<InputState>; 4],
    fit: Fit,
    mode: Mode,
    error: Option<SharedString>,
    settings: WindowSettings,
    /// How a diff finds its repository.
    discovery: Discovery,
    watch: bool,
    /// Where the end of the dialog, or of the window it starts, goes.
    finish: Finish,
    /// The inputs loading off the UI thread; Start waits for them.
    loading: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// What Start loads off the UI thread.
enum Load {
    Merge {
        files: MergeFiles,
        output: PathBuf,
        settings: WindowSettings,
    },
    Diff {
        left: PathBuf,
        right: PathBuf,
        settings: WindowSettings,
        discovery: Discovery,
        watch: bool,
    },
}

/// Opens the window of the inputs a [`Load`] loaded.
type Opener = Box<dyn FnOnce(Finish, &mut App) -> Task<Result<(), LoadError>> + Send>;

impl Load {
    /// Read the inputs, find their repository and merge them.
    fn run(self) -> Result<Opener, LoadError> {
        match self {
            Self::Merge { files, output, settings } => {
                merge_session::check_output_dir(&output)?;
                let language = Language::of_run(files.paths(), Some(&output), None);
                let options = settings.options.clone();
                let doc =
                    merge_session::load(&files, options, Labels::none(), language, settings.limit)?;
                let settings = WindowSettings {
                    repo: form::repo_kind(settings.cwd.as_deref(), &output),
                    destination: Some(merge_session::resolve::Destination::file_at(output)),
                    file_names: FileNames::three_way(&files.base, &files.left, &files.right),
                    ..settings
                };
                Ok(Box::new(move |finish, cx| {
                    opened(finish, |finish, cx| crate::window::open(doc, settings, finish, cx), cx)
                }))
            }
            Self::Diff { left, right, settings, discovery, watch } => {
                let cwd = settings.cwd.as_deref();
                let repo = discovery.of_diff_tool(cwd, &right);
                let kind = repo.kind();
                let origins = DiffLookup::Tool {
                    paths: [left.clone(), right.clone()],
                    title: None,
                    cwd: form::working_dir(cwd),
                    repo: Handoff::new(repo),
                };
                let read = |path: PathBuf| {
                    merge_session::read_text(&path, settings.limit).map(|text| DiffFile {
                        origin: Origin::File(path),
                        text,
                        read_only: false,
                    })
                };
                let left = read(left)?;
                let right = read(right)?;
                let diff_options = settings.diff_options.clone();
                let settings = diff_window::DiffSettings {
                    watch,
                    ..form::diff_settings(None, diff_options, settings, Some(origins), kind)
                };
                let compared = Compared::new([left, right], settings.options.clone());
                Ok(Box::new(move |finish, cx| {
                    opened(
                        finish,
                        |finish, cx| diff_window::open_compared(compared, settings, finish, cx),
                        cx,
                    )
                }))
            }
        }
    }
}

/// The window that `open` opens, as a load's result. The dialog is gone when that window
/// ends, so the window closes at its end before `finish` runs.
fn opened<V: 'static>(
    finish: Finish,
    open: impl FnOnce(Finish, &mut App) -> Opening<V>,
    cx: &mut App,
) -> Task<Result<(), LoadError>> {
    let opening = open(finish.closing(), cx);
    cx.spawn(async move |_| {
        opening.await?;
        Ok(())
    })
}

/// Open the dialog. The merge window it starts gets `settings`, with the output slot's path;
/// the diff window gets their text, colour and scroll settings, and watches its files when
/// `watch` is set (spec §6.1). The end of the dialog, or of the window it starts, goes to
/// `finish`.
///
/// The task fails with [`crate::OpenError::Window`] when the platform refuses a window.
pub fn open(
    settings: WindowSettings,
    discovery: Discovery,
    watch: bool,
    finish: Finish,
    cx: &mut App,
) -> Opening<OpenDialog> {
    crate::apply_theme(settings.theme, &settings.colours, settings.typography.size, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            scale::window_size(WINDOW_WIDTH, WINDOW_HEIGHT, cx),
            cx,
        ))),
        ..crate::menu_bar::plain_options(cx)
    };
    crate::window::open_window(options, &finish.clone(), cx, move |window, cx| {
        window.set_window_title(&strings::open_title(Mode::default()));
        // Closing the dialog cancels: nothing is written.
        let cancelled = finish.clone();
        crate::closing::on_close(window, cx, move |_, cx| {
            cancelled.call(ExitCode::Cancelled, cx);
            true
        });
        cx.new(|cx| OpenDialog::new(settings, discovery, watch, finish, window, cx))
    })
}

/// The answer of the file picker of the platform: none when the user cancelled it.
type Picked = Result<Option<PathBuf>, FileDialogError>;

impl OpenDialog {
    fn new(
        settings: WindowSettings,
        discovery: Discovery,
        watch: bool,
        finish: Finish,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let fields = SLOTS.map(|_| cx.new(|cx| InputState::new(window, cx)));
        let subscriptions = fields
            .iter()
            .map(|field| {
                cx.subscribe_in(field, window, |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.start(window, cx);
                    }
                })
            })
            .collect();
        Self {
            fields,
            fit: Fit::default(),
            mode: Mode::default(),
            error: None,
            settings,
            discovery,
            watch,
            finish,
            loading: None,
            _subscriptions: subscriptions,
        }
    }

    /// The slots' text: base, left, right, output.
    #[must_use]
    pub fn paths(&self, cx: &App) -> [String; 4] {
        self.fields.each_ref().map(|field| field.read(cx).value().to_string())
    }

    /// The tab showing.
    #[must_use]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Show `mode`'s tab. The slots keep their paths; the last error goes.
    fn select(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        self.error = None;
        window.set_window_title(&strings::open_title(mode));
        cx.notify();
    }

    /// Why the last start failed.
    #[must_use]
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// Load the inputs off the UI thread and open their window, or say why not and stay
    /// open. A start while the inputs load does nothing.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading.is_some() {
            return;
        }
        let load = match self.load(cx) {
            Ok(load) => load,
            Err(slot) => {
                self.error = Some(strings::missing_slot(slot).into());
                cx.notify();
                return;
            }
        };
        self.error = None;
        let finish = self.finish.clone();
        self.loading = Some(cx.spawn_in(window, async move |this, cx| {
            let loaded = cx.background_spawn(async move { load.run() }).await;
            let opening = match cx.update(|_, cx| loaded.map(|open| open(finish, cx))) {
                Ok(opening) => opening,
                Err(closed) => return ignore_closed_view::<()>(Err(closed)),
            };
            let opened = match opening {
                Ok(task) => task.await,
                Err(error) => Err(error),
            };
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.loaded(opened, window, cx);
            }));
        }));
        cx.notify();
    }

    /// What Start loads: the slots' paths, once each the mode needs is filled. Otherwise the
    /// first empty slot the mode needs.
    fn load(&self, cx: &App) -> Result<Load, Slot> {
        let paths = self.paths(cx);
        if let Some(&slot) =
            self.mode.slots().iter().find(|slot| paths[slot.index()].trim().is_empty())
        {
            return Err(slot);
        }
        let [base, left, right, output] = paths.map(PathBuf::from);
        let settings = self.settings.clone();
        Ok(match self.mode {
            Mode::Merge => {
                Load::Merge { files: MergeFiles { base, left, right }, output, settings }
            }
            Mode::Diff => Load::Diff {
                left,
                right,
                settings,
                discovery: self.discovery.clone(),
                watch: self.watch,
            },
        })
    }

    /// Close once the inputs' window is open, or say why it did not open.
    fn loaded(
        &mut self,
        opened: Result<(), LoadError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.loading = None;
        match opened {
            Ok(()) => {
                self.finish.leave_window();
                window.remove_window();
            }
            Err(error) => self.error = Some(crate::error_text::describe(&error).into()),
        }
        cx.notify();
    }

    /// Fill `slot` from the platform's file picker. A cancelled picker leaves it as it was.
    fn choose(&mut self, slot: Slot, window: &mut Window, cx: &mut Context<Self>) {
        let chosen: Pin<Box<dyn Future<Output = Picked>>> = if slot == Slot::Output {
            let picked = cx.prompt_for_new_path(&self.start_directory(cx), None);
            Box::pin(async move { picked.await.unwrap_or(Ok(None)).map_err(FileDialogError) })
        } else {
            let picked = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            });
            Box::pin(async move {
                let paths = picked.await.unwrap_or(Ok(None)).map_err(FileDialogError)?;
                Ok(paths.and_then(|paths| paths.into_iter().next()))
            })
        };
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await;
            // The dialog may have closed while the picker was open.
            ignore_closed_view(this.update_in(cx, |this, window, cx| {
                this.chosen(slot, chosen, window, cx);
            }));
        })
        .detach();
    }

    /// Take what the file picker gave for `slot`. The error line shows why a picker failed.
    pub fn chosen(
        &mut self,
        slot: Slot,
        chosen: Result<Option<PathBuf>, FileDialogError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match chosen {
            Ok(Some(path)) => {
                let text = path.display().to_string();
                self.fields[slot.index()].update(cx, |state, cx| state.set_value(text, window, cx));
            }
            Ok(None) => {}
            Err(error) => {
                self.error = Some(error.text());
                cx.notify();
            }
        }
    }

    /// Where the output picker starts: base's directory, or the working directory.
    fn start_directory(&self, cx: &App) -> PathBuf {
        let base = self.fields[Slot::Base.index()].read(cx).value();
        Path::new(base.as_ref())
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(|| self.settings.cwd.clone())
            .unwrap_or_default()
    }

    fn render_slot(
        &self,
        slot: Slot,
        label_width: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let name = strings::slot_name(slot);
        let choose = strings::choose_label(slot);
        h_flex()
            .w_full()
            .gap_2()
            .child(
                div()
                    .id(slot.label_id())
                    .test_support()
                    .aria_label(name.clone())
                    .w(label_width)
                    .flex_none()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(name.clone()),
            )
            .child(
                div().flex_1().child(
                    crate::scale::small_field(Input::new(&self.fields[slot.index()]))
                        .id(slot.id())
                        .aria_label(name),
                ),
            )
            .child(crate::tooltip::wrap(
                slot.choose_id(),
                Button::new(slot.choose_id())
                    .ghost()
                    .small()
                    .icon(IconName::FolderOpen)
                    .accessibility_label(choose.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.choose(slot, window, cx);
                    })),
                crate::tooltip::build(choose),
            ))
    }

    /// The Merge and Diff tabs, as one strip with the chosen tab raised.
    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (strip, raised, border) = (theme.muted, theme.background, theme.border);
        let (text, muted) = (theme.foreground, theme.muted_foreground);
        let radius = theme.radius;
        let raised_radius = radius - scale::pixels(TAB_INSET, cx);
        Tabs::new(TABS_ID).flex().p(TAB_INSET).gap(TAB_INSET).rounded(radius).bg(strip).children(
            MODES.into_iter().enumerate().map(|(ix, mode)| {
                let selected = mode == self.mode;
                let label = strings::mode_name(mode);
                Tab::new(mode.id())
                    .selected(selected)
                    .accessibility_label(label.clone())
                    .set_position(ix + 1, MODES.len())
                    .h(TAB_HEIGHT)
                    .px_3()
                    .rounded(raised_radius)
                    .text_xs()
                    .border_1()
                    .map(|tab| {
                        if selected {
                            tab.bg(raised).border_color(border).text_color(text)
                        } else {
                            tab.border_color(strip)
                                .text_color(muted)
                                .hover(|style| style.text_color(text))
                        }
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.select(mode, window, cx);
                    }))
            }),
        )
    }
}

impl Render for OpenDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label_width = label_width(window);
        let danger = cx.theme().danger;
        let dark = cx.theme().is_dark();
        // As the platform's close request does: cancel, writing nothing.
        let finish = self.finish.clone();
        let close = move |window: &mut Window, cx: &mut App| {
            finish.call(ExitCode::Cancelled, cx);
            window.remove_window();
        };
        let title = strings::open_title(self.mode);
        let root = decorations::plain_root(ROOT_ID, &self.fit, title, close, window, cx);
        root.bg(cx.theme().background).child(
            v_flex()
                .flex_1()
                .min_h_0()
                .text_sm()
                .p_3()
                .gap_2()
                .child(
                    h_flex()
                        .flex_none()
                        .gap_2()
                        .mb_1()
                        .child(toolbar::mark(dark))
                        .child(self.render_tabs(cx)),
                )
                .children(
                    self.mode.slots().iter().map(|&slot| self.render_slot(slot, label_width, cx)),
                )
                // The error keeps `ERROR_LINES` and takes any height left over; a longer one
                // scrolls, so the start button stays in view.
                .child(
                    alert::style(div(), danger)
                        .id(ERROR_ID)
                        .test_support()
                        .when_some(self.error.clone(), |d, error| {
                            d.role(Role::Alert).aria_label(error)
                        })
                        .flex_1()
                        .min_h(alert::LINE_HEIGHT * ERROR_LINES)
                        .overflow_y_scroll()
                        .children(self.error.clone()),
                )
                .child(
                    h_flex().w_full().flex_none().justify_end().child(
                        crate::button::default_action(START_ID, strings::start(self.mode), cx)
                            .loading(self.loading.is_some())
                            .accessibility_label(strings::start(self.mode))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.start(window, cx);
                            })),
                    ),
                ),
        )
    }
}
