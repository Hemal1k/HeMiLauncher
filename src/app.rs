//! The window of HeMi Launcher: the HeMi apps in cards (install, update, open, what's new, uninstall), the new version of
//! the launcher itself on top, the settings and About – laid out like HeMiPix and HeMiUnlocker (a large title, small
//! semibold section headers, cards with a frame). The work runs on other threads (watch.rs); the window only shows it.

use crate::catalog::{self, APPS, AppInfo, Installed, Kind, LAUNCHER};
use crate::i18n::{self, tr};
use crate::settings::{self, Settings};
use crate::theme::{self, Palette, glyph};
use crate::tray::{self, Event};
use crate::watch::{self, Ctx, Phase, State};
use crate::widgets::{Btn, Tone, card, info_bar, progress, row_layout, section, toast, toggle};
use eframe::egui::{self, Align, Layout, Margin, RichText, vec2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const CONTACT: &str = "https://github.com/Hemal1k/HeMiLauncher/issues";
const RELEASES: &str = "https://github.com/Hemal1k/HeMiLauncher/releases";
const PROJECT: &str = "https://github.com/Hemal1k/HeMiLauncher";
const SITE: &str = "https://hemal1k.github.io";

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Apps,
    Notes(&'static str),
    Settings,
}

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
    /// the newest log in its program (by Explorer)
    OpenLog,
    /// %AppData%\HeMi\HeMiLauncher in Explorer
    OpenSettingsFolder,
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
    page: Page,
    p: Palette,
    source: theme::Source,
    theme_checked: Instant,
    hwnd: isize,
    /// The theme and the language chosen in the settings.
    look: crate::look::Look,
    mica: bool,
    icons: HashMap<&'static str, egui::TextureHandle>,
    /// What is installed (read from the registry again every few seconds and after each job).
    installed: HashMap<&'static str, Option<Installed>>,
    /// The portable versions in the chosen folder.
    portable: HashMap<&'static str, Option<catalog::Portable>>,
    installed_read: Instant,
    autostart: bool,
    toast: Option<Toast>,
    /// Frames left in which the window is hidden (a start with Windows).
    hide_frames: u8,
    /// the cards whose notes of the new version are unfolded
    notes_open: std::collections::HashSet<&'static str>,
    /// The height of the window fitted to the cards (fit_height): the height asked for, the frames it has not come yet,
    /// and off for good once the user changed the size.
    fit_h: Option<f32>,
    fit_wait: u32,
    fit_off: bool,
    shown_frames: u32,
    /// When the window last asked the watcher to look for updates.
    asked: Option<Instant>,
}

