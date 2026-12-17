//! The window of HeMi Launcher: the HeMi apps in cards (install, update, open, what's new, uninstall), the new version of
//! the launcher itself on top, the settings and About – laid out like HeMiPix and HeMiUnlocker (a large title, small
//! semibold section headers, cards with a frame). The work runs on other threads (watch.rs); the window only shows it.

use crate::catalog::{self, APPS, AppInfo, Installed, Kind, LAUNCHER};
use crate::i18n::{self, tr};
use crate::settings::{self, Settings};
use crate::theme::{self, Color32, Palette, fonts, glyph};
use crate::tray::{self, Event};
use crate::ui::{self, Btn, Tone, card, row, section, text};
use crate::watch::{self, Ctx, Phase, State};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const CONTACT: &str = "https://github.com/Hemal1k/HeMiLauncher/issues";
const RELEASES: &str = "https://github.com/Hemal1k/HeMiLauncher/releases";
const PROJECT: &str = "https://github.com/Hemal1k/HeMiLauncher";
const SITE: &str = "https://hemal1k.github.io";

/// The side padding of the pages.
const PAD: f32 = 28.0;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Apps,
    Notes(&'static str),
    Settings,
}

#[derive(Clone)]
enum Action {
    /// The theme or the language changed.
    SetLook(crate::look::Look),
    Go(Page),
    Check,
    Install(&'static str),
    UpdateAll,
    UpdateSelf,
    Open(&'static str),
    Uninstall(&'static str),
    InstallPortable(&'static str),
    /// Portable for the first time: asks where to save it, then downloads it there.
    PickAndInstallPortable(&'static str),
    RemovePortable(&'static str),
    PickPortableDir,
    ClearPortableDir,
    Url(String),
    Licences,
    Set(Settings),
    Autostart(bool),
    DismissToast,
    /// the notes of a new version unfolded or folded in its card
    ToggleNotes(&'static str),
    /// HeMiTube: the guide opened in this browser (index into browsers::found)
    AddToBrowser(usize),
    /// the list of browsers under "Add to browser" opened or closed
    BrowserMenu(bool),
    /// the newest log in its program (by Explorer)
    OpenLog,
    /// %AppData%\HeMi\HeMiLauncher in Explorer
    OpenSettingsFolder,
    /// A combo box of the settings opened or closed (0 the theme, 1 the language, 2 how often).
    Dropdown(Option<u8>),
}

struct Toast {
    text: String,
    tone: Tone,
    until: Instant,
}

pub struct LauncherApp {
    c: Ctx,
    now: Sender<()>,
    events: Receiver<Event>,
    /// The open menu of the icon in the notification area.
    tray_menu: Option<WindowHandle<crate::menu::TrayMenu>>,
    page: Page,
    p: Palette,
    source: theme::Source,
    theme_checked: Instant,
    hwnd: isize,
    /// The theme and the language chosen in the settings.
    look: crate::look::Look,
    icons: HashMap<&'static str, Arc<RenderImage>>,
    /// The GitHub mark in the color of the text (made again when the color changes).
    github: (Color32, Arc<RenderImage>),
    /// What is installed (read from the registry again every few seconds and after each job).
    installed: HashMap<&'static str, Option<Installed>>,
    /// The portable versions in the chosen folder.
    portable: HashMap<&'static str, Option<catalog::Portable>>,
    installed_read: Instant,
    autostart: bool,
    toast: Option<Toast>,
    /// the cards whose notes of the new version are unfolded
    notes_open: std::collections::HashSet<&'static str>,
    /// The height of the window fitted to the cards (fit_height): the height asked for, the looks it has not come yet,
    /// and off for good once the user changed the size.
    fit_h: Option<f32>,
    fit_wait: u32,
    fit_off: bool,
    shown_looks: u32,
    /// When the window last asked the watcher to look for updates.
    asked: Option<Instant>,
    /// The language the texts were drawn in (another HeMi app may switch it).
    language: u8,
    dropdown: Option<u8>,
    browser_menu: bool,
    scroll: ScrollHandle,
    focus: FocusHandle,
}

impl LauncherApp {
    pub fn new(hidden: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut look = crate::look::Look::load();
        look.language = crate::i18n::start_shared(look.language);
        crate::i18n::watch_shared();
        // the browsers' data folders (for "HeMiTube already in a browser") found while the window opens
        std::thread::spawn(crate::browsers::warm);
        let source = theme::read_source(look.theme);
        let p = theme::palette(&source);
        let hwnd = window_hwnd(window);
        // a window made hidden keeps no size of its own (GPUI sets it when shown): placed here, to come up right
        if hidden {
            place_window(hwnd, 800.0, 700.0);
        }
        theme::style_window(hwnd, &p);
        apply_component_theme(&p, cx);
        let c = Ctx {
            state: Arc::new(Mutex::new(State::default())),
            settings: Arc::new(Mutex::new(Settings::load())),
        };
        let (events_tx, events) = channel();
        tray::start(hwnd, events_tx, &watch::tip(0));
        // the right click on the icon: the menu at once (not with the next look at the threads)
        let menus = tray::menu_requests();
        cx.spawn(async move |this, cx| {
            while let Ok(at) = menus.recv().await {
                let Ok(opening) = this.update(cx, |app, cx| {
                    if let Some(old) = app.tray_menu.take() {
                        let _ = old.update(cx, |_, window, _| window.remove_window());
                    }
                    crate::menu::open(at, app.p, cx)
                }) else {
                    break;
                };
                let menu = opening.await.ok();
                if this.update(cx, |app, _| app.tray_menu = menu).is_err() {
                    break;
                }
            }
        })
        .detach();
        let (now, now_rx) = channel();
        watch::start(c.clone(), now_rx);
        crate::eco::follow_window();
        let icons = APPS
            .iter()
            .chain(std::iter::once(&LAUNCHER))
            .filter_map(|a| Some((a.id, image_of(a.icon, 64, 64, None)?)))
            .collect();
        let github = (
            p.text,
            image_of(
                include_bytes!("../assets/github-64.rgba"),
                64,
                64,
                Some(p.text),
            )
            .unwrap_or_else(|| Arc::new(RenderImage::new(smallvec::SmallVec::new()))),
        );
        // the × hides the window into the notification area (when set so); Quit of the icon really closes it
        let settings = c.settings.clone();
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let tray_on_close = settings.lock().unwrap().tray_on_close;
            if tray_on_close && !tray::QUITTING.load(Ordering::Relaxed) {
                tray::hide_main();
                let _ = this.update(cx, |app, cx| {
                    app.page = Page::Apps;
                    app.dropdown = None;
                    cx.notify();
                });
                false
            } else {
                tray::remove();
                true
            }
        });
        // the threads, the icon, the language and the theme: looked at often while something runs, else seldom
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(fast) = this.update_in(cx, |app, window, cx| app.tick(window, cx)) else {
                    break;
                };
                let wait = if fast { 80 } else { 400 };
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut app = LauncherApp {
            c,
            now,
            events,
            tray_menu: None,
            page: Page::Apps,
            p,
            source,
            theme_checked: Instant::now(),
            hwnd,
            language: look.language,
            look,
            icons,
            github,
            installed: HashMap::new(),
            portable: HashMap::new(),
            installed_read: Instant::now(),
            autostart: settings::autostart(),
            toast: None,
            notes_open: Default::default(),
            fit_h: None,
            fit_wait: 0,
            fit_off: false,
            shown_looks: 0,
            asked: None,
            dropdown: None,
            browser_menu: false,
            scroll: ScrollHandle::new(),
            focus,
        };
        app.read_installed();
        app
    }

    /// One look at what changed; true while a check or a job runs (then the next look comes soon).
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut changed = watch::DIRTY.swap(false, Ordering::Relaxed);
        changed |= self.poll(cx);
        // another HeMi app switched the shared language: this app's setting follows it
        if self.look.language != crate::i18n::choice() {
            self.look.language = crate::i18n::choice();
            let _ = self.look.save();
        }
        if self.language != self.look.language {
            self.language = self.look.language;
            changed = true;
        }
        changed |= self.follow_theme(cx);
        let (busy, checking) = {
            let s = self.c.state.lock().unwrap();
            (!s.busy.is_empty(), s.checking)
        };
        // the cards as they are, without a toast under them or the notes of a version unfolded
        if self.page == Page::Apps && self.toast.is_none() && self.notes_open.is_empty() {
            self.fit_height(window);
        }
        if changed || busy || checking {
            cx.notify();
        }
        busy || checking
    }

    fn read_installed(&mut self) {
        self.installed = APPS.iter().map(|a| (a.id, catalog::installed(a))).collect();
        let s = self.c.settings.lock().unwrap().clone();
        self.portable = APPS
            .iter()
            .map(|a| (a.id, catalog::portable(a, &s.portable_for(a.id))))
            .collect();
        self.installed_read = Instant::now();
    }

    fn toast(&mut self, text: impl Into<String>, tone: Tone) {
        self.toast = Some(Toast {
            text: text.into(),
            tone,
            until: Instant::now() + Duration::from_secs(6),
        });
    }

    /// Light / dark or the accent colour changed (in Windows or in the settings): the new colours at once.
    fn follow_theme(&mut self, cx: &mut Context<Self>) -> bool {
        if self.theme_checked.elapsed() < Duration::from_secs(2) {
            return false;
        }
        self.theme_checked = Instant::now();
        let source = theme::read_source(self.look.theme);
        if source == self.source {
            return false;
        }
        self.source = source;
        self.p = theme::palette(&source);
        theme::style_window(self.hwnd, &self.p);
        apply_component_theme(&self.p, cx);
        if self.github.0 != self.p.text
            && let Some(img) = image_of(
                include_bytes!("../assets/github-64.rgba"),
                64,
                64,
                Some(self.p.text),
            )
        {
            self.github = (self.p.text, img);
        }
        true
    }

    /// The messages of the icon and of the threads; true when something changed.
    fn poll(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        while let Ok(e) = self.events.try_recv() {
            changed = true;
            match e {
                // the window opened: it looks for updates at once (the user, 2026-12-09), not more often than every
                // two minutes (GitHub allows 60 questions an hour)
                Event::Open => {
                    let auto = self.c.settings.lock().unwrap().auto_check;
                    if auto
                        && self
                            .asked
                            .is_none_or(|t| t.elapsed() > Duration::from_secs(120))
                    {
                        self.asked = Some(Instant::now());
                        let _ = self.now.send(());
                    }
                }
                // from the menu of the icon (or a second start with the check): not twice with the opening above
                Event::Check => {
                    if self
                        .asked
                        .is_none_or(|t| t.elapsed() > Duration::from_secs(2))
                    {
                        self.asked = Some(Instant::now());
                        let _ = self.now.send(());
                    }
                }
                Event::Quit => {
                    tray::remove();
                    cx.quit();
                }
            }
        }
        let messages: Vec<(String, bool)> =
            std::mem::take(&mut self.c.state.lock().unwrap().messages);
        for (text, ok) in messages {
            changed = true;
            self.toast(text, if ok { Tone::Success } else { Tone::Critical });
            self.read_installed();
        }
        if self.installed_read.elapsed() > Duration::from_secs(3) {
            let before = (self.installed.clone(), self.portable.clone());
            self.read_installed();
            changed |= before != (self.installed.clone(), self.portable.clone());
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|t| Instant::now() > t.until)
        {
            self.toast = None;
            changed = true;
        }
        changed
    }

    /// A click that does `a`.
    fn on(cx: &Context<Self>, a: Action) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
            this.act(vec![a.clone()], window, cx)
        })
    }

    // ------------------------------------------------------------------ the pages

    fn header(&self, st: &State, cx: &Context<Self>) -> Div {
        let p = self.p;
        let title = match self.page {
            Page::Apps => "HeMi Launcher".to_string(),
            Page::Notes(id) => format!("{} {}", tr("What's new –", "Co je nového –"), name_of(id)),
            Page::Settings => tr("Settings", "Nastavení").into(),
        };
        row(40.0)
            .gap(px(4.0))
            .when(self.page != Page::Apps, |d| {
                d.child(
                    Btn::new("back", "")
                        .icon(glyph::BACK)
                        .subtle()
                        .render(&p, Self::on(cx, Action::Go(Page::Apps))),
                )
            })
            .child(ui::title(title, p.text).flex_1().min_w_0().truncate())
            .when(self.page == Page::Apps, |d| {
                d
                    // the state and "Update all" are in the summary card on top of the apps
                    .when(st.checking, |d| d.child(ui::spinner(&p, 14.0)))
                    .child(
                        Btn::new("check", "")
                            .icon(glyph::REFRESH)
                            .subtle()
                            .enabled(!st.checking)
                            .tip(tr("Check for updates", "Zkontrolovat aktualizace"))
                            .render(&p, Self::on(cx, Action::Check)),
                    )
                    // all HeMi apps on the web
                    .child(
                        Btn::new("web", "")
                            .subtle()
                            .content(web_icon(p.text))
                            .tip("hemal1k.github.io")
                            .render(&p, Self::on(cx, Action::Url(SITE.into()))),
                    )
                    // the settings and About on one page
                    .child(
                        Btn::new("settings", "")
                            .icon(glyph::SETTINGS)
                            .subtle()
                            .tip(tr("Settings", "Nastavení"))
                            .render(&p, Self::on(cx, Action::Go(Page::Settings))),
                    )
            })
    }

    /// The version on this PC: installed, else portable.
    fn current(&self, id: &str) -> Option<String> {
        match (self.installed.get(id), self.portable.get(id)) {
            (Some(Some(i)), _) => Some(i.version.clone()),
            (_, Some(Some(p))) => Some(p.version.clone()),
            _ => None,
        }
    }

    /// The apps on this PC (installed or portable) with a newer version (not the launcher).
    fn app_updates(&self, st: &State) -> Vec<&'static str> {
        APPS.iter()
            .filter(|a| {
                let Some(v) = self.current(a.id) else {
                    return false;
                };
                st.releases
                    .get(a.id)
                    .is_some_and(|r| catalog::newer(&r.version, &v))
            })
            .map(|a| a.id)
            .collect()
    }

