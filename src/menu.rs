//! The menu of the icon in the notification area: a small window in the look of Windows 11 (as the menus of HeMiDock
//! and HeMiPad) instead of the menu of Win32. It closes when picked, with Esc or when another window comes in front.

use crate::i18n::tr;
use crate::theme::{Palette, glyph};
use crate::tray::{self, Event};
use crate::ui::{self, MenuEntry, OnPick};
use gpui_kit::*;
use std::rc::Rc;
use std::sync::atomic::Ordering;

pub struct TrayMenu {
    p: Palette,
    items: Vec<MenuEntry>,
    focus: FocusHandle,
}

/// Opens the menu by the cursor (`at`, in pixels of the screen).
pub fn open(at: (i32, i32), p: Palette, cx: &mut App) -> Task<Result<WindowHandle<TrayMenu>>> {
    let items = vec![
        MenuEntry::Item {
            glyph: glyph::OPEN,
            text: tr("Open HeMi Launcher", "Otevřít HeMi Launcher").into(),
            pick: Rc::new(|_, _| {
                tray::show_main();
                tray::send(Event::Open);
            }),
        },
        MenuEntry::Item {
            glyph: glyph::REFRESH,
            text: tr("Check for updates", "Zkontrolovat aktualizace").into(),
            pick: Rc::new(|_, _| tray::send(Event::Check)),
        },
        MenuEntry::Line,
        MenuEntry::Item {
            glyph: glyph::QUIT,
            text: tr("Quit", "Ukončit").into(),
            pick: Rc::new(|_, _| {
                tray::QUITTING.store(true, Ordering::Relaxed);
                // the window of the app ends the app when it gets this
                tray::send(Event::Quit);
            }),
        },
    ];
    let m = ui::MENU_MARGIN;
    let (w, h) = (ui::MENU_WIDTH + 2.0 * m, ui::menu_height(&items) + 2.0 * m);
    let (bounds, display_id) = place(at, w, h, m, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            // in front (the launcher is, through its icon): only then a click elsewhere takes the activation away
            window.activate_window();
            window.focus(&focus, cx);
            // another window in front (a click beside the menu): it closes, as menus do
            cx.observe_window_activation(window, |_, window, _| {
                if !window.is_window_active() {
                    window.remove_window();
                }
            })
            .detach();
            TrayMenu { p, items, focus }
        })
    })
}

/// Where the window of the menu goes, in the logical pixels of its display: the corner of the box at the cursor, up
/// and to the right of it as the menus by the taskbar, kept on the screen.
fn place(at: (i32, i32), w: f32, h: f32, m: f32, cx: &App) -> (Bounds<Pixels>, Option<DisplayId>) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    // SAFETY: plain data filled by Windows; MONITORINFO with its size set, all values live through the calls.
    let (screen, work, dpi) = unsafe {
        let mon = MonitorFromPoint(POINT { x: at.0, y: at.1 }, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut info);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (info.rcMonitor, info.rcWork, dx.max(48))
    };
    let s = dpi as f32 / 96.0;
    let (pw, ph, pm) = (w * s, h * s, m * s);
    let (x, y) = (at.0 as f32, at.1 as f32);
    let mut left = x - pm;
    if left + pw - pm > work.right as f32 {
        left = x - pw + pm;
    }
    let mut top = y - ph + pm;
    if top + pm < work.top as f32 {
        top = y - pm;
    }
    let left = left.clamp(screen.left as f32, (screen.right as f32 - pw).max(screen.left as f32));
    let top = top.clamp(screen.top as f32, (screen.bottom as f32 - ph).max(screen.top as f32));
    let center = point(px((left + pw / 2.0) / s), px((top + ph / 2.0) / s));
    let display = cx
        .displays()
        .into_iter()
        .find(|d| d.bounds().contains(&center))
        .map(|d| d.id());
    (
        Bounds::new(point(px(left / s), px(top / s)), size(px(w), px(h))),
        display,
    )
}

impl Render for TrayMenu {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let close: OnPick = Rc::new(|window, _| window.remove_window());
        div()
            .id("tray-menu")
            .track_focus(&self.focus)
            .size_full()
            .p(px(ui::MENU_MARGIN))
            .on_key_down(|e, window, _| {
                if e.keystroke.key == "escape" {
                    window.remove_window();
                }
            })
            // the room for the shadow belongs to the window: a click there closes the menu as a click beside it
            .on_mouse_down(MouseButton::Left, |_, window, _| window.remove_window())
            .on_mouse_down(MouseButton::Right, |_, window, _| window.remove_window())
            .child(ui::menu_box(&self.p, &self.items, close))
    }
}