impl LauncherApp {
    pub fn new(cc: &eframe::CreationContext<'_>, hidden: bool) -> Self {
        let mut look = crate::look::Look::load();
        look.language = crate::i18n::start_shared(look.language);
        crate::i18n::watch_shared(&cc.egui_ctx);
        // the browsers' data folders (for "HeMiTube already in a browser") found while the window opens
        std::thread::spawn(crate::browsers::warm);
        let source = theme::read_source(look.theme);
        let p = theme::palette(&source);
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, &p);
        let hwnd = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(w)) => w.hwnd.get(),
            _ => 0,
        };
        let mica = theme::style_window(hwnd, &p, true);
        let c = Ctx {
            state: Arc::new(Mutex::new(State::default())),
            settings: Arc::new(Mutex::new(Settings::load())),
            egui: cc.egui_ctx.clone(),
        };
        let (events_tx, events) = channel();
        tray::start(hwnd, cc.egui_ctx.clone(), events_tx, &watch::tip(0));
        let (now, now_rx) = channel();
        watch::start(c.clone(), now_rx);
        crate::eco::follow_window();
        let mut icons = HashMap::new();
        for a in APPS.iter().chain(std::iter::once(&LAUNCHER)) {
            let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], a.icon);
            icons.insert(
                a.id,
                cc.egui_ctx
                    .load_texture(a.id, img, egui::TextureOptions::LINEAR),
            );
        }
        // the GitHub mark (white, tinted when drawn)
        let img = egui::ColorImage::from_rgba_unmultiplied(
            [64, 64],
            include_bytes!("../assets/github-64.rgba"),
        );
        icons.insert(
            "github",
            cc.egui_ctx
                .load_texture("github", img, egui::TextureOptions::LINEAR),
        );
        let mut app = LauncherApp {
            c,
            now,
            events,
            page: Page::Apps,
            p,
            source,
            theme_checked: Instant::now(),
            hwnd,
            look,
            mica,
            icons,
            installed: HashMap::new(),
            portable: HashMap::new(),
            installed_read: Instant::now(),
            autostart: settings::autostart(),
            toast: None,
            hide_frames: if hidden { 3 } else { 0 },
            notes_open: Default::default(),
            fit_h: None,
            fit_wait: 0,
            fit_off: false,
            shown_frames: 0,
            asked: None,
        };
        app.read_installed();
        app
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

    /// Light / dark or the accent colour changed (in Windows or in HeMiDock): the new colours at once.
    fn follow_theme(&mut self, ctx: &egui::Context) {
        if self.theme_checked.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.theme_checked = Instant::now();
        let source = theme::read_source(self.look.theme);
        if source != self.source {
            self.source = source;
            self.p = theme::palette(&source);
            theme::apply(ctx, &self.p);
            self.mica = theme::style_window(self.hwnd, &self.p, true);
        }
    }

    fn backdrop(&self) -> egui::Color32 {
        if self.mica {
            egui::Color32::TRANSPARENT
        } else {
            self.p.bg
        }
    }

    fn poll(&mut self) {
        while let Ok(e) = self.events.try_recv() {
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
                Event::Quit => {}
            }
        }
        let messages: Vec<(String, bool)> =
            std::mem::take(&mut self.c.state.lock().unwrap().messages);
        for (text, ok) in messages {
            self.toast(text, if ok { Tone::Success } else { Tone::Critical });
            self.read_installed();
        }
        if self.installed_read.elapsed() > Duration::from_secs(3) {
            self.read_installed();
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|t| Instant::now() > t.until)
        {
            self.toast = None;
        }
    }

    // ------------------------------------------------------------------ the pages

    fn header(&self, ui: &mut egui::Ui, st: &State, acts: &mut Vec<Action>) {
        let p = self.p;
        ui.horizontal(|ui| {
            ui.set_min_height(40.0);
            if self.page != Page::Apps {
                if Btn::new("")
                    .icon(glyph::BACK)
                    .subtle()
                    .show(ui, &p)
                    .clicked()
                {
                    acts.push(Action::Go(Page::Apps));
                }
                ui.add_space(4.0);
            }
            let title = match self.page {
                Page::Apps => "HeMi Launcher".to_string(),
                Page::Notes(id) => {
                    format!("{} {}", tr("What's new –", "Co je nového –"), name_of(id))
                }
                Page::Settings => tr("Settings", "Nastavení").into(),
            };
            ui.label(
                RichText::new(title)
                    .font(theme::display(28.0))
                    .color(p.text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.page != Page::Apps {
                    return;
                }
                // the settings and About on one page
                if Btn::new("")
                    .icon(glyph::SETTINGS)
                    .subtle()
                    .show(ui, &p)
                    .clicked()
                {
                    acts.push(Action::Go(Page::Settings));
                }
                // all HeMi apps on the web
                if self.web_button(ui) {
                    acts.push(Action::Url(SITE.into()));
                }
                let check = Btn::new("")
                    .icon(glyph::REFRESH)
                    .subtle()
                    .enabled(!st.checking)
                    .tip(tr("Check for updates", "Zkontrolovat aktualizace"));
                if check.show(ui, &p).clicked() {
                    acts.push(Action::Check);
                }
                // the state and "Update all" are in the summary card on top of the apps
                if st.checking {
                    ui.add(egui::Spinner::new().size(14.0).color(p.accent_text));
                }
            });
        });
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

    /// A new version of the launcher itself.
    fn launcher_bar(&self, ui: &mut egui::Ui, st: &State, acts: &mut Vec<Action>) {
        let p = self.p;
        let Some(r) = st.releases.get(LAUNCHER.id) else {
            return;
        };
        if !catalog::newer(&r.version, env!("CARGO_PKG_VERSION")) {
            return;
        }
        egui::Frame::new()
            .fill(p.info_bg)
            .stroke(egui::Stroke::new(1.0, p.card_stroke))
            .corner_radius(crate::widgets::CARD_RADIUS)
            .inner_margin(Margin {
                left: 16,
                right: 14,
                top: 10,
                bottom: 10,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                row_layout(ui, 44.0, |ui| {
                    self.icon(ui, LAUNCHER.id, 32.0);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new(format!(
                                "{} {}",
                                tr(
                                    "HeMi Launcher – a new version",
                                    "HeMi Launcher – nová verze"
                                ),
                                r.version
                            ))
                            .font(theme::semibold(14.0))
                            .color(p.text),
                        );
                        ui.label(
                            RichText::new(tr(
                                "It restarts after the update.",
                                "Po aktualizaci se znovu spustí.",
                            ))
                            .size(12.0)
                            .color(p.text2),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(phase) = st.busy.get(LAUNCHER.id) {
                            phase_ui(ui, &p, phase);
                        } else {
                            if Btn::new(tr("Update", "Aktualizovat"))
                                .accent()
                                .show(ui, &p)
                                .clicked()
                            {
                                acts.push(Action::UpdateSelf);
                            }
                        }
                    });
                });
                ui.add_space(4.0);
                self.notes_fold(ui, LAUNCHER.id, r, acts);
            });
        ui.add_space(8.0);
    }

    /// A subtle button with the GitHub mark (the system icon font has none), the size of the other icon buttons.
    fn github_button(&self, ui: &mut egui::Ui) -> bool {
        let p = self.p;
        let resp = Btn::new("")
            .icon(' ')
            .subtle()
            .tip(tr("GitHub", "GitHub"))
            .show(ui, &p);
        if let Some(t) = self.icons.get("github") {
            let r = egui::Rect::from_center_size(resp.rect.center(), vec2(16.0, 16.0));
            ui.painter().image(
                t.id(),
                r,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                p.text,
            );
        }
        resp.clicked()
    }

    /// The website: its own icon (the "H" in a rounded square with the dot), drawn in the color of the text like the
    /// other icons of the bar.
    fn web_button(&self, ui: &mut egui::Ui) -> bool {
        let p = self.p;
        let resp = Btn::new("")
            .icon(' ')
            .subtle()
            .tip("hemal1k.github.io")
            .show(ui, &p);
        let r = egui::Rect::from_center_size(resp.rect.center(), vec2(16.0, 16.0));
        let at = |x: f32, y: f32| egui::pos2(r.min.x + x / 4.0, r.min.y + y / 4.0); // from the 64 × 64 of the website icon
        let painter = ui.painter();
        let line = egui::Stroke::new(1.3, p.text);
        painter.rect_stroke(r.shrink(0.65), 4.0, line, egui::StrokeKind::Middle);
        let h = egui::Stroke::new(1.7, p.text);
        painter.line_segment([at(21.0, 17.0), at(21.0, 47.0)], h);
        painter.line_segment([at(43.0, 17.0), at(43.0, 47.0)], h);
        painter.line_segment([at(21.0, 32.0), at(43.0, 32.0)], h);
        painter.circle_filled(at(51.0, 13.0), 1.2, p.text);
        resp.clicked()
    }

    fn icon(&self, ui: &mut egui::Ui, id: &str, size: f32) {
        if let Some(t) = self.icons.get(id) {
            ui.add(egui::Image::new(t).fit_to_exact_size(vec2(size, size)));
        }
    }

    fn apps_page(&self, ui: &mut egui::Ui, st: &State, acts: &mut Vec<Action>) {
        self.launcher_bar(ui, st, acts);
        // only when the check failed (no internet, GitHub limits…)
        if let Some(e) = st.check_error.as_ref().filter(|_| !st.checking) {
            info_bar(
                ui,
                &self.p,
                Tone::Caution,
                &format!(
                    "{} – {}",
                    tr(
                        "Could not check for updates",
                        "Aktualizace se nepodařilo zkontrolovat"
                    ),
                    short(e)
                ),
                None,
            );
            ui.add_space(4.0);
        }
        ui.add_space(14.0);
        // one grid of all of them (the whole of it in the window – the user, 2026-11-24): the apps of Windows first,
        // HeMiTube (an extension for the browser) on the last place – no section "Other" any more
        let mut apps: Vec<&'static AppInfo> =
            APPS.iter().filter(|a| a.kind != Kind::Extension).collect();
        apps.extend(APPS.iter().filter(|a| a.kind == Kind::Extension));
        // the overview (the user, 2026-12-17: for the squarer window): the state of the updates on top, then the apps
        // on this PC and the others, one row each
        self.summary(ui, st, acts);
        ui.add_space(14.0);
        let (here, more): (Vec<_>, Vec<_>) =
            apps.iter().partition(|a| self.current(a.id).is_some());
        if !here.is_empty() {
            section(ui, &self.p, tr("On this PC", "Na tomto PC"));
            self.rows(ui, &here, st, acts);
            ui.add_space(6.0);
        }
        if !more.is_empty() {
            section(ui, &self.p, tr("More apps", "Další aplikace"));
            self.rows(ui, &more, st, acts);
        }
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
    fn who_line(&self, i: &CardInfo) -> egui::text::LayoutJob {
        let p = self.p;
        let (installed, portable, have, release, kind, update, in_browser) = (
            &i.installed,
            &i.portable,
            &i.have,
            i.release,
            i.kind,
            i.update,
            i.in_browser,
        );
        let _ = (installed, portable, have, release, kind, update, in_browser);
        let who = match (&installed, &portable) {
            (Some(i), _) if i.all_users => tr(
                "Installed for all users",
                "Nainstalováno pro všechny uživatele",
            ),
            (Some(_), _) => tr("Installed", "Nainstalováno"),
            (None, Some(_)) if in_browser => tr("In the browser", "V prohlížeči"),
            (None, Some(_)) if kind == Kind::Extension => tr("Unpacked", "Rozbaleno"),
            (None, Some(_)) => "Portable",
            _ if kind == Kind::Extension => tr("Browser extension", "Rozšíření prohlížeče"),
            _ if kind == Kind::Tool => tr(
                "One program, no installation",
                "Jeden program, bez instalace",
            ),
            _ => tr("Not installed", "Nenainstalováno"),
        };
        // the state of its updates, right in the card
        let (state, color) = if have.is_some() && update {
            (tr("A new version", "Nová verze"), p.accent_text)
        } else if have.is_some() && release.is_some() {
            (tr("up to date", "aktuální"), p.success)
        } else {
            ("", p.text3)
        };
        // one label of two colours ("Installed · up to date")
        let mut job = egui::text::LayoutJob::default();
        let fmt = |c| egui::TextFormat {
            font_id: theme::body(12.0),
            color: c,
            ..Default::default()
        };
        job.append(who, 0.0, fmt(p.text3));
        if !state.is_empty() {
            job.append(" · ", 0.0, fmt(p.text3));
            job.append(state, 0.0, fmt(color));
        }
        job
    }

    /// The version on this PC (or "this → the new one"), else the one on GitHub.
    fn version_text(&self, i: &CardInfo) -> (String, egui::Color32) {
        let p = self.p;
        let (installed, portable, have, release, kind, update, in_browser) = (
            &i.installed,
            &i.portable,
            &i.have,
            i.release,
            i.kind,
            i.update,
            i.in_browser,
        );
        let _ = (installed, portable, have, release, kind, update, in_browser);
        let (text, color) = match (&have, release) {
            (Some(v), Some(r)) if update => (format!("{v} → {}", r.version), p.accent_text),
            (Some(v), _) => (v.clone(), p.text2),
            (None, Some(r)) => (r.version.clone(), p.text3),
            (None, None) => (String::new(), p.text3),
        };
        (text, color)
    }

    /// The main buttons of an app (install / portable / update / open / add to browser), left to right.
    fn main_buttons(
        &self,
        ui: &mut egui::Ui,
        a: &'static AppInfo,
        i: &CardInfo,
        acts: &mut Vec<Action>,
    ) {
        let p = self.p;
        let (installed, portable, have, release, kind, update, in_browser) = (
            &i.installed,
            &i.portable,
            &i.have,
            i.release,
            i.kind,
            i.update,
            i.in_browser,
        );
        let _ = (installed, portable, have, release, kind, update, in_browser);
        if portable.is_some() && kind == Kind::App {
            // only the portable version on this PC: Install stays, the Portable button becomes Open (or Update)
            let tip = tr(
                "Installs it on this PC; the portable version stays where it is",
                "Nainstaluje ji do PC; portable verze zůstane, kde je",
            );
            let install = Btn::new(tr("Install", "Nainstalovat"))
                .enabled(release.is_some())
                .tip(tip);
            let install = if update { install } else { install.accent() };
            if install.show(ui, &p).clicked() {
                acts.push(Action::Install(a.id));
            }
            if update {
                let tip = tr("Updates the portable version", "Aktualizuje portable verzi");
                if Btn::new(tr("Update", "Aktualizovat"))
                    .accent()
                    .tip(tip)
                    .show(ui, &p)
                    .clicked()
                {
                    acts.push(Action::InstallPortable(a.id));
                }
            } else if Btn::new(tr("Open", "Otevřít"))
                .tip(tr("Starts the portable version", "Spustí portable verzi"))
                .show(ui, &p)
                .clicked()
            {
                acts.push(Action::Open(a.id));
            }
        } else if have.is_some() && update {
            if Btn::new(tr("Update", "Aktualizovat"))
                .accent()
                .show(ui, &p)
                .clicked()
            {
                acts.push(if portable.is_some() {
                    Action::InstallPortable(a.id)
                } else {
                    Action::Install(a.id)
                });
            }
        } else if have.is_some() && kind == Kind::Extension && in_browser {
            // loaded in a browser already: only the icons on the right
        } else if have.is_some() && kind == Kind::Extension {
            // the browser: one found – the guide opens there; more – a list to pick from
            let browsers = crate::browsers::found();
            let tip = tr(
                "Opens a short guide in the browser: its extensions page and this folder to copy",
                "Otevře v prohlížeči krátký návod: jeho stránku rozšíření a tuto složku ke zkopírování",
            );
            let resp = Btn::new(tr("Add to browser", "Přidat do prohlížeče"))
                .accent()
                .enabled(!browsers.is_empty())
                .tip(tip)
                .show(ui, &p);
            if browsers.len() == 1 && resp.clicked() {
                acts.push(Action::AddToBrowser(0));
            } else if browsers.len() > 1 {
                egui::Popup::menu(&resp).show(|ui| {
                    for (i, b) in browsers.iter().enumerate() {
                        if ui.button(b.name).clicked() {
                            acts.push(Action::AddToBrowser(i));
                            ui.close();
                        }
                    }
                });
            }
        } else if have.is_some() {
            if Btn::new(tr("Open", "Otevřít")).show(ui, &p).clicked() {
                acts.push(Action::Open(a.id));
            }
        } else if kind == Kind::Extension {
            let tip = tr(
                r"Unpacks the extension into %AppData%\HeMi\HeMiTube; the browser then loads it (Load unpacked)",
                r"Rozbalí rozšíření do %AppData%\HeMi\HeMiTube; prohlížeč ho pak načte (Načíst rozbalené)",
            );
            if Btn::new(tr("Download", "Stáhnout"))
                .accent()
                .enabled(release.is_some())
                .tip(tip)
                .show(ui, &p)
                .clicked()
            {
                acts.push(Action::Install(a.id));
            }
        } else if kind == Kind::Tool {
            // HeMiMizer while its latest release has no installer: the program alone
            let b = Btn::new(tr("Download", "Stáhnout"))
                .accent()
                .enabled(release.is_some());
            let tip = tr(
                "Saves the program to the Downloads folder – best copied to a USB drive",
                "Uloží program do složky Stažené soubory – nejlépe ho zkopíruj na USB disk",
            );
            if b.tip(tip).show(ui, &p).clicked() {
                acts.push(Action::Install(a.id));
            }
        } else {
            if Btn::new(tr("Install", "Nainstalovat"))
                .accent()
                .enabled(release.is_some())
                .show(ui, &p)
                .clicked()
            {
                acts.push(Action::Install(a.id));
            }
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
            if Btn::new("Portable")
                .enabled(release.is_some())
                .tip(tip)
                .show(ui, &p)
                .clicked()
            {
                acts.push(Action::PickAndInstallPortable(a.id));
            }
        }
    }

    /// The small buttons of an app (what's new, folder, GitHub, remove), for a layout from right to left.
    fn icon_buttons(
        &self,
        ui: &mut egui::Ui,
        a: &'static AppInfo,
        i: &CardInfo,
        acts: &mut Vec<Action>,
    ) {
        let p = self.p;
        let (installed, portable, have, release, kind, update, in_browser) = (
            &i.installed,
            &i.portable,
            &i.have,
            i.release,
            i.kind,
            i.update,
            i.in_browser,
        );
        let _ = (installed, portable, have, release, kind, update, in_browser);
        if installed.is_some()
            && Btn::new("")
                .icon(glyph::DELETE)
                .subtle()
                .tip(tr("Uninstall", "Odinstalovat"))
                .show(ui, &p)
                .clicked()
        {
            acts.push(Action::Uninstall(a.id));
        }
        if portable.is_some()
            && Btn::new("")
                .icon(glyph::DELETE)
                .subtle()
                .tip(match kind {
                    Kind::Extension => tr(
                        "Remove the unpacked extension (remove it in the browser too)",
                        "Odstranit rozbalené rozšíření (odeber ho i v prohlížeči)",
                    ),
                    _ => tr("Remove the portable version", "Odstranit portable verzi"),
                })
                .show(ui, &p)
                .clicked()
        {
            acts.push(Action::RemovePortable(a.id));
        }
        if self.github_button(ui) {
            acts.push(Action::Url(format!("https://github.com/Hemal1k/{}", a.id)));
        }
        // the extension: its folder as an icon (a text button did not fit next to "Add to browser")
        if kind == Kind::Extension && have.is_some() {
            let tip = tr(
                "Show folder – the browser loads it as an unpacked extension",
                "Zobrazit složku – prohlížeč ji načte jako rozbalené rozšíření",
            );
            if Btn::new("")
                .icon(glyph::FOLDER)
                .subtle()
                .tip(tip)
                .show(ui, &p)
                .clicked()
            {
                acts.push(Action::Open(a.id));
            }
        }
        if release.is_some()
            && Btn::new("")
                .icon(glyph::NOTES)
                .subtle()
                .tip(tr("What's new", "Co je nového"))
                .show(ui, &p)
                .clicked()
        {
            acts.push(Action::Go(Page::Notes(a.id)));
        }
    }

    /// What it does (or the last error).
    fn what_line(&self, a: &'static AppInfo, st: &State) -> (String, egui::Color32) {
        match st.errors.get(a.id) {
            Some(e) => (short(e), self.p.critical),
            None => (a.line().to_string(), self.p.text2),
        }
    }

    /// The frame of a card: the line in the accent while it has a new version.
    fn card_frame(&self, update: bool, margin: Margin) -> egui::Frame {
        let p = self.p;
        egui::Frame::new()
            .fill(p.card)
            .stroke(egui::Stroke::new(
                1.0,
                if update { p.accent } else { p.card_stroke },
            ))
            .corner_radius(crate::widgets::CARD_RADIUS)
            .inner_margin(margin)
    }

    /// One app as a row: icon, name with the version, where it is, what it does; the buttons on the right (under it
    /// in a narrow window).
    fn app_row(&self, ui: &mut egui::Ui, a: &'static AppInfo, st: &State, acts: &mut Vec<Action>) {
        let p = self.p;
        let i = self.card_info(a, st);
        let wide = ui.available_width() >= 600.0;
        let margin = Margin {
            left: 16,
            right: 14,
            top: 12,
            bottom: 12,
        };
        self.card_frame(i.update, margin).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let busy = st.busy.get(a.id);
            // top aligned, the icon and the buttons moved to the middle of the three lines of text (about 58 high)
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.add_space(9.0);
                    self.icon(ui, a.id, 40.0);
                });
                ui.add_space(8.0);
                // the text column: as wide as what is left of the buttons, kept from the last frame
                let key = egui::Id::unique(("row-buttons", a.id));
                let buttons_w: f32 = if wide {
                    ui.ctx().data(|d| d.get_temp(key)).unwrap_or(220.0)
                } else {
                    0.0
                };
                let text_w = (ui.available_width() - buttons_w - 12.0).max(120.0);
                ui.allocate_ui_with_layout(vec2(text_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(text_w);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    // the name and the version on one line (one label: no gap under it)
                    let (text, color) = self.version_text(&i);
                    let mut job = egui::text::LayoutJob::default();
                    let name = egui::TextFormat {
                        font_id: theme::semibold(15.0),
                        color: p.text,
                        ..Default::default()
                    };
                    job.append(a.name, 0.0, name);
                    let version = egui::TextFormat {
                        font_id: theme::body(12.0),
                        color,
                        ..Default::default()
                    };
                    job.append(&text, 8.0, version);
                    ui.label(job);
                    ui.label(self.who_line(&i));
                    let (line, color) = self.what_line(a, st);
                    ui.add(
                        egui::Label::new(RichText::new(line).size(13.0).color(color)).truncate(),
                    );
                });
                if wide {
                    ui.vertical(|ui| {
                        ui.add_space(13.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 32.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                let start = ui.available_rect_before_wrap().max.x;
                                if let Some(phase) = busy {
                                    phase_ui(ui, &p, phase);
                                } else {
                                    self.icon_buttons(ui, a, &i, acts);
                                    // the main buttons left to right, in the room they took last time
                                    let w: f32 = ui
                                        .ctx()
                                        .data(|d| d.get_temp(egui::Id::unique(("row-main", a.id))))
                                        .unwrap_or(0.0);
                                    let inner = ui.allocate_ui_with_layout(
                                        vec2(w, 32.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.horizontal(|ui| self.main_buttons(ui, a, &i, acts))
                                                .response
                                                .rect
                                                .width()
                                        },
                                    );
                                    let used = inner.inner;
                                    if (used - w).abs() > 0.5 {
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(
                                                egui::Id::unique(("row-main", a.id)),
                                                used,
                                            )
                                        });
                                        ui.ctx().request_repaint();
                                    }
                                }
                                let taken = start - ui.min_rect().min.x;
                                if (taken - buttons_w).abs() > 0.5 {
                                    ui.ctx().data_mut(|d| d.insert_temp(key, taken));
                                    ui.ctx().request_repaint();
                                }
                            },
                        );
                    });
                }
            });
            if !wide {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.set_min_height(32.0);
                    if let Some(phase) = busy {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            phase_ui(ui, &p, phase)
                        });
                        return;
                    }
                    self.main_buttons(ui, a, &i, acts);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.icon_buttons(ui, a, &i, acts)
                    });
                });
            }
            if let (true, Some(rel)) = (i.have.is_some() && i.update, i.release) {
                ui.add_space(6.0);
                self.notes_fold(ui, a.id, rel, acts);
            }
        });
    }

    /// The apps as rows, one under another.
    fn rows(
        &self,
        ui: &mut egui::Ui,
        list: &[&'static AppInfo],
        st: &State,
        acts: &mut Vec<Action>,
    ) {
        for a in list {
            self.app_row(ui, a, st, acts);
            ui.add_space(8.0);
        }
    }

    /// The summary on top of the overview: everything up to date or how many new versions, with "Update all".
    fn summary(&self, ui: &mut egui::Ui, st: &State, acts: &mut Vec<Action>) {
        let p = self.p;
        let ups = self.app_updates(st);
        let any = !ups.is_empty() || launcher_newer(st);
        let margin = Margin {
            left: 18,
            right: 16,
            top: 14,
            bottom: 14,
        };
        self.card_frame(any, margin).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_min_height(44.0);
                let (sign, color) = if any {
                    (glyph::REFRESH, p.accent_text)
                } else {
                    (glyph::COMPLETED, p.success)
                };
                ui.label(
                    RichText::new(sign.to_string())
                        .font(theme::icon(22.0))
                        .color(color),
                );
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let title = if any {
                        format!(
                            "{} {}",
                            tr("New versions:", "Nové verze:"),
                            ups.len() + usize::from(launcher_newer(st))
                        )
                    } else {
                        tr("Everything is up to date", "Vše je aktuální").to_string()
                    };
                    ui.label(
                        RichText::new(title)
                            .font(theme::semibold(16.0))
                            .color(p.text),
                    );
                    let when = if st.checking {
                        tr("Checking…", "Kontroluji…").to_string()
                    } else {
                        st.checked.map(ago).unwrap_or_default()
                    };
                    ui.label(RichText::new(when).size(12.0).color(p.text3));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if any {
                        let all = Btn::new(tr("Update all", "Aktualizovat vše"))
                            .accent()
                            .enabled(st.busy.is_empty());
                        if all.show(ui, &p).clicked() {
                            acts.push(Action::UpdateAll);
                        }
                    }
                });
            });
        });
    }

    /// Under an update: "What's new in X" that unfolds the notes of the release right there.
    fn notes_fold(
        &self,
        ui: &mut egui::Ui,
        id: &'static str,
        r: &crate::github::Release,
        acts: &mut Vec<Action>,
    ) {
        let p = self.p;
        let open = self.notes_open.contains(id);
        let resp = ui
            .horizontal(|ui| {
                let arrow = if open {
                    glyph::CHEVRON_DOWN
                } else {
                    glyph::CHEVRON_RIGHT
                };
                ui.label(
                    RichText::new(arrow.to_string())
                        .font(theme::icon(10.0))
                        .color(p.accent_text),
                );
                ui.label(
                    RichText::new(format!(
                        "{} {}",
                        tr("What's new in", "Co je nového ve verzi"),
                        r.version
                    ))
                    .size(13.0)
                    .color(p.accent_text),
                );
            })
            .response
            .interact(egui::Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            acts.push(Action::ToggleNotes(id));
        }
        if open {
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(p.bg)
                .corner_radius(crate::widgets::CONTROL_RADIUS)
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt(("notes", id))
                        .max_height(220.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            self.notes_body(ui, &r.notes);
                        });
                });
        }
    }

    /// The notes of a release (Markdown: headings, bullets, text).
    fn notes_body(&self, ui: &mut egui::Ui, notes: &str) {
        let p = self.p;
        for line in notes.lines() {
            let t = line.trim_end();
            if let Some(h) = t.strip_prefix('#') {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(h.trim_start_matches('#').trim())
                        .font(theme::semibold(14.0))
                        .color(p.text),
                );
            } else if let Some(item) = t
                .trim_start()
                .strip_prefix("- ")
                .or_else(|| t.trim_start().strip_prefix("* "))
            {
                let indent = (t.len() - t.trim_start().len()) as f32 * 6.0;
                // the bullet, and the text wrapped next to it
                ui.horizontal_top(|ui| {
                    ui.add_space(indent);
                    ui.label(RichText::new("•").size(13.0).color(p.text2));
                    ui.add(
                        egui::Label::new(RichText::new(plain(item)).size(13.0).color(p.text))
                            .wrap(),
                    );
                });
            } else if !t.trim().is_empty() {
                ui.label(RichText::new(plain(t)).size(13.0).color(p.text));
            }
        }
    }

    fn notes_page(&self, ui: &mut egui::Ui, id: &'static str, st: &State, acts: &mut Vec<Action>) {
        let p = self.p;
        let Some(r) = st.releases.get(id) else {
            ui.label(RichText::new(tr("Not known yet.", "Zatím neznámé.")).color(p.text2));
            return;
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} {}", tr("Version", "Verze"), r.version))
                    .font(theme::semibold(14.0))
                    .color(p.text),
            );
            ui.label(RichText::new(i18n::date(&r.date)).size(13.0).color(p.text2));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Btn::new(tr("On GitHub", "Na GitHubu"))
                    .icon(glyph::GLOBE)
                    .show(ui, &p)
                    .clicked()
                {
                    // the page of the release (only a link to the HeMi projects is kept), else the releases of the project
                    let page = if r.page.is_empty() {
                        format!("https://github.com/Hemal1k/{id}/releases")
                    } else {
                        r.page.clone()
                    };
                    acts.push(Action::Url(page));
                }
            });
        });
        ui.add_space(8.0);
        card(ui, &p, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            self.notes_body(ui, &r.notes);
        });
    }

    fn settings_page(&self, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
        let p = self.p;
        let s = self.c.settings.lock().unwrap().clone();
        ui.spacing_mut().item_spacing.y = 4.0;
        // a title and the switch, the height of the other rows (no descriptions – the user, 2026-11-15)
        let row = |ui: &mut egui::Ui, title: &str, on: bool| -> bool {
            let mut clicked = false;
            card(ui, &p, |ui| {
                row_layout(ui, 44.0, |ui| {
                    ui.label(RichText::new(title).size(14.0).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(if on {
                                tr("On", "Zapnuto")
                            } else {
                                tr("Off", "Vypnuto")
                            })
                            .size(14.0)
                            .color(p.text),
                        );
                        clicked = toggle(ui, &p, on).clicked();
                    });
                });
            });
            clicked
        };
        // the same at the top of every HeMi app: theme and language
        section(ui, &p, tr("Appearance", "Vzhled"));
        for (title, current, items, which) in [
            (
                tr("Theme", "Motiv"),
                self.look.theme,
                [
                    tr("Automatic", "Automaticky"),
                    tr("Light", "Světlý"),
                    tr("Dark", "Tmavý"),
                ],
                0,
            ),
            (
                tr("Language", "Jazyk"),
                self.look.language,
                [tr("Automatic", "Automaticky"), "English", "Čeština"],
                1,
            ),
        ] {
            card(ui, &p, |ui| {
                row_layout(ui, 44.0, |ui| {
                    ui.label(RichText::new(title).size(14.0).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(i) =
                            crate::widgets::dropdown(ui, &p, current as usize, &items, 220.0)
                        {
                            let mut l = self.look;
                            if which == 0 {
                                l.theme = i as u8;
                            } else {
                                l.language = i as u8;
                            }
                            acts.push(Action::SetLook(l));
                        }
                    });
                });
            });
        }
        ui.add_space(14.0);
        section(ui, &p, tr("Updates", "Aktualizace"));
        if row(
            ui,
            tr(
                "Check for updates automatically",
                "Automaticky kontrolovat aktualizace",
            ),
            s.auto_check,
        ) {
            acts.push(Action::Set(Settings {
                auto_check: !s.auto_check,
                ..s.clone()
            }));
        }
        // how often – only while it looks by itself (the user, 2026-11-25)
        if s.auto_check {
            let names = [
                tr("Every hour", "Každou hodinu"),
                tr("Every 2 hours", "Každé 2 hodiny"),
                tr("Every 4 hours", "Každé 4 hodiny"),
                tr("Every 12 hours", "Každých 12 hodin"),
                tr("Once a day", "Jednou denně"),
            ];
            let current = crate::settings::CHECK_HOURS
                .iter()
                .position(|h| *h == s.check_hours)
                .unwrap_or(2);
            card(ui, &p, |ui| {
                row_layout(ui, 44.0, |ui| {
                    ui.label(
                        RichText::new(tr("How often", "Jak často"))
                            .size(14.0)
                            .color(p.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(i) = crate::widgets::dropdown(ui, &p, current, &names, 220.0) {
                            acts.push(Action::Set(Settings {
                                check_hours: crate::settings::CHECK_HOURS[i],
                                ..s.clone()
                            }));
                        }
                    });
                });
            });
        }
        if row(
            ui,
            tr(
                "Install updates in the background",
                "Instalovat aktualizace na pozadí",
            ),
            s.auto_install,
        ) {
            acts.push(Action::Set(Settings {
                auto_install: !s.auto_install,
                ..s.clone()
            }));
        }
        if row(
            ui,
            tr("Notify about new versions", "Upozorňovat na nové verze"),
            s.notify,
        ) {
            acts.push(Action::Set(Settings {
                notify: !s.notify,
                ..s.clone()
            }));
        }
        ui.add_space(14.0);
        section(ui, &p, tr("Start", "Spouštění"));
        if row(
            ui,
            tr("Start with Windows", "Spouštět s Windows"),
            self.autostart,
        ) {
            acts.push(Action::Autostart(!self.autostart));
        }
        if row(
            ui,
            tr(
                "Hide in the notification area when closed",
                "Zavřením okna se skryje do oznamovací oblasti",
            ),
            s.tray_on_close,
        ) {
            acts.push(Action::Set(Settings {
                tray_on_close: !s.tray_on_close,
                ..s.clone()
            }));
        }
        ui.add_space(14.0);
        section(ui, &p, tr("Portable versions", "Portable verze"));
        card(ui, &p, |ui| {
            row_layout(ui, 48.0, |ui| {
                // the Downloads folder unless another one is chosen
                let detail = s.portable().display().to_string();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !s.portable_dir.trim().is_empty()
                        && Btn::new(tr("Downloads", "Stažené soubory"))
                            .tip(tr(
                                "Back to the Downloads folder",
                                "Zpět do složky Stažené soubory",
                            ))
                            .show(ui, &p)
                            .clicked()
                    {
                        acts.push(Action::ClearPortableDir);
                    }
                    if Btn::new(tr("Choose…", "Vybrat…")).show(ui, &p).clicked() {
                        acts.push(Action::PickPortableDir);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(
                                RichText::new(tr(
                                    "Default folder for portable versions",
                                    "Výchozí složka pro portable verze",
                                ))
                                .size(14.0)
                                .color(p.text),
                            );
                            ui.add(
                                egui::Label::new(RichText::new(detail).size(12.0).color(p.text2))
                                    .truncate(),
                            );
                        });
                    });
                });
            });
        });
        ui.add_space(14.0);
        // the log (off unless switched on) and the folder of the settings, for finding a problem
        section(ui, &p, tr("Troubleshooting", "Řešení potíží"));
        if row(ui, tr("Logging", "Logování"), s.logging) {
            acts.push(Action::Set(Settings {
                logging: !s.logging,
                ..s.clone()
            }));
        }
        let items = [
            (
                tr("Open log", "Otevřít log"),
                r"%AppData%\HeMi\HeMiLauncher\Logs",
            ),
            (
                tr("Open app folder", "Otevřít složku aplikace"),
                r"%AppData%\HeMi\HeMiLauncher",
            ),
        ];
        match card(ui, &p, |ui| crate::widgets::button_row(ui, &p, &items)) {
            Some(0) => acts.push(Action::OpenLog),
            Some(_) => acts.push(Action::OpenSettingsFolder),
            None => {}
        }
    }

    fn about_page(&self, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
        let p = self.p;
        section(ui, &p, tr("About", "O aplikaci"));
        ui.spacing_mut().item_spacing.y = 4.0;
        let value = |ui: &mut egui::Ui, label: &str, value: &str| {
            card(ui, &p, |ui| {
                row_layout(ui, 44.0, |ui| {
                    ui.label(RichText::new(label).size(14.0).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(value).size(14.0).color(p.text2));
                    });
                });
            });
        };
        value(ui, tr("Author", "Autor"), "Richard Hemala");
        value(ui, tr("Version", "Verze"), env!("CARGO_PKG_VERSION"));
        // the links side by side in one card (they wrap when the window is narrow)
        let links: Vec<(&str, &str, Action)> = vec![
            (tr("GitHub", "GitHub"), PROJECT, Action::Url(PROJECT.into())),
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
        ui.add_space(10.0);
        section(ui, &p, tr("Links", "Odkazy"));
        let items: Vec<(&str, &str)> = links.iter().map(|(t, tip, _)| (*t, *tip)).collect();
        if let Some(i) = card(ui, &p, |ui| crate::widgets::button_row(ui, &p, &items))
            && let Some((_, _, act)) = links.into_iter().nth(i)
        {
            acts.push(act);
        }
    }

    /// The height of the window fitted to the cards (no gap under them, the user 2026-11-26): set after the first frames,
    /// then only made higher when they grow (a launcher bar or the notes of new versions after the check), at most the
    /// work area of the display. `extra`: how much higher the content is than its place (below 0: the gap). Once the user
    /// changed the size (or it is maximized), never again.
    fn fit_height(&mut self, ctx: &egui::Context, extra: f32) {
        if self.fit_off {
            return;
        }
        // the first frames: the layout and the scaling of the display settle
        self.shown_frames += 1;
        if self.shown_frames < 3 {
            return;
        }
        let vp = ctx.input(|i| i.viewport().clone());
        if vp.maximized == Some(true) || vp.fullscreen == Some(true) || vp.minimized == Some(true) {
            self.fit_off = true;
            return;
        }
        let now = ctx.content_rect().size();
        if let Some(h) = self.fit_h {
            if (now.y - h).abs() > 1.5 {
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
        let frame = match (vp.outer_rect, vp.inner_rect) {
            (Some(o), Some(i)) => (o.height() - i.height()).max(0.0),
            _ => 40.0,
        };
        let ppp = vp
            .native_pixels_per_point
            .unwrap_or_else(|| ctx.pixels_per_point())
            .max(0.5);
        let work = work_area(self.hwnd).map(|(top, bottom)| (top / ppp, bottom / ppp));
        let max = work.map_or(f32::MAX, |(top, bottom)| bottom - top - frame);
        // nearly square (the user, 2026-12-17): at most 820 high, the rest scrolls
        let want = (now.y + extra).ceil().min(max.min(820.0)).max(480.0);
        self.fit_h = Some(want);
        if (want - now.y).abs() < 1.0 {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(now.x, want)));
        // the bottom of the window off the work area: moved up
        if let (Some((top, bottom)), Some(o)) = (work, vp.outer_rect)
            && o.min.y + frame + want > bottom
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                o.min.x,
                (bottom - frame - want).max(top),
            )));
        }
    }

    fn act(&mut self, acts: Vec<Action>) {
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
                }
                Action::Go(page) => self.page = page,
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
                    let mut d = rfd::FileDialog::new().set_title(format!(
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
                    let mut d = rfd::FileDialog::new().set_title(tr(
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
    }
}

impl eframe::App for LauncherApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // another HeMi app switched the shared language: this app's setting follows it
        if self.look.language != crate::i18n::choice() {
            self.look.language = crate::i18n::choice();
            let _ = self.look.save();
        }
        let ctx = ui.ctx().clone();
        self.poll();
        // started hidden: eframe shows the window after its first frames, so it is hidden again then
        if self.hide_frames > 0 {
            self.hide_frames -= 1;
            tray::hide_main();
            ctx.request_repaint();
        }
        self.follow_theme(&ctx);
        ctx.request_repaint_after(Duration::from_millis(1000));

        // the × hides the window into the notification area (when set so); Quit of the icon really closes it
        if ctx.input(|i| i.viewport().close_requested()) {
            let s = self.c.settings.lock().unwrap().clone();
            if s.tray_on_close && !tray::QUITTING.load(std::sync::atomic::Ordering::Relaxed) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                tray::hide_main();
                self.page = Page::Apps;
            } else {
                tray::remove();
            }
        }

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
        if !st.busy.is_empty() || st.checking {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        let bg = self.backdrop();
        let mut acts = Vec::new();
        egui::Panel::top("header")
            .frame(egui::Frame::new().fill(bg).inner_margin(Margin {
                left: 28,
                right: 28,
                top: 14,
                bottom: 14,
            }))
            .show_separator_line(false)
            .show(ui, |ui| self.header(ui, &st, &mut acts));
        if let Some(t) = &self.toast
            && toast(ui.ctx(), &self.p, t.tone, &t.text, 20.0)
        {
            acts.push(Action::DismissToast);
        }
        let scroll = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(bg).inner_margin(Margin {
                left: 28,
                right: 28,
                top: 0,
                bottom: 4,
            }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            // more room under the last cards (the user, 2026-12-10)
                            .inner_margin(Margin {
                                left: 0,
                                right: 8,
                                top: 0,
                                bottom: 28,
                            })
                            .show(ui, |ui| match self.page {
                                Page::Apps => self.apps_page(ui, &st, &mut acts),
                                Page::Notes(id) => self.notes_page(ui, id, &st, &mut acts),
                                Page::Settings => {
                                    self.settings_page(ui, &mut acts);
                                    ui.add_space(14.0);
                                    self.about_page(ui, &mut acts);
                                }
                            });
                    })
            })
            .inner;
        // the cards as they are, without a toast under them or the notes of a version unfolded
        if self.hide_frames == 0
            && self.page == Page::Apps
            && self.toast.is_none()
            && self.notes_open.is_empty()
        {
            self.fit_height(&ctx, scroll.content_size.y - scroll.inner_rect.height());
        }
        self.act(acts);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.backdrop().to_normalized_gamma_f32()
    }
}

