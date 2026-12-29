//! A window form of the command line, run as this process: start the platform, open the
//! window, and exit with the code the window finishes with (spec §6.1).

use std::io::Write as _;
use std::rc::Rc;
use std::time::Instant;

use merge_config::keybind::KeyBindings;
use merge_session::WindowForm;
use merge_view::local_time::LocalOffset;

use crate::assets::AppAssets;
use crate::form::{self, Loaded, Opener, Outlet};
use crate::window::Watching;
use crate::{ExitCode, Finish, strings};

/// Run a window form of the command line until its window finishes. Inputs load before the
/// window opens, so a bad input exits with 3 and a message, and no window shows. With
/// `TRIAD_MEASURE` set, a merge or diff window measures itself from here (DESIGN.md §A6.7).
#[must_use]
pub fn run(mut form: WindowForm) -> ExitCode {
    let started = Instant::now();
    let system = sys_locale::get_locale();
    crate::set_language(form.settings.ui_language, system.as_deref());
    crate::set_local_offset(LocalOffset::system());
    let bindings = std::mem::take(&mut form.settings.key_bindings);
    match form::load(form, Watching::On, Some(started)) {
        Ok(Loaded::Ended(code)) => code,
        Ok(Loaded::Window(open)) => launch(bindings, open),
        Err(error) => report(&error.to_string()),
    }
}

/// Start the platform, open a window and exit the process when the window finishes.
fn launch(bindings: KeyBindings, open: Opener) -> ExitCode {
    gpui_kit::application().with_assets(AppAssets).run(move |cx| {
        gpui_kit::init(cx);
        crate::init_with(&bindings, cx);
        crate::prompt_view::install(cx);
        // The platform's own quit exits with 0 on macOS, so the process exits here instead.
        let finish = Finish::new(|code, _| exit(code)).with_problems(print_problem);
        let opening = open(Outlet { finish, report: Rc::new(print_report) }, cx);
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
                exit(report(&error.to_string()));
            }
            cx.update(|cx| cx.activate(true));
        })
        .detach();
    });
    // Where the platform's loop returns, it ended without a decision.
    ExitCode::Error
}

fn report(message: &str) -> ExitCode {
    eprintln!("{}: {}", strings::PROGRAM, merge_core::unusual::escaped(message));
    ExitCode::Error
}

/// Print a problem of a window on the terminal that started the run.
fn print_problem(problem: &str) {
    eprintln!("{}: {problem}", strings::PROGRAM);
}

/// Print `report` on the terminal that started the run.
fn print_report(report: &str) {
    if let Err(error) = writeln!(std::io::stdout().lock(), "{report}") {
        // A closed pipe loses the report alone: what it reports is written.
        tracing::warn!(%error, "the report could not be printed");
    }
}

fn exit(code: ExitCode) -> ! {
    std::process::exit(i32::from(code as u8))
}
