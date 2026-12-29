//! A host application with two buttons, which open windows of triad in its own process:
//! `cargo run -p triad-embed --example host -- REPOSITORY`.

use std::path::PathBuf;
use std::process::ExitCode;

use triad_embed::gpui_kit::component::button::Button;
use triad_embed::gpui_kit::component::{Root, h_flex, v_flex};
use triad_embed::gpui_kit::{
    self, App, AppContext as _, Context, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Window, WindowOptions,
};
use triad_embed::{End, Options, Request};

struct Host {
    repository: PathBuf,
    /// How the last request ended.
    status: SharedString,
}

impl Host {
    fn open(&mut self, request: Request, cx: &mut Context<Self>) {
        self.status = "Open".into();
        cx.notify();
        let host = cx.weak_entity();
        let ended = host.clone();
        let opening = triad_embed::open(
            request,
            move |End { outcome, reports, problems }, cx| {
                // A host with a commit graph reads the repository again here.
                let status = format!("{outcome:?} {}", [reports, problems].concat().join(" "));
                Self::show(&ended, status, cx);
            },
            cx,
        );
        cx.spawn(async move |_, cx| {
            if let Err(error) = opening.await {
                cx.update(|cx| Self::show(&host, error.to_string(), cx));
            }
        })
        .detach();
    }

    fn show(host: &gpui_kit::WeakEntity<Self>, status: String, cx: &mut App) {
        // The host window can close first, and then no view shows the status.
        let _ = host.update(cx, |host, cx| {
            host.status = status.into();
            cx.notify();
        });
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let diff = cx.listener(|host, _, _, cx| {
            host.open(Request::changes(&host.repository, None), cx);
        });
        let split = cx.listener(|host, _, _, cx| {
            host.open(Request::split(&host.repository, None), cx);
        });
        v_flex()
            .p_4()
            .gap_4()
            .child(
                h_flex()
                    .gap_2()
                    .child(Button::new("diff").label("Diff").on_click(diff))
                    .child(Button::new("split").label("Split").on_click(split)),
            )
            .child(self.status.clone())
    }
}

fn main() -> ExitCode {
    let Some(repository) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: host REPOSITORY");
        return ExitCode::FAILURE;
    };
    gpui_kit::application().with_assets(triad_embed::Assets).run(move |cx| {
        gpui_kit::init(cx);
        triad_embed::init(Options::default(), cx);
        let opened = cx.open_window(WindowOptions::default(), |window, cx| {
            let host = cx.new(|_| Host { repository, status: "Ready".into() });
            cx.new(|cx| Root::new(host, window, cx))
        });
        cx.spawn(async move |cx| {
            let opened = opened.await;
            cx.update(|cx| match opened {
                Ok(_) => cx.activate(true),
                Err(error) => {
                    eprintln!("host: {error}");
                    cx.quit();
                }
            });
        })
        .detach();
    });
    ExitCode::SUCCESS
}
