//! The windows of triad in the process of another GPUI application, the host.
//!
//! ```no_run
//! use gpui_kit::TaskExt as _;
//! use triad_embed::{Options, Request, gpui_kit};
//!
//! gpui_kit::application().with_assets(triad_embed::Assets).run(|cx| {
//!     gpui_kit::init(cx);
//!     triad_embed::init(Options::default(), cx);
//!     let split = Request::split("/path/to/repository", Some("@-".to_owned()));
//!     triad_embed::open(split, |end, _cx| println!("{:?}", end.outcome), cx)
//!         .detach_and_log_err(cx);
//! });
//! ```
//!
//! `docs/embedding.md` tells how a host prepares its build.

mod diff;
mod request;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// The icons of the windows. A host with its own asset source gives it these for each path that
/// it does not know.
pub use diff::{DiffError, DiffPanes, DiffStep, FileDiff, Revisions, diff_view};
/// The `gpui-kit` that the windows use. The host must use the same version.
pub use gpui_kit;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, Global, Task};
pub use merge_app::AppAssets as Assets;
/// The name and icon of [`Options::identity`].
pub use merge_app::Identity;
/// The key context of the panes of a diff, for the keys that the host binds there.
pub use merge_app::diff_window::PANE_CONTEXT as DIFF_PANE_CONTEXT;
/// The prompts of triad in place of the fallback of GPUI on Linux, which ignores the theme and
/// the keyboard. Other systems keep their own prompts.
pub use merge_app::install_prompts;
/// A length that follows the base size, which is the `font-size` setting. [`init`] gives the base
/// to the theme of `gpui-component`, so it sets the size of each window of the process.
pub use merge_app::scale::{at_base, factor, factor_in, pixels, small_field, window_size};
/// The chip that the triad windows show a change ID or a commit ID on. Its colours are the
/// `color-change-id` and `color-commit-id` settings.
pub use merge_app::short_id_chip as id_chip;
/// The path of a file in a repository as the windows show it: with `\` on Windows.
pub use merge_app::shown_path;
use merge_app::window::Watching;
/// Open a file, such as the settings file, in the default text editor.
pub use merge_app::{EditorError, open_in_editor};
use merge_app::{ExitCode, FileVersions, Finish, FormError};
/// The actions that the keys of triad run in the panes of a diff. They go to the host.
pub use merge_app::{NextDifference, PreviousDifference};
/// The top of a window as in triad: a toolbar with its mark and its buttons, and the title bar
/// that holds it.
pub use merge_app::{
    TITLE_BAR_HEIGHT, titlebar_options,
    toolbar::{ToolButton, frame as toolbar, mark_button},
    window_top,
};
/// The text buttons of the triad windows: one that finishes or writes, and one for all other
/// actions.
pub use merge_app::{default_action as default_button, outlined as button};
/// A segmented control for a choice of one value from a few, and its buttons.
pub use merge_app::{word_segment as segment, word_segments as segments};
use merge_cli::{CliError, Settled};
pub use merge_config::settings::UiLanguage;
use merge_config::settings::{self, Loaded, Problem, Settings, SettingsError};
use merge_session::WindowForm;
pub use merge_view::local_time::LocalOffset;
pub use request::Request;
/// Which ID of a commit an [`id_chip`] shows.
pub use vcs::IdKind;
/// The queue of [`Options::write_queue`].
pub use vcs::{WriteQueue, WriteTurn};

/// How the windows of triad run in the host.
#[derive(Debug, Clone)]
pub struct Options {
    /// The settings file of triad; none for the defaults. Each window reads it when it opens,
    /// but its key bindings and its base size (`font-size`) apply from [`init`]. The theme setting
    /// has no effect.
    pub settings_file: Option<PathBuf>,
    /// The keys in the settings file that belong to the host. The windows report each other key
    /// that they do not know.
    pub host_keys: &'static [&'static str],
    /// The language of the windows; none for the one that the settings file names.
    pub language: Option<UiLanguage>,
    /// The offset from UTC that the windows show times at.
    pub time_offset: LocalOffset,
    /// The text size of the panes of [`diff_view`]; none for the one of the settings file.
    pub diff_font_size: Option<f32>,
    /// The directory of the recovery journals of merges and selections; none for no journal.
    /// [`Options::default`] gives the directory that the `triad-merge` command uses.
    pub journal_dir: Option<PathBuf>,
    /// Whether the windows watch their files for changes that another program makes.
    pub watch_files: bool,
    /// Where each write to a repository waits for its turn; none to write immediately.
    pub write_queue: Option<Arc<dyn WriteQueue>>,
    /// The application that a Linux desktop puts the windows under; none for triad.
    pub identity: Option<Identity>,
}

impl Default for Options {
    /// The settings file of the user, and the language and time offset of the system.
    fn default() -> Self {
        Self {
            settings_file: settings::path(),
            host_keys: &[],
            language: None,
            time_offset: LocalOffset::system(),
            diff_font_size: None,
            journal_dir: merge_session::journal_dir(),
            watch_files: true,
            write_queue: None,
            identity: None,
        }
    }
}

