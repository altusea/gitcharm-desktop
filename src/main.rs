use std::path::PathBuf;

use gpui::{
    App, AppContext as _, Bounds, QuitMode, TaskExt, TitlebarOptions, WindowBounds, WindowOptions,
    px, size,
};
use gpui_platform::application;

use gitcharm_desktop::app::{self, GitCharmApp};
use gitcharm_desktop::text_input;

fn main() {
    let cli_repos: Vec<PathBuf> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .map(PathBuf::from)
        .collect();

    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            text_input::bind_keys(cx);
            app::bind_app_keys(cx);

            let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1080.0), px(680.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("GitCharm Desktop".into()),
                    ..Default::default()
                }),
                app_id: Some("GitCharmDesktop".into()),
                ..Default::default()
            };
            let repos = cli_repos.clone();
            cx.open_window(options, |_window, cx| {
                cx.new(|cx| GitCharmApp::new(cx, repos))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