    fn icon(&self, id: &str, size: f32) -> Div {
        let d = div().size(px(size)).flex_none();
        match self.icons.get(id) {
            Some(i) => d.child(img(i.clone()).size(px(size))),
            None => d,
        }
    }

    /// A new version of the launcher itself.
    fn launcher_bar(&self, st: &State, cx: &Context<Self>) -> Option<Div> {
        let p = self.p;
        let r = st.releases.get(LAUNCHER.id)?;
        if !catalog::newer(&r.version, env!("CARGO_PKG_VERSION")) {
            return None;
        }
        let right = match st.busy.get(LAUNCHER.id) {
            Some(phase) => phase_el(&p, phase),
            None => div().child(
                Btn::new("update-self", tr("Update", "Aktualizovat"))
                    .accent()
                    .render(&p, Self::on(cx, Action::UpdateSelf)),
            ),
        };
        Some(
            card(&p)
                .bg(p.info_bg)
                .mb(px(8.0))
                .child(
                    row(44.0)
                        .child(self.icon(LAUNCHER.id, 32.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .child(ui::semibold(
                                    format!(
                                        "{} {}",
                                        tr(
                                            "HeMi Launcher – a new version",
                                            "HeMi Launcher – nová verze"
                                        ),
                                        r.version
                                    ),
                                    14.0,
                                    p.text,
                                ))
                                .child(text(
                                    tr(
                                        "It restarts after the update.",
                                        "Po aktualizaci se znovu spustí.",
                                    ),
                                    12.0,
                                    p.text2,
                                )),
                        )
                        .child(
                            right
                                .flex_none()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0)),
                        ),
                )
                .child(div().pt(px(4.0)).child(self.notes_fold(LAUNCHER.id, r, cx))),
        )
    }

    fn apps_page(&self, st: &State, wide: bool, cx: &Context<Self>) -> Div {
        let p = self.p;
        // the state of the updates with "Update all" on the very top (the user, 2026-12-17), then a new launcher
        let mut page = div()
            .w_full()
            .flex()
            .flex_col()
            .child(self.summary(st, cx).mb(px(14.0)));
        if let Some(bar) = self.launcher_bar(st, cx) {
            page = page.child(bar);
        }
        // only when the check failed (no internet, GitHub limits…)
        if let Some(e) = st.check_error.as_ref().filter(|_| !st.checking) {
            page = page.child(
                ui::info_bar(
                    &p,
                    Tone::Caution,
                    &format!(
                        "{} – {}",
                        tr(
                            "Could not check for updates",
                            "Aktualizace se nepodařilo zkontrolovat"
                        ),
                        short(e)
                    ),
                )
                .mb(px(4.0)),
            );
        }
        // the apps of Windows first, HeMiTube (an extension for the browser) on the last place
        let mut apps: Vec<&'static AppInfo> =
            APPS.iter().filter(|a| a.kind != Kind::Extension).collect();
        apps.extend(APPS.iter().filter(|a| a.kind == Kind::Extension));
        // the overview (the user, 2026-12-17: for the squarer window): the apps on this PC and the others, one row each
        let (here, more): (Vec<&AppInfo>, Vec<&AppInfo>) =
            apps.into_iter().partition(|a| self.current(a.id).is_some());
        if !here.is_empty() {
            page = page
                .child(section(&p, tr("On this PC", "Na tomto PC")))
                .children(here.iter().map(|a| self.app_row(a, st, wide, cx)))
                .child(div().h(px(6.0)));
        }
        if !more.is_empty() {
            page = page
                .child(section(&p, tr("More apps", "Další aplikace")))
                .children(more.iter().map(|a| self.app_row(a, st, wide, cx)));
        }
        page
    }

    /// What an app is on this PC and what GitHub has of it.
    fn card_info<'a>(&self, a: &'static AppInfo, st: &'a State) -> CardInfo<'a> {
        let installed = self.installed.get(a.id).cloned().flatten();
        // the portable version counts only when the app is not installed
        let portable = if installed.is_none() {
            self.portable.get(a.id).cloned().flatten()
        } else {
            None
        };
        let have = installed
            .as_ref()
            .map(|i| i.version.clone())
            .or_else(|| portable.as_ref().map(|p| p.version.clone()));
        let release = st.releases.get(a.id);
        // HeMiMizer: Install + Portable, or only Download while its latest release has no installer
        let kind = a.kind_for(release);
        let update = match (&have, release) {
            (Some(v), Some(r)) => catalog::newer(&r.version, v),
            _ => false,
        };
        // the extension already loaded in a browser: no "Add to browser" then
        let in_browser = kind == Kind::Extension
            && portable.is_some()
            && crate::browsers::loaded(&catalog::extension_base().join(a.id));
        CardInfo {
            installed,
            portable,
            have,
            release,
            kind,
            update,
            in_browser,
        }
    }

    /// "Installed · up to date": where it is on this PC and the state of its updates, in two colours.
    fn who_line(&self, i: &CardInfo) -> Div {
        let p = self.p;
        let who = match (&i.installed, &i.portable) {
            (Some(inst), _) if inst.all_users => tr(
                "Installed for all users",
                "Nainstalováno pro všechny uživatele",
            ),
            (Some(_), _) => tr("Installed", "Nainstalováno"),
            (None, Some(_)) if i.in_browser => tr("In the browser", "V prohlížeči"),
            (None, Some(_)) if i.kind == Kind::Extension => tr("Unpacked", "Rozbaleno"),
            (None, Some(_)) => "Portable",
            _ if i.kind == Kind::Extension => tr("Browser extension", "Rozšíření prohlížeče"),
            _ if i.kind == Kind::Tool => tr(
                "One program, no installation",
                "Jeden program, bez instalace",
            ),
            _ => tr("Not installed", "Nenainstalováno"),
        };
        // the state of its updates, right in the card
        let (state, color) = if i.have.is_some() && i.update {
            (tr("A new version", "Nová verze"), p.accent_text)
        } else if i.have.is_some() && i.release.is_some() {
            (tr("up to date", "aktuální"), p.success)
        } else {
            ("", p.text3)
        };
        div()
            .flex()
            .flex_row()
            .min_w_0()
            .child(ui::line(who, 12.0, p.text3))
            .when(!state.is_empty(), |d| {
                d.child(text(" · ", 12.0, p.text3).flex_none())
                    .child(ui::line(state, 12.0, color))
            })
    }

    /// The version on this PC (or "this → the new one"), else the one on GitHub.
    fn version_text(&self, i: &CardInfo) -> (String, Color32) {
        let p = self.p;
        match (&i.have, i.release) {
            (Some(v), Some(r)) if i.update => (format!("{v} → {}", r.version), p.accent_text),
            (Some(v), _) => (v.clone(), p.text2),
            (None, Some(r)) => (r.version.clone(), p.text3),
            (None, None) => (String::new(), p.text3),
        }
    }

    /// The main buttons of an app (install / portable / update / open / add to browser), left to right.
    fn main_buttons(&self, a: &'static AppInfo, i: &CardInfo, cx: &Context<Self>) -> Div {
        let p = self.p;
        let id = a.id;
        let key = |what: &str| SharedString::from(format!("{what}-{id}"));
        let mut out = div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0));
        if i.portable.is_some() && i.kind == Kind::App {
            // only the portable version on this PC: Install stays, the Portable button becomes Open (or Update)
            let install = Btn::new(key("install"), tr("Install", "Nainstalovat"))
                .enabled(i.release.is_some())
                .tip(tr(
                    "Installs it on this PC; the portable version stays where it is",
                    "Nainstaluje ji do PC; portable verze zůstane, kde je",
                ));
            let install = if i.update { install } else { install.accent() };
            out = out.child(install.render(&p, Self::on(cx, Action::Install(id))));
            out = out.child(if i.update {
                Btn::new(key("update"), tr("Update", "Aktualizovat"))
                    .accent()
                    .tip(tr(
                        "Updates the portable version",
                        "Aktualizuje portable verzi",
                    ))
                    .render(&p, Self::on(cx, Action::InstallPortable(id)))
            } else {
                Btn::new(key("open"), tr("Open", "Otevřít"))
                    .tip(tr("Starts the portable version", "Spustí portable verzi"))
                    .render(&p, Self::on(cx, Action::Open(id)))
            });
        } else if i.have.is_some() && i.update {
            let act = if i.portable.is_some() {
                Action::InstallPortable(id)
            } else {
                Action::Install(id)
            };
            out = out.child(
                Btn::new(key("update"), tr("Update", "Aktualizovat"))
                    .accent()
                    .render(&p, Self::on(cx, act)),
            );
        } else if i.have.is_some() && i.kind == Kind::Extension && i.in_browser {
            // loaded in a browser already: only the icons on the right
        } else if i.have.is_some() && i.kind == Kind::Extension {
            // the browser: one found – the guide opens there; more – a list to pick from
            let browsers = crate::browsers::found();
            let act = if browsers.len() == 1 {
                Action::AddToBrowser(0)
            } else {
                Action::BrowserMenu(!self.browser_menu)
            };
            let mut wrap = div().relative().child(
                Btn::new(key("browser"), tr("Add to browser", "Přidat do prohlížeče"))
                    .accent()
                    .enabled(!browsers.is_empty())
                    .tip(tr(
                        "Opens a short guide in the browser: its extensions page and this folder to copy",
                        "Otevře v prohlížeči krátký návod: jeho stránku rozšíření a tuto složku ke zkopírování",
                    ))
                    .render(&p, Self::on(cx, act)),
            );
            if self.browser_menu && browsers.len() > 1 {
                let list = div()
                    .id("browsers")
                    .occlude()
                    .min_w(px(180.0))
                    .mt(px(4.0))
                    .p(px(4.0))
                    .rounded(px(ui::CARD_RADIUS))
                    .bg(p.dialog)
                    .border_1()
                    .border_color(p.card_stroke)
                    .shadow_lg()
                    .on_mouse_down_out(cx.listener(|this: &mut Self, _: &MouseDownEvent, _, cx| {
                        this.browser_menu = false;
                        cx.notify();
                    }))
                    .children(browsers.iter().enumerate().map(|(n, b)| {
                        div()
                            .id(SharedString::from(format!("browser-{n}")))
                            .h(px(34.0))
                            .px(px(14.0))
                            .flex()
                            .items_center()
                            .rounded(px(ui::CONTROL_RADIUS))
                            .hover(move |s| s.bg(p.subtle_hover))
                            .child(text(b.name, 14.0, p.text))
                            .on_click(cx.listener(
                                move |this: &mut Self, _: &ClickEvent, window, cx| {
                                    this.act(
                                        vec![Action::BrowserMenu(false), Action::AddToBrowser(n)],
                                        window,
                                        cx,
                                    )
                                },
                            ))
                    }));
                wrap =
                    wrap.child(deferred(anchored().snap_to_window().child(list)).with_priority(1));
            }
            out = out.child(wrap);
        } else if i.have.is_some() {
            out = out.child(
                Btn::new(key("open"), tr("Open", "Otevřít"))
                    .render(&p, Self::on(cx, Action::Open(id))),
            );
        } else if i.kind == Kind::Extension {
            out = out.child(
                Btn::new(key("download"), tr("Download", "Stáhnout"))
                    .accent()
                    .enabled(i.release.is_some())
                    .tip(tr(
                        r"Unpacks the extension into %AppData%\HeMi\HeMiTube; the browser then loads it (Load unpacked)",
                        r"Rozbalí rozšíření do %AppData%\HeMi\HeMiTube; prohlížeč ho pak načte (Načíst rozbalené)",
                    ))
                    .render(&p, Self::on(cx, Action::Install(id))),
            );
        } else if i.kind == Kind::Tool {
            // HeMiMizer while its latest release has no installer: the program alone
            out = out.child(
                Btn::new(key("download"), tr("Download", "Stáhnout"))
                    .accent()
                    .enabled(i.release.is_some())
                    .tip(tr(
                        "Saves the program to the Downloads folder – best copied to a USB drive",
                        "Uloží program do složky Stažené soubory – nejlépe ho zkopíruj na USB disk",
                    ))
                    .render(&p, Self::on(cx, Action::Install(id))),
            );
        } else {
            out = out.child(
                Btn::new(key("install"), tr("Install", "Nainstalovat"))
                    .accent()
                    .enabled(i.release.is_some())
                    .render(&p, Self::on(cx, Action::Install(id))),
            );
            let tip = if a.plain_exe {
                // HeMiMizer: the one exe, e.g. to copy to a USB drive for a fresh Windows
                tr(
                    "Saves the program to the Downloads folder (or the folder set in Settings) – also good to copy to a USB drive",
                    "Uloží program do složky Stažené soubory (nebo do složky z Nastavení) – hodí se i zkopírovat na USB disk",
                )
            } else {
                tr(
                    "Saves the portable version to the Downloads folder (or the folder set in Settings)",
                    "Uloží portable verzi do složky Stažené soubory (nebo do složky z Nastavení)",
                )
            };
            out = out.child(
                Btn::new(key("portable"), "Portable")
                    .enabled(i.release.is_some())
                    .tip(tip)
                    .render(&p, Self::on(cx, Action::PickAndInstallPortable(id))),
            );
        }
        out
    }

    /// The small buttons of an app (what's new, folder, GitHub, remove), left to right.
    fn icon_buttons(&self, a: &'static AppInfo, i: &CardInfo, cx: &Context<Self>) -> Div {
        let p = self.p;
        let id = a.id;
        let key = |what: &str| SharedString::from(format!("{what}-{id}"));
        div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .when(i.release.is_some(), |d| {
                d.child(
                    Btn::new(key("notes"), "")
                        .icon(glyph::NOTES)
                        .subtle()
                        .tip(tr("What's new", "Co je nového"))
                        .render(&p, Self::on(cx, Action::Go(Page::Notes(id)))),
                )
            })
            // the extension: its folder as an icon (a text button did not fit next to "Add to browser")
            .when(i.kind == Kind::Extension && i.have.is_some(), |d| {
                d.child(
                    Btn::new(key("folder"), "")
                        .icon(glyph::FOLDER)
                        .subtle()
                        .tip(tr(
                            "Show folder – the browser loads it as an unpacked extension",
                            "Zobrazit složku – prohlížeč ji načte jako rozbalené rozšíření",
                        ))
                        .render(&p, Self::on(cx, Action::Open(id))),
                )
            })
            .child(
                Btn::new(key("github"), "")
                    .subtle()
                    .content(img(self.github.1.clone()).size(px(16.0)))
                    .tip("GitHub")
                    .render(
                        &p,
                        Self::on(cx, Action::Url(format!("https://github.com/Hemal1k/{id}"))),
                    ),
            )
            .when(i.portable.is_some(), |d| {
                d.child(
                    Btn::new(key("remove"), "")
                        .icon(glyph::DELETE)
                        .subtle()
                        .tip(match i.kind {
                            Kind::Extension => tr(
                                "Remove the unpacked extension (remove it in the browser too)",
                                "Odstranit rozbalené rozšíření (odeber ho i v prohlížeči)",
                            ),
                            _ => tr("Remove the portable version", "Odstranit portable verzi"),
                        })
                        .render(&p, Self::on(cx, Action::RemovePortable(id))),
                )
            })
            .when(i.installed.is_some(), |d| {
                d.child(
                    Btn::new(key("uninstall"), "")
                        .icon(glyph::DELETE)
                        .subtle()
                        .tip(tr("Uninstall", "Odinstalovat"))
                        .render(&p, Self::on(cx, Action::Uninstall(id))),
                )
            })
    }

    /// One app as a row: icon, name with the version, where it is, what it does; the buttons on the right (under it
    /// in a narrow window).
    fn app_row(&self, a: &'static AppInfo, st: &State, wide: bool, cx: &Context<Self>) -> Div {
        let p = self.p;
        let i = self.card_info(a, st);
        let busy = st.busy.get(a.id);
        let (version, vcolor) = self.version_text(&i);
        let (what, wcolor) = match st.errors.get(a.id) {
            Some(e) => (short(e), p.critical),
            None => (a.line().to_string(), p.text2),
        };
        let texts = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_baseline()
                    .gap(px(8.0))
                    .min_w_0()
                    .child(ui::semibold(a.name, 15.0, p.text).flex_none())
                    .child(ui::line(version, 12.0, vcolor)),
            )
            .child(self.who_line(&i))
            .child(ui::line(what, 13.0, wcolor));
        let buttons = || -> Div {
            match busy {
                Some(phase) => phase_el(&p, phase),
                None => div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(self.main_buttons(a, &i, cx))
                    .child(self.icon_buttons(a, &i, cx)),
            }
        };
        let frame = card(&p)
            .py(px(12.0))
            .mb(px(8.0))
            .when(i.update, |d| d.border_color(p.accent));
        let top = row(58.0)
            .gap(px(12.0))
            .child(self.icon(a.id, 40.0))
            .child(texts);
        let mut out = if wide {
            frame.child(top.child(buttons().flex_none()))
        } else {
            frame.child(top).child(
                div()
                    .pt(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .min_h(px(32.0))
                    .child(match busy {
                        Some(phase) => phase_el(&p, phase),
                        None => self.main_buttons(a, &i, cx),
                    })
                    .when(busy.is_none(), |d| d.child(self.icon_buttons(a, &i, cx))),
            )
        };
        if let (true, Some(rel)) = (i.have.is_some() && i.update, i.release) {
            out = out.child(div().pt(px(6.0)).child(self.notes_fold(a.id, rel, cx)));
        }
        out
    }

    /// The summary on top of the overview: everything up to date or how many new versions, with "Update all".
    fn summary(&self, st: &State, cx: &Context<Self>) -> Div {
        let p = self.p;
        let ups = self.app_updates(st);
        let me = launcher_newer(st);
        let any = !ups.is_empty() || me;
        let (sign, color) = if any {
            (glyph::REFRESH, p.accent_text)
        } else {
            (glyph::COMPLETED, p.success)
        };
        let title = if any {
            format!(
                "{} {}",
                tr("New versions:", "Nové verze:"),
                ups.len() + usize::from(me)
            )
        } else {
            tr("Everything is up to date", "Vše je aktuální").to_string()
        };
        let when = if st.checking {
            tr("Checking…", "Kontroluji…").to_string()
        } else {
            st.checked.map(ago).unwrap_or_default()
        };
        card(&p)
            .pl(px(18.0))
            .pr(px(16.0))
            .py(px(14.0))
            .when(any, |d| d.border_color(p.accent))
            .child(
                row(44.0)
                    .gap(px(12.0))
                    .child(ui::glyph_el(sign, 22.0, color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(ui::semibold(title, 16.0, p.text))
                            .child(text(when, 12.0, p.text3)),
                    )
                    .when(any, |d| {
                        d.child(
                            Btn::new("update-all", tr("Update all", "Aktualizovat vše"))
                                .accent()
                                .enabled(st.busy.is_empty())
                                .render(&p, Self::on(cx, Action::UpdateAll)),
                        )
                    }),
            )
    }

    /// Under an update: "What's new in X" that unfolds the notes of the release right there.
    fn notes_fold(&self, id: &'static str, r: &crate::github::Release, cx: &Context<Self>) -> Div {
        let p = self.p;
        let open = self.notes_open.contains(id);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(SharedString::from(format!("fold-{id}")))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .child(ui::glyph_el(
                        if open {
                            glyph::CHEVRON_DOWN
                        } else {
                            glyph::CHEVRON_RIGHT
                        },
                        10.0,
                        p.accent_text,
                    ))
                    .child(text(
                        format!(
                            "{} {}",
                            tr("What's new in", "Co je nového ve verzi"),
                            r.version
                        ),
                        13.0,
                        p.accent_text,
                    ))
                    .on_click(Self::on(cx, Action::ToggleNotes(id))),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .mt(px(4.0))
                        .bg(p.bg)
                        .rounded(px(ui::CONTROL_RADIUS))
                        .px(px(10.0))
                        .py(px(8.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("notes-{id}")))
                                .max_h(px(220.0))
                                .overflow_y_scrollbar()
                                .child(notes_body(&p, &r.notes).gap(px(3.0))),
                        ),
                )
            })
    }

    fn notes_page(&self, id: &'static str, st: &State, cx: &Context<Self>) -> Div {
        let p = self.p;
        let Some(r) = st.releases.get(id) else {
            return div().child(text(tr("Not known yet.", "Zatím neznámé."), 14.0, p.text2));
        };
        // the page of the release (only a link to the HeMi projects is kept), else the releases of the project
        let page = if r.page.is_empty() {
            format!("https://github.com/Hemal1k/{id}/releases")
        } else {
            r.page.clone()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                row(32.0)
                    .child(ui::semibold(
                        format!("{} {}", tr("Version", "Verze"), r.version),
                        14.0,
                        p.text,
                    ))
                    .child(text(i18n::date(&r.date), 13.0, p.text2).flex_1())
                    .child(
                        Btn::new("on-github", tr("On GitHub", "Na GitHubu"))
                            .icon(glyph::GLOBE)
                            .render(&p, Self::on(cx, Action::Url(page))),
                    ),
            )
            .child(card(&p).child(notes_body(&p, &r.notes).gap(px(4.0))))
    }

    /// A row of a settings card with a toggle switch.
    fn switch(
        &self,
        id: &'static str,
        title: &str,
        on: bool,
        act: Action,
        cx: &Context<Self>,
    ) -> Div {
        ui::toggle_row(
            id,
            &self.p,
            title,
            None,
            on,
            (tr("On", "Zapnuto"), tr("Off", "Vypnuto")),
            Self::on(cx, act),
        )
    }

    /// A row of a settings card with a combo box (`which`: the number of the box, for opening it).
    fn choice(
        &self,
        which: u8,
        title: &str,
        current: usize,
        items: &[&str],
        choose: impl Fn(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.p;
        let open = self.dropdown == Some(which);
        let choose = cx.listener(move |this: &mut Self, i: &usize, window, cx| {
            this.dropdown = None;
            choose(this, *i, window, cx);
            cx.notify();
        });
        let close = cx.listener(|this: &mut Self, _: &MouseDownEvent, _, cx| {
            this.dropdown = None;
            cx.notify();
        });
        card(&p).child(
            row(44.0)
                .child(ui::line(title.to_string(), 14.0, p.text).flex_1())
                .child(ui::dropdown(
                    ["theme", "language", "how-often"][which as usize],
                    &p,
                    current,
                    items,
                    220.0,
                    open,
                    Self::on(cx, Action::Dropdown(if open { None } else { Some(which) })),
                    close,
                    move |i, window, cx| choose(&i, window, cx),
                )),
        )
    }

    fn settings_page(&self, cx: &Context<Self>) -> Div {
        let p = self.p;
        let s = self.c.settings.lock().unwrap().clone();
        let set = |change: &dyn Fn(&mut Settings)| {
            let mut n = s.clone();
            change(&mut n);
            Action::Set(n)
        };
        let gap = || div().h(px(10.0));
        let mut page = div().w_full().flex().flex_col().gap(px(4.0));
        // the same at the top of every HeMi app: theme and language
        page = page.child(section(&p, tr("Appearance", "Vzhled")));
        let look = self.look;
        page = page.child(self.choice(
            0,
            tr("Theme", "Motiv"),
            look.theme as usize,
            &[
                tr("Automatic", "Automaticky"),
                tr("Light", "Světlý"),
                tr("Dark", "Tmavý"),
            ],
            move |this, i, window, cx| {
                let mut l = look;
                l.theme = i as u8;
                this.act(vec![Action::SetLook(l)], window, cx);
            },
            cx,
        ));
        page = page.child(self.choice(
            1,
            tr("Language", "Jazyk"),
            look.language as usize,
            &[tr("Automatic", "Automaticky"), "English", "Čeština"],
            move |this, i, window, cx| {
                let mut l = look;
                l.language = i as u8;
                this.act(vec![Action::SetLook(l)], window, cx);
            },
            cx,
        ));
        page = page
            .child(gap())
            .child(section(&p, tr("Updates", "Aktualizace")));
        page = page.child(self.switch(
            "auto-check",
            tr(
                "Check for updates automatically",
                "Automaticky kontrolovat aktualizace",
            ),
            s.auto_check,
            set(&|n| n.auto_check = !n.auto_check),
            cx,
        ));
        // how often – only while it looks by itself (the user, 2026-11-25)
        if s.auto_check {
            let current = settings::CHECK_HOURS
                .iter()
                .position(|h| *h == s.check_hours)
                .unwrap_or(2);
            let base = s.clone();
            page = page.child(self.choice(
                2,
                tr("How often", "Jak často"),
                current,
                &[
                    tr("Every hour", "Každou hodinu"),
                    tr("Every 2 hours", "Každé 2 hodiny"),
                    tr("Every 4 hours", "Každé 4 hodiny"),
                    tr("Every 12 hours", "Každých 12 hodin"),
                    tr("Once a day", "Jednou denně"),
                ],
                move |this, i, window, cx| {
                    let n = Settings {
                        check_hours: settings::CHECK_HOURS[i],
                        ..base.clone()
                    };
                    this.act(vec![Action::Set(n)], window, cx);
                },
                cx,
            ));
        }
        page = page.child(self.switch(
            "auto-install",
            tr(
                "Install updates in the background",
                "Instalovat aktualizace na pozadí",
            ),
            s.auto_install,
            set(&|n| n.auto_install = !n.auto_install),
            cx,
        ));
        page = page.child(self.switch(
            "notify",
            tr("Notify about new versions", "Upozorňovat na nové verze"),
            s.notify,
            set(&|n| n.notify = !n.notify),
            cx,
        ));
        page = page
            .child(gap())
            .child(section(&p, tr("Start", "Spouštění")));
        page = page.child(self.switch(
            "autostart",
            tr("Start with Windows", "Spouštět s Windows"),
            self.autostart,
            Action::Autostart(!self.autostart),
            cx,
        ));
        page = page.child(self.switch(
            "tray",
            tr(
                "Hide in the notification area when closed",
                "Zavřením okna se skryje do oznamovací oblasti",
            ),
            s.tray_on_close,
            set(&|n| n.tray_on_close = !n.tray_on_close),
            cx,
        ));
        page = page
            .child(gap())
            .child(section(&p, tr("Portable versions", "Portable verze")));
        // the Downloads folder unless another one is chosen
        page = page.child(
            card(&p).child(
                row(48.0)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(ui::line(
                                tr(
                                    "Default folder for portable versions",
                                    "Výchozí složka pro portable verze",
                                ),
                                14.0,
                                p.text,
                            ))
                            .child(ui::line(s.portable().display().to_string(), 12.0, p.text2)),
                    )
                    .child(
                        Btn::new("choose-dir", tr("Choose…", "Vybrat…"))
                            .render(&p, Self::on(cx, Action::PickPortableDir)),
                    )
                    .when(!s.portable_dir.trim().is_empty(), |d| {
                        d.child(
                            Btn::new("downloads", tr("Downloads", "Stažené soubory"))
                                .tip(tr(
                                    "Back to the Downloads folder",
                                    "Zpět do složky Stažené soubory",
                                ))
                                .render(&p, Self::on(cx, Action::ClearPortableDir)),
                        )
                    }),
            ),
        );
        // the log (off unless switched on) and the folder of the settings, for finding a problem
        page = page
            .child(gap())
            .child(section(&p, tr("Troubleshooting", "Řešení potíží")));
        page = page.child(self.switch(
            "logging",
            tr("Logging", "Logování"),
            s.logging,
            set(&|n| n.logging = !n.logging),
            cx,
        ));
        let items = vec![
            (
                tr("Open log", "Otevřít log"),
                r"%AppData%\HeMi\HeMiLauncher\Logs",
                Action::OpenLog,
            ),
            (
                tr("Open app folder", "Otevřít složku aplikace"),
                r"%AppData%\HeMi\HeMiLauncher",
                Action::OpenSettingsFolder,
            ),
        ];
        page.child(
            card(&p)
                .py(px(12.0))
                .child(ui::button_row(&p, self.links(items, cx))),
        )
    }

    fn links(
        &self,
        items: Vec<(&str, &str, Action)>,
        cx: &Context<Self>,
    ) -> Vec<(SharedString, SharedString, ui::OnClick)> {
        items
            .into_iter()
            .map(|(label, tip, act)| {
                let click: ui::OnClick = Box::new(Self::on(cx, act));
                (
                    SharedString::from(label.to_string()),
                    SharedString::from(tip.to_string()),
                    click,
                )
            })
            .collect()
    }

    fn about_page(&self, cx: &Context<Self>) -> Div {
        let p = self.p;
        let value = |label: &str, value: &str| {
            card(&p).child(
                row(44.0)
                    .child(ui::line(label.to_string(), 14.0, p.text).flex_1())
                    .child(text(value.to_string(), 14.0, p.text2)),
            )
        };
        // the links side by side in one card (they wrap when the window is narrow)
        let links = vec![
            ("GitHub", PROJECT, Action::Url(PROJECT.into())),
            (
                tr("What's new", "Co je nového"),
                RELEASES,
                Action::Url(RELEASES.into()),
            ),
            (
                tr("Report a problem", "Nahlásit problém"),
                CONTACT,
                Action::Url(CONTACT.into()),
            ),
            (tr("Licenses", "Licence"), "", Action::Licences),
        ];
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(section(&p, tr("About", "O aplikaci")))
            .child(value(tr("Author", "Autor"), "Richard Hemala"))
            .child(value(tr("Version", "Verze"), env!("CARGO_PKG_VERSION")))
            .child(div().h(px(10.0)))
            .child(section(&p, tr("Links", "Odkazy")))
            .child(
                card(&p)
                    .py(px(12.0))
                    .child(ui::button_row(&p, self.links(links, cx))),
            )
    }

    /// The height of the window fitted to the cards (no gap under them, the user 2026-11-26): set after the first looks,
    /// then only made higher when they grow (a launcher bar or the notes of new versions after the check), at most the
    /// work area of the display and 820 (nearly square, the user 2026-12-17). Once the user changed the size (or it is
    /// maximized), never again.
    fn fit_height(&mut self, window: &mut Window) {
        if self.fit_off || !tray::visible() {
            return;
        }
        // the first looks: the layout and the scaling of the display settle
        self.shown_looks += 1;
        if self.shown_looks < 3 {
            return;
        }
        if window.is_maximized() || window.is_fullscreen() {
            self.fit_off = true;
            return;
        }
        // the content of the page (the scroll bar of gpui-component is a child of the same parent, as high as the view)
        let content = (0..3)
            .filter_map(|i| self.scroll.bounds_for_item(i))
            .map(|b| f32::from(b.size.height))
            .fold(0.0, f32::max);
        let view = self.scroll.bounds();
        if content <= 0.0 {
            return;
        }
        let extra = content - f32::from(view.size.height);
        let now = window.viewport_size();
        let h = f32::from(now.height);
        if let Some(asked) = self.fit_h {
            if (h - asked).abs() > 1.5 {
                // asked for, not there yet – or the user changed the size (or Windows did not allow that height)
                self.fit_wait += 1;
                if self.fit_wait > 10 {
                    self.fit_off = true;
                }
                return;
            }
            self.fit_wait = 0;
            // later only higher (a shrinking window under the mouse is no good)
            if extra <= 1.0 {
                return;
            }
        }
        let scale = window.scale_factor().max(0.5);
        let max = work_height(self.hwnd).map_or(f32::MAX, |w| w / scale - 48.0);
        let want = (h + extra).ceil().min(max.min(820.0)).max(480.0);
        self.fit_h = Some(want);
        if (want - h).abs() >= 1.0 {
            window.resize(size(now.width, px(want)));
        }
    }

    fn act(&mut self, acts: Vec<Action>, window: &mut Window, cx: &mut Context<Self>) {
        for a in acts {
            match a {
                Action::SetLook(l) => {
                    crate::i18n::set(l.language);
                    crate::i18n::write_shared(l.language);
                    if let Err(e) = l.save() {
                        self.toast(e, Tone::Critical);
                    }
                    self.look = l;
                    // the new colours at once, not after the next look at the theme
                    self.theme_checked = Instant::now()
                        .checked_sub(Duration::from_secs(5))
                        .unwrap_or_else(Instant::now);
                    self.follow_theme(cx);
                }
                Action::Go(page) => {
                    self.page = page;
                    self.dropdown = None;
                    self.browser_menu = false;
                    self.scroll.set_offset(point(px(0.0), px(0.0)));
                }
                Action::Dropdown(which) => self.dropdown = which,
                Action::BrowserMenu(open) => self.browser_menu = open,
                Action::Check => {
                    let _ = self.now.send(());
                }
                Action::Install(id) => self.c.spawn(move |c| c.install(id, false)),
                Action::UpdateAll => {
                    let st = self.c.state.lock().unwrap();
                    // (id, only the portable version is on this PC)
                    let ids: Vec<(&'static str, bool)> = self
                        .app_updates(&st)
                        .into_iter()
                        .map(|id| (id, !matches!(self.installed.get(id), Some(Some(_)))))
                        .collect();
                    // the launcher too – last, as it ends and starts again after its own update
                    let me = launcher_newer(&st);
                    drop(st);
                    self.c.spawn(move |c| {
                        for (id, portable) in ids {
                            if portable {
                                c.install_portable(id, false);
                            } else {
                                c.install(id, false);
                            }
                        }
                        if me {
                            c.update_self(true);
                        }
                    });
                }
                Action::UpdateSelf => self.c.spawn(|c| c.update_self(true)),
                Action::AddToBrowser(i) => {
                    let folder = crate::catalog::extension_base().join("HeMiTube");
                    if let Some(b) = crate::browsers::found().get(i)
                        && let Err(e) = crate::browsers::open_guide(b, &folder)
                    {
                        self.toast(e, Tone::Caution);
                    }
                }
                Action::Open(id) => {
                    if let Some(app) = crate::jobs::find(id) {
                        let exe = match (self.installed.get(id), self.portable.get(id)) {
                            (Some(Some(i)), _) => Some(i.exe(app)),
                            (_, Some(Some(p))) => Some(p.exe(app)),
                            _ => None,
                        };
                        if let Some(exe) = exe {
                            let r = if app.kind == Kind::Extension {
                                // the folder the browser loads, not the manifest
                                std::process::Command::new(settings::explorer())
                                    .arg(exe.parent().unwrap_or(&exe))
                                    .spawn()
                                    .map(|_| ())
                                    .map_err(|e| e.to_string())
                            } else {
                                crate::jobs::open(&exe)
                            };
                            if let Err(e) = r {
                                self.toast(format!("{}: {e}", app.name), Tone::Critical);
                            }
                        }
                    }
                }
                Action::InstallPortable(id) => self.c.spawn(move |c| c.install_portable(id, false)),
                Action::PickAndInstallPortable(id) => {
                    let start = self.c.settings.lock().unwrap().portable_for(id);
                    let mut d = rfd::FileDialog::new().set_parent(window).set_title(format!(
                        "{} – {}",
                        tr(
                            "Where to save the portable version",
                            "Kam uložit portable verzi"
                        ),
                        id
                    ));
                    if start.is_dir() {
                        d = d.set_directory(start);
                    }
                    if let Some(dir) = d.pick_folder() {
                        // remembered for this app: the launcher finds and updates it there
                        let mut s = self.c.settings.lock().unwrap().clone();
                        s.portable_dirs
                            .insert(id.to_string(), dir.display().to_string());
                        if let Err(e) = s.save() {
                            self.toast(e, Tone::Critical);
                        }
                        *self.c.settings.lock().unwrap() = s;
                        self.c.spawn(move |c| c.install_portable(id, false));
                    }
                }
                Action::RemovePortable(id) => self.c.spawn(move |c| c.remove_portable(id)),
                Action::PickPortableDir => {
                    let start = self.c.settings.lock().unwrap().portable();
                    let mut d = rfd::FileDialog::new().set_parent(window).set_title(tr(
                        "Folder for portable versions",
                        "Složka pro portable verze",
                    ));
                    if start.is_dir() {
                        d = d.set_directory(start);
                    }
                    if let Some(dir) = d.pick_folder() {
                        let s = Settings {
                            portable_dir: dir.display().to_string(),
                            ..self.c.settings.lock().unwrap().clone()
                        };
                        if let Err(e) = s.save() {
                            self.toast(e, Tone::Critical);
                        }
                        *self.c.settings.lock().unwrap() = s;
                        self.read_installed();
                        self.c.spawn(|c| {
                            c.refresh_updates();
                        });
                    }
                }
                Action::ClearPortableDir => {
                    let s = Settings {
                        portable_dir: String::new(),
                        ..self.c.settings.lock().unwrap().clone()
                    };
                    if let Err(e) = s.save() {
                        self.toast(e, Tone::Critical);
                    }
                    *self.c.settings.lock().unwrap() = s;
                    self.read_installed();
                    self.c.spawn(|c| {
                        c.refresh_updates();
                    });
                }
                Action::Uninstall(id) => self.c.spawn(move |c| c.uninstall(id)),
                // only web pages – an address from GitHub that is not one never reaches ShellExecute
                Action::Url(u) if u.starts_with("https://") => shell_open(&u),
                Action::Url(_) => {}
                Action::Licences => {
                    let file = std::env::temp_dir().join("HeMiLauncher-ThirdPartyNotices.txt");
                    match std::fs::write(&file, include_str!("../assets/ThirdPartyNotices.txt")) {
                        Ok(()) => shell_open(&file.display().to_string()),
                        Err(e) => self.toast(e.to_string(), Tone::Critical),
                    }
                }
                Action::OpenLog => {
                    let log = crate::log::file();
                    if !log.exists() {
                        let text = if self.c.settings.lock().unwrap().logging {
                            tr("Nothing has been logged yet.", "Zatím nic není zalogováno.")
                        } else {
                            tr(
                                "There is no log – switch Logging on first.",
                                "Log neexistuje – nejdřív zapni Logování.",
                            )
                        };
                        self.toast(text, Tone::Caution);
                    } else if let Err(e) = std::process::Command::new(settings::explorer())
                        .arg(&log)
                        .spawn()
                    {
                        self.toast(e.to_string(), Tone::Critical);
                    }
                }
                Action::OpenSettingsFolder => {
                    let dir = settings::data_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    if let Err(e) = std::process::Command::new(settings::explorer())
                        .arg(&dir)
                        .spawn()
                    {
                        self.toast(e.to_string(), Tone::Critical);
                    }
                }
                Action::Set(s) => {
                    if let Err(e) = s.save() {
                        self.toast(e, Tone::Critical);
                    }
                    crate::log::enable(s.logging);
                    let turned_on = s.auto_check && !self.c.settings.lock().unwrap().auto_check;
                    *self.c.settings.lock().unwrap() = s;
                    if turned_on {
                        let _ = self.now.send(());
                    }
                }
                Action::Autostart(on) => {
                    if !settings::set_autostart(on) {
                        self.toast(
                            tr(
                                "The start with Windows could not be fully set.",
                                "Spouštění s Windows nešlo úplně nastavit.",
                            ),
                            Tone::Caution,
                        );
                    }
                    self.autostart = settings::autostart();
                }
                Action::DismissToast => self.toast = None,
                Action::ToggleNotes(id) => {
                    if !self.notes_open.remove(id) {
                        self.notes_open.insert(id);
                    }
                }
            }
        }
        cx.notify();
    }
}

