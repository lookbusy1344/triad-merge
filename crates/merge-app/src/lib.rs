//! GPUI shell: windows, panes, toolbar, menus and shortcuts. A thin renderer over `merge-view`.

pub mod about;
pub mod absorb_window;
mod alert;
mod assets;
mod blink;
mod button;
mod child_window;
mod choice;
pub mod conflict_view;
mod contrast;
pub mod converge_window;
mod corners;
pub mod decorations;
pub mod diff_window;
pub mod dir_window;
mod editor_sync;
mod editor_syntax;
mod elevation;
mod error_text;
pub mod evolog_window;
pub mod file_list;
mod file_watch;
mod form;
mod go_to_line;
pub mod history_window;
mod i18n;
mod id_chip;
pub mod image_window;
mod input_find;
mod input_select;
mod keys;
mod load_error;
mod logo;
mod lookalike_frames;
pub mod measure;
mod menu_bar;
mod menu_button;
mod move_pill;
mod new_commits;
pub mod open_dialog;
pub mod origin_column;
mod output_watch;
mod pane_scroll;
mod patches;
mod pick_list;
mod prompt_view;
mod recorder;
mod recovery;
pub mod resolve_queue;
mod route_host;
mod route_view;
mod row_wrap;
mod ruler;
mod run;
mod scrollbars;
pub mod settings_banner;
mod settings_file;
mod sideways;
mod spacer_rows;
pub mod split_window;
pub mod stack_window;
mod status_bar;
mod strings;
mod syntax;
mod syntax_colours;
mod tones;
mod tool_window;
pub mod toolbar;
mod tooltip;
pub mod tree_window;
mod unified_pane;
mod version_files;
pub mod whole_window;
pub mod window;
mod wrap;

use gpui_kit::base::input::TabSize;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;

use gpui_kit::{
    AnyWindowHandle, App, Bounds, Global, Menu, MenuItem, Pixels, SharedString, Size, WindowBounds,
    actions, px,
};

pub use assets::AppAssets;
pub use form::{FormError, open_form};
pub use id_chip::{CopyIds, chip_id};
use merge_config::keybind::{KeyAction, KeyBindings};
pub use merge_session::ExitCode;
use merge_view::local_time::LocalOffset;
pub use run::run;
pub use window::{MergeWindow, OpenError, Opening, WindowSettings, open};

/// Give the windows `colours`' ID chips, and hold them, and the title bars and prompts macOS
/// draws for them, to `theme`'s appearance. [`Theme::System`] takes the system's as the window
/// opens (spec §6.4). In the application of another program, the theme stays.
fn apply_theme(
    theme: merge_config::settings::Theme,
    colours: &merge_config::settings::Colours,
    cx: &mut App,
) {
    use gpui_kit::WindowAppearance;
    use merge_config::settings::Theme;
    id_chip::install(colours, cx);
    if is_embedded(cx) {
        return;
    }
    let appearance = match theme {
        Theme::System => cx.window_appearance(),
        Theme::Light => WindowAppearance::Light,
        Theme::Dark => WindowAppearance::Dark,
    };
    gpui_kit::component::Theme::change(appearance, None, cx);
    cx.set_window_appearance(Some(appearance));
}

/// Take the result of an update through a weak handle. It fails only when the view or window
/// has closed, and then nothing is left to update.
fn ignore_closed_view<T>(update: anyhow::Result<T>) {
    if let Err(error) = update {
        tracing::debug!(%error, "the view closed before its update ran");
    }
}

/// The default text size of the merge and diff windows in points (spec §6.4). GPUI pixels are
/// points on macOS.
const FONT_POINTS: f32 = merge_config::settings::DEFAULT_FONT_SIZE;
/// The default line height as a multiple of the text size, for the editors and the rows
/// beside them.
const LINE_SPACING: f32 = merge_config::settings::DEFAULT_LINE_HEIGHT;
pub(crate) const FONT_SIZE: Pixels = px(FONT_POINTS);
/// The toolbar's default text size: its labels, its conflict badge and its menus.
pub(crate) const TOOLBAR_FONT_SIZE: Pixels = px(merge_config::settings::DEFAULT_TOOLBAR_FONT_SIZE);
/// The height of one line at the default size, in the editors and the merge window's rows
/// alike. GPUI rounds an editor's line height to whole pixels.
pub(crate) const LINE_HEIGHT: Pixels = px((FONT_POINTS * LINE_SPACING).round());