/// What [`open`] needs from [`init`].
#[derive(Clone)]
struct Host {
    settings_file: Option<PathBuf>,
    ignored_keys: &'static [&'static str],
    watching: Watching,
    journal_dir: Option<PathBuf>,
    diff_font_size: Option<f32>,
    write_queue: Option<Arc<dyn WriteQueue>>,
}

impl Global for Host {}

/// Prepare the host for the windows of triad. Call it one time, after `gpui_kit::init`. The
/// menus, the keys and the colours of the theme of the host stay. The `font-size` setting, or its
/// default, sets the text sizes and the corners of the theme in the two modes. The language and
/// the time offset stay fixed for the process, and the text of the `gpui-component` controls
/// takes the language too.
pub fn init(options: Options, cx: &mut App) {
    let Options {
        settings_file,
        host_keys,
        language,
        time_offset,
        diff_font_size,
        journal_dir,
        watch_files,
        write_queue,
        identity,
    } = options;
    if let Some(identity) = identity {
        cx.set_global(identity);
    }
    let (settings, _) = read_settings(settings_file.as_ref(), host_keys);
    let system = sys_locale::get_locale();
    merge_app::set_language(language.unwrap_or(settings.ui_language), system.as_deref());
    merge_app::set_local_offset(time_offset);
    merge_app::init_embedded(&settings.key_bindings, cx);
    merge_app::scale::install(gpui_kit::px(settings.font_size), cx);
    merge_app::install_id_colours(&settings.colours, cx);
    let watching = if watch_files { Watching::On } else { Watching::Off };
    cx.set_global(Host {
        settings_file,
        ignored_keys: host_keys,
        watching,
        journal_dir,
        diff_font_size,
        write_queue,
    });
}

/// The settings in `file`, and the lines of it that have no use. The lines of the host have one.
fn read_settings(file: Option<&PathBuf>, host_keys: &[&str]) -> (Settings, Vec<String>) {
    file.map_or_else(Default::default, |file| {
        let Loaded { settings, errors } = settings::load(file);
        let is_of_host = |error: &SettingsError| {
            matches!(error, SettingsError::Value { problem: Problem::UnknownKey(key), .. }
                if host_keys.contains(&key.as_str()))
        };
        let errors = errors.iter().filter(|error| !is_of_host(error));
        (settings, errors.map(ToString::to_string).collect())
    })
}

/// How a request ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The user finished, and no conflict stays. Also the end of a diff window, of a window that
    /// lists commits or changes, and of a request with nothing to show.
    Done,
    /// The user finished, and conflicts stay.
    Conflicts,
    /// The user closed a merge window without a save, or the host removed a window of the
    /// request.
    Cancelled,
    /// A step failed, such as a save. [`End::problems`] tells why.
    Failed,
}

impl From<ExitCode> for Outcome {
    fn from(code: ExitCode) -> Self {
        match code {
            ExitCode::Resolved => Self::Done,
            ExitCode::Conflicts => Self::Conflicts,
            ExitCode::Cancelled => Self::Cancelled,
            ExitCode::Error => Self::Failed,
        }
    }
}

/// The end of a request. A window can write to the repository before a cancel, so a host
/// reads the repository again after each end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    pub outcome: Outcome,
    /// What the windows report, in order, such as the commits that a converge writes.
    pub reports: Vec<String>,
    /// The problems on the way, in order, such as a file that the resolve refuses.
    pub problems: Vec<String>,
}

/// Why no window opened.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum OpenError {
    #[error("triad_embed::init did not run")]
    NotInitialised,
    /// The window of the request writes files or commits, so [`Request::read_only`] cannot
    /// apply to it.
    #[error("the request writes, so it cannot be read-only")]
    NotReadOnly,
    /// The repository, the revision or the target of the request has a problem.
    #[error(transparent)]
    Request(Box<CliError>),
    /// An input did not load, or the platform refused the window.
    #[error(transparent)]
    Window(Box<FormError>),
}

impl From<CliError> for OpenError {
    fn from(error: CliError) -> Self {
        Self::Request(Box::new(error))
    }
}

impl From<FormError> for OpenError {
    fn from(error: FormError) -> Self {
        Self::Window(Box::new(error))
    }
}