// ---------------------------------------------------------------------- helpers

/// Downloading (with its share) or installing, in place of the buttons.
fn phase_ui(ui: &mut egui::Ui, p: &Palette, phase: &Phase) {
    match phase {
        Phase::Download(f) => {
            if *f >= 0.0 {
                ui.label(
                    RichText::new(i18n::percent(format!("{:.0}", f * 100.0)))
                        .size(13.0)
                        .color(p.text2),
                );
                ui.add_space(4.0);
                progress(ui, p, *f, 120.0);
            } else {
                ui.add(egui::Spinner::new().size(16.0).color(p.accent_text));
            }
            ui.label(
                RichText::new(tr("Downloading", "Stahuji"))
                    .size(13.0)
                    .color(p.accent_text),
            );
        }
        Phase::Install => {
            ui.add(egui::Spinner::new().size(16.0).color(p.accent_text));
            ui.label(
                RichText::new(tr("Installing…", "Instaluji…"))
                    .size(13.0)
                    .color(p.accent_text),
            );
        }
    }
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

/// The top and the bottom of the work area (without the taskbar) of the display the window is on, in pixels.
fn work_area(hwnd: isize) -> Option<(f32, f32)> {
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
            .then_some((info.rcWork.top as f32, info.rcWork.bottom as f32))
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