impl Render for LauncherApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        // a copy of the state for this frame (the threads keep working meanwhile)
        let st = {
            let s = self.c.state.lock().unwrap();
            State {
                releases: s.releases.clone(),
                check_error: s.check_error.clone(),
                checking: s.checking,
                checked: s.checked,
                busy: s.busy.clone(),
                errors: s.errors.clone(),
                ..Default::default()
            }
        };
        // the buttons of a row next to its text from 600 points of the cards on
        let wide = f32::from(window.viewport_size().width) - 2.0 * PAD >= 600.0;
        let content = match self.page {
            Page::Apps => self.apps_page(&st, wide, cx),
            Page::Notes(id) => self.notes_page(id, &st, cx),
            Page::Settings => div()
                .flex()
                .flex_col()
                .child(self.settings_page(cx))
                .child(div().h(px(14.0)))
                .child(self.about_page(cx)),
        };
        let toast = self.toast.as_ref().map(|t| {
            ui::toast(
                &p,
                t.tone,
                &t.text,
                20.0,
                Self::on(cx, Action::DismissToast),
            )
        });
        div()
            .id("root")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(fonts().body)
            .text_color(p.text)
            .when(!theme::mica(), |d| d.bg(p.bg))
            .on_key_down(
                cx.listener(|this: &mut Self, e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key == "escape" {
                        if this.dropdown.is_some() || this.browser_menu {
                            this.act(
                                vec![Action::Dropdown(None), Action::BrowserMenu(false)],
                                window,
                                cx,
                            );
                        } else if this.page != Page::Apps {
                            this.act(vec![Action::Go(Page::Apps)], window, cx);
                        }
                    } else if e.keystroke.key == "f5" {
                        this.act(vec![Action::Check], window, cx);
                    }
                }),
            )
            .child(self.header(&st, cx).px(px(PAD)).pt(px(14.0)).pb(px(14.0)))
            .child(
                div()
                    .id("page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .vertical_scrollbar(&self.scroll)
                    // more room under the last cards (the user, 2026-12-10)
                    .child(content.flex_none().px(px(PAD)).pb(px(28.0))),
            )
            .children(toast)
    }
}