/// Open the window of `request`. Files and repositories load off the UI thread. The task
/// gives the window, or none when the request has nothing to show or opens a window for each
/// file in turn. Keep or detach the task. A drop before the task is done stops the open, closes
/// the window if it is open already, and `on_end` does not run.
///
/// `on_end` runs one time, after the last window of the request closes and its last write is
/// done. A request owns the
/// window that it opens, the windows that open from it, and for [`Request::resolve`] the window
/// of each file. The About window belongs to no request: all windows share one, and it can stay
/// open after the end.
///
/// [`close`] asks a window to close. A host can also remove the window that the task gives
/// (`Window::remove_window`), which asks nothing. A save that the user asked for continues. The
/// windows that opened from it then close, and the request ends with [`Outcome::Cancelled`].
///
/// # Errors
///
/// The task fails with [`OpenError`] when no window opens. `on_end` then does not run.
pub fn open(
    request: Request,
    on_end: impl FnOnce(End, &mut App) + 'static,
    cx: &mut App,
) -> Task<Result<Option<AnyWindowHandle>, OpenError>> {
    let Some(Host { settings_file, ignored_keys, watching, journal_dir, write_queue, .. }) =
        cx.try_global::<Host>().cloned()
    else {
        return Task::ready(Err(OpenError::NotInitialised));
    };
    if request.refuses_read_only() {
        return Task::ready(Err(OpenError::NotReadOnly));
    }
    let settling = cx.background_spawn(async move {
        let (settings, errors) = read_settings(settings_file.as_ref(), ignored_keys);
        let dir = request.dir.clone();
        let ignores_immutable = request.ignores_immutable();
        let window = request.window(&settings);
        merge_cli::prepare(window, settings, errors, dir, write_queue, ignores_immutable)
    });
    cx.spawn(async move |cx| {
        let form = match settling.await? {
            Settled::Window(form) => WindowForm { journal_dir, ..*form },
            Settled::Nothing(report) => {
                let reports = Some(report).filter(|report| !report.is_empty());
                let end = End {
                    outcome: Outcome::Done,
                    reports: reports.into_iter().collect(),
                    problems: Vec::new(),
                };
                cx.update(|cx| on_end(end, cx));
                return Ok(None);
            }
        };
        let (finish, reports) = finish(on_end);
        let report = move |text: &str| reports.borrow_mut().push(text.to_owned());
        claimed(finish, |finish, cx| merge_app::open_form(form, watching, finish, report, cx), cx)
            .await
    })
}

/// Open a read-only diff window on `diff`, whose bytes the host reads. The path is the title of
/// the window. The heading of a side has its title, then the ID of its commit in `revisions`. If each version that exists is an
/// image, the image window opens. The task and `on_end` operate as those of [`open`].
///
/// # Errors
///
/// The task fails with [`OpenError::NotInitialised`] before [`init`], and with
/// [`OpenError::Window`] when a side is a different binary file or has a damaged encoding.
pub fn open_diff(
    diff: FileDiff,
    revisions: Revisions,
    on_end: impl FnOnce(End, &mut App) + 'static,
    cx: &mut App,
) -> Task<Result<Option<AnyWindowHandle>, OpenError>> {
    let Some(Host { settings_file, ignored_keys, write_queue, .. }) =
        cx.try_global::<Host>().cloned()
    else {
        return Task::ready(Err(OpenError::NotInitialised));
    };
    let reading =
        cx.background_spawn(async move { read_settings(settings_file.as_ref(), ignored_keys) });
    cx.spawn(async move |cx| {
        let (settings, errors) = reading.await;
        let FileDiff { path, titles, bytes } = diff;
        let Revisions { root, commits } = revisions;
        let versions = FileVersions { root, commits, path, titles, bytes };
        let (finish, _) = finish(on_end);
        let open = |finish, cx: &mut App| {
            merge_app::open_versions(versions, settings, errors, write_queue, finish, cx)
        };
        claimed(finish, open, cx).await
    })
}

/// Wait for the window that `open` opens. If the task of the host goes before that, the window
/// closes.
async fn claimed(
    finish: Finish,
    open: impl FnOnce(Finish, &mut App) -> Task<Result<Option<AnyWindowHandle>, FormError>>,
    cx: &mut AsyncApp,
) -> Result<Option<AnyWindowHandle>, OpenError> {
    let (claim, opening) = cx.update(|cx| {
        let claim = finish.close_unless_claimed(cx);
        (claim, open(finish, cx))
    });
    let opened = opening.await?;
    // The channel has room for the one message, and its receiver waits for it.
    let _ = claim.try_send(());
    Ok(opened)
}

/// Ask `window`, a window of triad, to close, as its close button does. The window asks about
/// unsaved work, and it stays open while the user keeps the work or a window that it opened
/// is open. The end of the request goes to the `on_end` of [`open`].
///
/// False, and nothing occurs, for a window that triad did not open from a request, for a
/// closed window, and in an update of `window` itself. Thus a host can call it for each window
/// of the application.
pub fn close(window: AnyWindowHandle, cx: &mut App) -> bool {
    merge_app::request_close(window, cx)
}

/// The texts that the windows of one request give, until its end takes them. The callbacks
/// that add them are `Fn`, so they share the list.
type Texts = Rc<RefCell<Vec<String>>>;

/// The end of a request, which gives `on_end` the reports that the caller adds to the list.
fn finish(on_end: impl FnOnce(End, &mut App) + 'static) -> (Finish, Texts) {
    let (reports, problems) = (Texts::default(), Texts::default());
    let on_end = RefCell::new(Some(on_end));
    let (told, listed) = (Rc::clone(&problems), Rc::clone(&reports));
    let finish = Finish::new(move |code, cx| {
        let end = End { outcome: code.into(), reports: listed.take(), problems: problems.take() };
        let on_end = on_end.take();
        if let Some(on_end) = on_end {
            on_end(end, cx);
        }
    })
    .with_problems(move |text| told.borrow_mut().push(text.to_owned()));
    (finish, reports)
}