/// A window size from the settings, in pixels.
#[must_use]
pub fn window_size(size: merge_config::settings::WindowSize) -> Size<Pixels> {
    gpui_kit::size(px(size.width.into()), px(size.height.into()))
}

/// Bounds of `size` centred on the primary display. `Bounds::centered` fits them in the
/// display's visible area.
fn window_bounds(size: Size<Pixels>, cx: &App) -> WindowBounds {
    WindowBounds::Windowed(Bounds::centered(None, size, cx))
}

/// The text of a window's panes and toolbar (spec §6.4).
#[derive(Debug, Clone, PartialEq)]
pub struct Typography {
    /// The font family; the theme's monospace font without one.
    pub font: Option<SharedString>,
    pub size: Pixels,
    /// The toolbar's text: its labels, its conflict badge and its menus.
    pub toolbar_size: Pixels,
    /// Tab stops every this many spaces, and the spaces the Tab key types.
    pub tab_width: usize,
    /// Line height as a multiple of [`Self::size`].
    pub spacing: f32,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            font: None,
            size: FONT_SIZE,
            toolbar_size: TOOLBAR_FONT_SIZE,
            tab_width: merge_config::settings::DEFAULT_TAB_WIDTH,
            spacing: LINE_SPACING,
        }
    }
}

impl Typography {
    /// One line of an editor, and one row beside it: whole pixels, as GPUI rounds an editor's.
    #[must_use]
    pub fn line_height(&self) -> Pixels {
        px((f32::from(self.size) * self.spacing).round())
    }

    /// The family of the panes' and editors' text: the `font` setting, else the theme's
    /// monospace font. Chrome takes the theme's UI font (`docs/STYLE.md` § Type).
    pub(crate) fn editor_font(&self, theme: &gpui_kit::component::Theme) -> SharedString {
        self.font.clone().unwrap_or_else(|| theme.mono_font_family.clone())
    }

    /// The editors' tab size: stops every [`Self::tab_width`] spaces, and the Tab key types
    /// that many spaces.
    pub(crate) fn tab_size(&self) -> TabSize {
        TabSize { tab_size: self.tab_width, hard_tabs: false }
    }
}

/// The commands, one GPUI action per [`KeyAction`] of the same name, and a binding of each.
macro_rules! commands {
    ($($name:ident),+ $(,)?) => {
        actions!(triad, [$($name),+]);

        /// The action of the same name as `action`.
        fn action(action: KeyAction) -> Box<dyn gpui_kit::Action> {
            match action {
                $(KeyAction::$name => Box::new($name),)+
            }
        }
    };
}

commands!(
    Undo,
    Redo,
    NextDifference,
    PreviousDifference,
    GoToMoveEnd,
    GoToFileList,
    NextConflict,
    PreviousConflict,
    ToggleLeft,
    ToggleBase,
    ToggleRight,
    ClearChoice,
    PickSelectedLines,
    ToggleExecutable,
    TakeBase,
    TakeLeft,
    TakeRight,
    TakeLeftThenRight,
    TakeRightThenLeft,
    TakeLeftAllUnresolved,
    TakeRightAllUnresolved,
    TakeWholeLeft,
    TakeWholeRight,
    TakeSortedUnion,
    CarryMovedEdit,
    DropDuplicate,
    ToggleBasePane,
    ToggleOriginColumn,
    ToggleSyntax,
    ToggleSoftWrap,
    ToggleWhitespace,
    ToggleCollapseUnchanged,
    ToggleScrollSync,
    ToggleUnified,
    Find,
    GoToLine,
    CopyAsPatch,
    CopyDifferenceAsPatch,
    SaveAndExit,
    SaveCopyAs,
    Save,
    Cancel,
    OpenSettings,
    About,
);