// ---------------------------------------------------------------------- helpers

/// The notes of a release (Markdown: headings, bullets, text).
fn notes_body(p: &Palette, notes: &str) -> Div {
    let mut out = div().flex().flex_col();
    for line in notes.lines() {
        let t = line.trim_end();
        if let Some(h) = t.strip_prefix('#') {
            out = out.child(
                ui::semibold(h.trim_start_matches('#').trim().to_string(), 14.0, p.text)
                    .pt(px(4.0)),
            );
        } else if let Some(item) = t
            .trim_start()
            .strip_prefix("- ")
            .or_else(|| t.trim_start().strip_prefix("* "))
        {
            let indent = (t.len() - t.trim_start().len()) as f32 * 6.0;
            // the bullet, and the text wrapped next to it
            out = out.child(
                div()
                    .pl(px(indent))
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .child(text("•", 13.0, p.text2).flex_none())
                    .child(text(plain(item), 13.0, p.text).flex_1().min_w_0()),
            );
        } else if !t.trim().is_empty() {
            out = out.child(text(plain(t), 13.0, p.text));
        }
    }
    out
}

/// Downloading (with its share) or installing, in place of the buttons.
fn phase_el(p: &Palette, phase: &Phase) -> Div {
    let d = div().flex().flex_row().items_center().gap(px(8.0));
    match phase {
        Phase::Download(f) if *f >= 0.0 => d
            .child(text(
                i18n::percent(format!("{:.0}", f * 100.0)),
                13.0,
                p.text2,
            ))
            .child(ui::progress(p, *f, 120.0))
            .child(text(tr("Downloading", "Stahuji"), 13.0, p.accent_text)),
        Phase::Download(_) => d.child(ui::spinner(p, 16.0)).child(text(
            tr("Downloading", "Stahuji"),
            13.0,
            p.accent_text,
        )),
        Phase::Install => d.child(ui::spinner(p, 16.0)).child(text(
            tr("Installing…", "Instaluji…"),
            13.0,
            p.accent_text,
        )),
    }
}

