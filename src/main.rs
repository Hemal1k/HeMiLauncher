// HeMi Launcher – installs the HeMi apps and keeps them up to date (and itself).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod browsers;
mod catalog;
mod eco;
mod github;
mod i18n;
mod jobs;
mod log;
mod look;
mod menu;
mod notify;
mod reg;
mod settings;
mod theme;
mod tray;
mod ui;
mod watch;

use gpui_kit::*;

fn main() {
    log::catch_panics();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // the installer after an installation or a move to another folder: the start with Windows and the path the other
    // HeMi apps know point to this exe
    if args.iter().any(|a| a == "--repair") {
        settings::register();
        settings::fix_autostart();
        return;
    }
    // the installer: "Start with Windows" chosen – only written, the launcher does not start before Finish (it started
    // during the installation, 2026-11-19)
    if args.iter().any(|a| a == "--set-autostart") {
        settings::set_autostart(true);
        return;
    }
    // started with Windows: hidden in the notification area
    let hidden = args.iter().any(|a| a == settings::TRAY);
    // started by another HeMi app ("look for updates now")
    let check = args.iter().any(|a| a == tray::CHECK);

    // started with Windows although switched off in Task Manager (the task does not know it)
    if hidden && !args.iter().any(|a| a == "--autostart") && settings::startup_switched_off() {
        return;
    }
    // the launcher runs already: its window comes up (and looks for updates when asked), this one ends; the second
    // start at sign-in (the task and the Run value both start it) ends quietly
    if !tray::first() {
        if !hidden {
            tray::wake(check);
        }
        return;
    }
    jobs::clean_old();
    notify::self_updated();
    settings::register();
    // the installer: "Start with Windows" chosen
    if args.iter().any(|a| a == "--autostart") {
        settings::set_autostart(true);
    }
    settings::repair_autostart();

    // the icons the components draw (the spinner); without them they stay blank
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            use gpui_kit::component::theme::{Theme, ThemeRegistry};
            // the colors of the components (tooltips, scroll bars): HeMi Light / HeMi Dark, the window itself over Mica
            if ThemeRegistry::global_mut(cx)
                .load_themes_from_str(include_str!("../assets/hemi-theme.json"))
                .is_ok()
            {
                let themes = ThemeRegistry::global(cx).themes();
                if let (Some(light), Some(dark)) =
                    (themes.get("HeMi Light"), themes.get("HeMi Dark"))
                {
                    let (light, dark) = (light.clone(), dark.clone());
                    Theme::update(cx, |t| {
                        t.light_theme = light;
                        t.dark_theme = dark;
                    });
                }
            }
            let options = WindowOptions {
                // Mica on Windows 11 22H2 and newer; older Windows: the plain color of the window (app.rs)
                window_background: if theme::mica() {
                    WindowBackgroundAppearance::MicaBackdrop
                } else {
                    WindowBackgroundAppearance::Opaque
                },
                // nearly square, as other apps open (the user, 2026-12-17): the height is then fitted to the cards
                // (app.rs, fit_height)
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(800.0), px(700.0)),
                    cx,
                ))),
                window_min_size: Some(size(px(640.0), px(480.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("HeMi Launcher".into()),
                    ..Default::default()
                }),
                app_id: Some("HeMiLauncher".into()),
                // started with Windows: hidden in the notification area
                show: !hidden,
                focus: !hidden,
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| app::LauncherApp::new(hidden, window, cx))
            })
            .detach();
        });
}