// The top panes' copy and select all (spec §5). Their keys are fixed, as the editors' are.
actions!(triad, [CopyInput, SelectAllInput]);

/// What happens when a window finishes with an exit code (spec §6.2). Each window holds its
/// own, so windows open at one time end apart. The owner closes the window: [`run`] exits the
/// process, a parent window removes its child, and tests record the code.
#[derive(Clone)]
pub struct Finish {
    end: Rc<FinishFn>,
    problem: Option<Rc<ProblemFn>>,
}

type FinishFn = dyn Fn(ExitCode, &mut App);
type ProblemFn = dyn Fn(&str);

impl Finish {
    pub fn new(finish: impl Fn(ExitCode, &mut App) + 'static) -> Self {
        Self { end: Rc::new(finish), problem: None }
    }

    /// Give `problem` the text of each problem that the end code cannot tell, such as why a
    /// save failed. Without it, the text goes to the log.
    #[must_use]
    pub fn with_problems(self, problem: impl Fn(&str) + 'static) -> Self {
        Self { problem: Some(Rc::new(problem)), ..self }
    }

    /// The end of a window that this one's window opens: `ended` takes its code, and its
    /// problems go where this one's go.
    pub(crate) fn for_child(&self, ended: impl Fn(ExitCode, &mut App) + 'static) -> Self {
        Self { end: Rc::new(ended), problem: self.problem.clone() }
    }

    /// Tell the opener of the window about a problem.
    pub(crate) fn problem(&self, text: &str) {
        if let Some(problem) = &self.problem {
            problem(text);
        } else {
            tracing::error!("{text}");
        }
    }

    /// This end for a window that must close first. The caller puts the window in the cell
    /// when it is open.
    pub(crate) fn closing(self) -> (Self, Rc<Cell<Option<AnyWindowHandle>>>) {
        let window = Rc::new(Cell::new(None));
        let (open, problem, end) = (Rc::clone(&window), self.problem, self.end);
        let end = Rc::new(move |code, cx: &mut App| {
            let (window, end): (Option<AnyWindowHandle>, _) = (open.take(), Rc::clone(&end));
            // The finishing window is still borrowed; close it once that ends.
            cx.defer(move |cx| {
                if let Some(window) = window {
                    tool_window::remove(window, cx);
                }
                end(code, cx);
            });
        });
        (Self { end, problem }, window)
    }

    /// The end of a view that is a part of another window, which ends in its place.
    pub(crate) fn of_part() -> Self {
        Self::new(|code, _| tracing::error!(?code, "a part of a window asked to finish"))
    }

    /// End the window with `code`.
    pub(crate) fn call(&self, code: ExitCode, cx: &mut App) {
        (self.end)(code, cx);
    }
}

/// Fix the language of this process's windows from `setting`, with `system` the system's
/// preferred locale for `auto` (spec §6.5). Call it once, before the first window; a later
/// call keeps the first language.
pub fn set_language(setting: merge_config::settings::UiLanguage, system: Option<&str>) {
    i18n::set_locale(i18n::Locale::choose(setting, system));
}

/// The offset this process's windows show times at. UTC until [`set_local_offset`].
static LOCAL_OFFSET: OnceLock<LocalOffset> = OnceLock::new();

/// Fix the offset this process's windows show times at (spec §6.5). Call it once, before the
/// first window; a later call keeps the first offset.
pub fn set_local_offset(offset: LocalOffset) {
    if LOCAL_OFFSET.set(offset).is_err() {
        tracing::warn!(?offset, kept = ?local_offset(), "the offset is already set; it stays");
    }
}

/// The offset this process's windows show times at.
pub(crate) fn local_offset() -> LocalOffset {
    LOCAL_OFFSET.get().copied().unwrap_or(LocalOffset::UTC)
}

/// Set up the app with the default keys.
pub fn init(cx: &mut App) {
    init_with(&KeyBindings::default(), cx);
}