/// The icon of the website (the "H" in a rounded square with the dot), in the color of the text like the other icons.
fn web_icon(c: Color32) -> Div {
    let bar = |l: f32, t: f32, w: f32, h: f32| {
        div()
            .absolute()
            .left(px(l))
            .top(px(t))
            .w(px(w))
            .h(px(h))
            .bg(c)
    };
    div()
        .relative()
        .size(px(16.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(c)
        // from the 64 × 64 of the website icon: the bars at 21 and 43, from 17 to 47, the middle at 32
        .child(bar(4.4, 3.4, 1.6, 7.6))
        .child(bar(9.9, 3.4, 1.6, 7.6))
        .child(bar(4.4, 6.5, 7.1, 1.4))
        .child(
            div()
                .absolute()
                .left(px(11.6))
                .top(px(2.1))
                .size(px(2.2))
                .rounded(px(1.1))
                .bg(c),
        )
}

/// An RGBA picture as an image of GPUI (BGRA), tinted with `tint` (keeping the alpha) when given.
fn image_of(rgba: &[u8], w: u32, h: u32, tint: Option<Color32>) -> Option<Arc<RenderImage>> {
    let mut px = rgba.to_vec();
    for p in px.as_chunks_mut::<4>().0 {
        if let Some(c) = tint {
            let a = (u32::from(p[3]) * u32::from(c.a()) / 255) as u8;
            *p = [c.b(), c.g(), c.r(), a];
        } else {
            p.swap(0, 2);
        }
    }
    let buf = image::RgbaImage::from_raw(w, h, px)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(buf)
    ])))
}

/// The window of Windows behind the GPUI window.
fn window_hwnd(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(w)) => w.hwnd.get(),
        _ => 0,
    }
}

/// The light or dark theme of the components (tooltips, the spinner, the scroll bars) with the palette.
fn apply_component_theme(p: &Palette, cx: &mut App) {
    use gpui_kit::component::theme::{Theme, ThemeMode};
    Theme::change(
        if p.light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
}

fn name_of(id: &str) -> &'static str {
    crate::jobs::find(id).map(|a| a.name).unwrap_or("")
}

/// "Checked just now / 5 min ago / 2 h ago".
fn ago(t: SystemTime) -> String {
    let s = SystemTime::now()
        .duration_since(t)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let amount = match s {
        0..60 => return tr("Checked just now", "Zkontrolováno právě teď").into(),
        60..3600 => format!("{} min", s / 60),
        _ => format!("{} h", s / 3600),
    };
    tr("Checked {} ago", "Zkontrolováno před {}").replace("{}", &amount)
}

/// The first line of an error, not too long.
fn short(e: &str) -> String {
    let line = e.lines().next().unwrap_or("");
    if line.chars().count() > 90 {
        format!("{}…", line.chars().take(90).collect::<String>())
    } else {
        line.to_string()
    }
}

/// Markdown of the release notes as plain text: no ** and `, links as their text.
fn plain(t: &str) -> String {
    let mut s = t.replace("**", "").replace('`', "");
    // [text](url) → text
    while let (Some(a), Some(b)) = (s.find("]("), s.find('[')) {
        let Some(c) = s[a..].find(')') else { break };
        if b > a {
            break;
        }
        s = format!("{}{}{}", &s[..b], &s[b + 1..a], &s[a + c + 1..]);
    }
    s
}