/// Set up the app with `bindings` (spec §6.3). The menus show them, so they bind first.
pub fn init_with(bindings: &KeyBindings, cx: &mut App) {
    corners::install(cx);
    install_caret_blink(cx);
    syntax_colours::install(cx);
    keys::bind_global(bindings, cx);
    init_windows(bindings, cx);
    cx.on_action(|_: &OpenSettings, cx| settings_file::open(cx));
    cx.on_action(|_: &About, cx| about::show(cx));
    cx.set_menus(menus(ViewTicks::default()));
    menu_bar::publish(menus(ViewTicks::default()), cx);
}

/// Marks an application of another program, which owns its menus, theme and app-wide actions.
struct Embedded;

impl Global for Embedded {}

/// Whether the windows open in the application of another program.
fn is_embedded(cx: &App) -> bool {
    cx.has_global::<Embedded>()
}

/// Prepare the application of another program for triad's windows, with `bindings` as their
/// keys. Call it once, after `gpui_kit::init`. The application keeps its menus, its theme and
/// its handlers of [`OpenSettings`] and [`About`]. The keys act only in triad's windows. The
/// grammars of `gpui-component`, which all editors of the process share, get triad's queries.
pub fn init_embedded(bindings: &KeyBindings, cx: &mut App) {
    cx.set_global(Embedded);
    init_windows(bindings, cx);
}

/// Set up what the windows need in any application: the grammars and their own keys.
fn init_windows(bindings: &KeyBindings, cx: &mut App) {
    syntax::register_queries();
    keys::bind(bindings, cx);
    menu_button::init(cx);
    pick_list::init(cx);
    image_window::init(cx);
    file_list::init(cx);
    route_view::init(cx);
    history_window::init(cx);
    converge_window::init(cx);
}

/// Each phase of the caret's blink, shown or hidden.
const CARET_BLINK: std::time::Duration = std::time::Duration::from_millis(500);
/// How long the caret blinks after the last key, click or focus; then it rests, shown, and an
/// idle window draws nothing (spec §9).
const CARET_IDLE: std::time::Duration = std::time::Duration::from_secs(10);

/// Give every editor triad's caret blink, which the theme carries through changes of mode.
fn install_caret_blink(cx: &mut App) {
    let blink =
        gpui_kit::base::input::CursorBlink::blinking(CARET_BLINK).with_idle_timeout(CARET_IDLE);
    gpui_kit::component::Theme::update(cx, |theme| theme.cursor_blink = blink);
}

/// Which View menu items show a tick: the views the active window shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each bool is one View menu item's tick")]
pub(crate) struct ViewTicks {
    pub base_pane: bool,
    pub origin_column: bool,
    /// Whether the window has origins, so the View menu holds Blame (spec §7.3).
    pub origins_loaded: bool,
    pub syntax: bool,
    pub soft_wrap: bool,
    pub whitespace: bool,
    pub collapse_unchanged: bool,
    pub scroll_sync: bool,
    /// Whether a selection keeps the change to the executable bit; none without one, and the
    /// Merge menu then leaves it out.
    pub executable: Option<bool>,
    /// Whether the diff window shows its unified pane (spec §5).
    pub unified: bool,
    /// Whether the window lists files beside its panes, so the Go menu goes to them.
    pub files: bool,
}