/// The window centred in the work area of its display, with a client area of `w` × `h` points.
fn place_window(hwnd: isize, w: f32, h: f32) {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GetWindowLongW, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    };
    if hwnd == 0 {
        return;
    }
    // SAFETY: the window handle is the launcher's own (or the calls fail); the structs are local, MONITORINFO with its
    // size set as GetMonitorInfoW wants and only read when it succeeded.
    unsafe {
        let h_wnd = hwnd as _;
        let dpi = GetDpiForWindow(h_wnd).max(96);
        let scale = dpi as f32 / 96.0;
        let mut r = windows_sys::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: (w * scale).round() as i32,
            bottom: (h * scale).round() as i32,
        };
        AdjustWindowRectExForDpi(
            &mut r,
            GetWindowLongW(h_wnd, GWL_STYLE) as u32,
            0,
            GetWindowLongW(h_wnd, GWL_EXSTYLE) as u32,
            dpi,
        );
        let (ow, oh) = (r.right - r.left, r.bottom - r.top);
        let monitor = MonitorFromWindow(h_wnd, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let work = info.rcWork;
        let x = work.left + ((work.right - work.left) - ow).max(0) / 2;
        let y = work.top + ((work.bottom - work.top) - oh).max(0) / 2;
        SetWindowPos(
            h_wnd,
            std::ptr::null_mut(),
            x,
            y,
            ow,
            oh,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// The height of the work area (without the taskbar) of the display the window is on, in pixels.
fn work_height(hwnd: isize) -> Option<f32> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    if hwnd == 0 {
        return None;
    }
    // SAFETY: the window handle is the launcher's own (or the call fails); MONITORINFO is zeroed with its size set as
    // GetMonitorInfoW wants and only read when it succeeded.
    unsafe {
        let monitor = MonitorFromWindow(hwnd as _, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return None;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        (GetMonitorInfoW(monitor, &mut info) != 0)
            .then_some((info.rcWork.bottom - info.rcWork.top) as f32)
    }
}

fn shell_open(target: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (verb, t) = (crate::reg::wide("open"), crate::reg::wide(target));
    // SAFETY: both strings are NUL-ended and live until the call returns; the other pointers may be null by the API.
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            t.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
}

/// GitHub has a newer HeMi Launcher than this one ("Update all" updates it too, after the apps).
fn launcher_newer(st: &State) -> bool {
    st.releases
        .get(LAUNCHER.id)
        .is_some_and(|r| catalog::newer(&r.version, env!("CARGO_PKG_VERSION")))
}

/// What an app is on this PC and what GitHub has of it (one card or row).
struct CardInfo<'a> {
    installed: Option<Installed>,
    portable: Option<catalog::Portable>,
    have: Option<String>,
    release: Option<&'a crate::github::Release>,
    kind: Kind,
    update: bool,
    in_browser: bool,
}