/// The menu bar. Each item runs the same action as its key.
pub(crate) fn menus(ticks: ViewTicks) -> Vec<Menu> {
    use strings::menu;
    vec![
        Menu::new(strings::APP_NAME).items([
            MenuItem::action(strings::about_title(), About),
            MenuItem::separator(),
            MenuItem::action(menu::settings(), OpenSettings),
            MenuItem::separator(),
            MenuItem::action(menu::save_and_exit(), SaveAndExit),
            MenuItem::action(menu::save_copy_as(), SaveCopyAs),
            MenuItem::action(menu::save(), Save),
            MenuItem::action(menu::cancel(), Cancel),
        ]),
        Menu::new(menu::edit()).items([
            MenuItem::action(menu::undo(), Undo),
            MenuItem::action(menu::redo(), Redo),
            MenuItem::separator(),
            MenuItem::action(menu::find(), Find),
            MenuItem::action(menu::go_to_line(), GoToLine),
            MenuItem::separator(),
            MenuItem::action(menu::copy_as_patch(), CopyAsPatch),
            MenuItem::action(menu::copy_difference_as_patch(), CopyDifferenceAsPatch),
        ]),
        Menu::new(menu::merge()).items(
            [
                MenuItem::action(menu::toggle_left(), ToggleLeft),
                MenuItem::action(menu::toggle_base(), ToggleBase),
                MenuItem::action(menu::toggle_right(), ToggleRight),
                MenuItem::action(menu::clear_choice(), ClearChoice),
                MenuItem::action(menu::pick_selected_lines(), PickSelectedLines),
                MenuItem::separator(),
                MenuItem::action(menu::take_base(), TakeBase),
                MenuItem::action(menu::take_left(), TakeLeft),
                MenuItem::action(menu::take_right(), TakeRight),
                MenuItem::action(menu::take_left_then_right(), TakeLeftThenRight),
                MenuItem::action(menu::take_right_then_left(), TakeRightThenLeft),
                MenuItem::action(menu::take_sorted_union(), TakeSortedUnion),
                MenuItem::action(menu::carry_moved_edit(), CarryMovedEdit),
                MenuItem::action(menu::drop_duplicate(), DropDuplicate),
                MenuItem::separator(),
                MenuItem::action(menu::take_left_all_unresolved(), TakeLeftAllUnresolved),
                MenuItem::action(menu::take_right_all_unresolved(), TakeRightAllUnresolved),
                MenuItem::action(menu::take_whole_left(), TakeWholeLeft),
                MenuItem::action(menu::take_whole_right(), TakeWholeRight),
            ]
            .into_iter()
            .chain(
                ticks.executable.map(|kept| {
                    MenuItem::action(menu::executable(), ToggleExecutable).checked(kept)
                }),
            ),
        ),
        Menu::new(menu::go()).items(
            [
                MenuItem::action(menu::next_difference(), NextDifference),
                MenuItem::action(menu::previous_difference(), PreviousDifference),
                MenuItem::action(menu::next_conflict(), NextConflict),
                MenuItem::action(menu::previous_conflict(), PreviousConflict),
                MenuItem::separator(),
                MenuItem::action(menu::go_to_move_end(), GoToMoveEnd),
            ]
            .into_iter()
            .chain(ticks.files.then(|| MenuItem::action(menu::go_to_file_list(), GoToFileList))),
        ),
        // Blame shows only in a window with origins: without them there is nothing to blame.
        Menu::new(menu::view()).items(
            [
                Some(MenuItem::action(menu::base_pane(), ToggleBasePane).checked(ticks.base_pane)),
                ticks.origins_loaded.then(|| {
                    MenuItem::action(menu::blame(), ToggleOriginColumn).checked(ticks.origin_column)
                }),
                Some(MenuItem::action(menu::syntax(), ToggleSyntax).checked(ticks.syntax)),
                Some(MenuItem::action(menu::soft_wrap(), ToggleSoftWrap).checked(ticks.soft_wrap)),
                Some(
                    MenuItem::action(menu::whitespace(), ToggleWhitespace)
                        .checked(ticks.whitespace),
                ),
                Some(
                    MenuItem::action(menu::collapse_unchanged(), ToggleCollapseUnchanged)
                        .checked(ticks.collapse_unchanged),
                ),
                Some(MenuItem::action(menu::unified(), ToggleUnified).checked(ticks.unified)),
                Some(
                    MenuItem::action(menu::scroll_sync(), ToggleScrollSync)
                        .checked(ticks.scroll_sync),
                ),
            ]
            .into_iter()
            .flatten(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::Theme;

    use super::*;

    fn theme() -> Theme {
        let mut theme = Theme::default();
        theme.font_family = "UI".into();
        theme.mono_font_family = "Mono".into();
        theme
    }

    #[test]
    fn the_editors_take_the_monospace_font_without_a_setting() {
        assert_eq!(Typography::default().editor_font(&theme()), SharedString::from("Mono"));
    }

    #[test]
    fn the_font_setting_names_the_editors_font() {
        let typography = Typography { font: Some("Set".into()), ..Typography::default() };
        assert_eq!(typography.editor_font(&theme()), SharedString::from("Set"));
    }
}
