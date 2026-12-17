//! The parts of the window in the look of the other HeMi apps (Fluent, as in Windows 11), built from GPUI elements:
//! buttons, cards, section headers, a toggle switch, a combo box, an info bar, a toast.

use crate::theme::{Color32, Palette, fonts, glyph};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable, Size as UiSize};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub const CONTROL_RADIUS: f32 = 8.0;
pub const CARD_RADIUS: f32 = 10.0;

/// A click handler kept for later (the links of About).
pub type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A glyph of Segoe Fluent Icons.
pub fn glyph_el(g: char, size: f32, color: Color32) -> Div {
    div()
        .font_family(fonts().icons)
        .text_size(px(size))
        .line_height(px(size))
        .text_color(color)
        .child(g.to_string())
}

/// A glyph centred in a box of 32 × 32 (the place of an icon in a row).
#[allow(dead_code)]
pub fn glyph_box(g: char, size: f32, color: Color32) -> Div {
    div()
        .size(px(32.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(glyph_el(g, size, color))
}

/// Text of the body font.
pub fn text(s: impl Into<SharedString>, size: f32, color: Color32) -> Div {
    div()
        .font_family(fonts().body)
        .text_size(px(size))
        .text_color(color)
        .child(s.into())
}

/// Text of the body font on one line, cut with "…" when it does not fit.
pub fn line(s: impl Into<SharedString>, size: f32, color: Color32) -> Div {
    text(s, size, color).min_w_0().truncate()
}

/// Semibold text.
pub fn semibold(s: impl Into<SharedString>, size: f32, color: Color32) -> Div {
    text(s, size, color).font_weight(FontWeight::SEMIBOLD)
}

/// The large title of a page (Segoe UI Variable Display).
pub fn title(s: impl Into<SharedString>, color: Color32) -> Div {
    div()
        .font_family(fonts().display)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(28.0))
        .text_color(color)
        .child(s.into())
}

/// A small semibold header above cards.
pub fn section(p: &Palette, s: impl Into<SharedString>) -> Div {
    semibold(s, 14.0, p.text).pb(px(4.0))
}

/// A card of the settings of HeMiDock: the card color, a thin frame, rounded corners.
pub fn card(p: &Palette) -> Div {
    div()
        .w_full()
        .bg(p.card)
        .border_1()
        .border_color(p.card_stroke)
        .rounded(px(CARD_RADIUS))
        .pl(px(16.0))
        .pr(px(14.0))
        .py(px(10.0))
}

/// A row of a card: at least `height` high, the items centred vertically.
pub fn row(height: f32) -> Div {
    div()
        .w_full()
        .min_h(px(height))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
}

/// A spinner (ProgressRing) in the accent color.
pub fn spinner(p: &Palette, size: f32) -> impl IntoElement {
    Spinner::new()
        .color(p.accent_text.into())
        .with_size(UiSize::Size(px(size)))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Standard,
    Accent,
    Subtle,
}

/// A button of WinUI: 32 high, a fill, a frame with a darker bottom line, an icon of Segoe Fluent Icons before the
/// text.
pub struct Btn {
    id: ElementId,
    text: SharedString,
    icon: Option<char>,
    kind: Kind,
    enabled: bool,
    tint: Option<Color32>,
    tip: Option<SharedString>,
    width: Option<Length>,
    content: Option<AnyElement>,
}

impl Btn {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Btn {
            id: id.into(),
            text: text.into(),
            icon: None,
            kind: Kind::Standard,
            enabled: true,
            tint: None,
            tip: None,
            width: None,
            content: None,
        }
    }
    pub fn icon(mut self, g: char) -> Self {
        self.icon = Some(g);
        self
    }
    /// Drawn in place of the glyph (the GitHub mark, the icon of the website).
    pub fn content(mut self, e: impl IntoElement) -> Self {
        self.content = Some(e.into_any_element());
        self
    }
    pub fn accent(mut self) -> Self {
        self.kind = Kind::Accent;
        self
    }
    pub fn subtle(mut self) -> Self {
        self.kind = Kind::Subtle;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    /// The color of the icon (Force quit: the critical color).
    #[allow(dead_code)]
    pub fn tint(mut self, c: Color32) -> Self {
        self.tint = Some(c);
        self
    }
    pub fn tip(mut self, t: impl Into<SharedString>) -> Self {
        let t = t.into();
        if !t.is_empty() {
            self.tip = Some(t);
        }
        self
    }
    #[allow(dead_code)]
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = Some(w.into());
        self
    }

    pub fn render(
        self,
        p: &Palette,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let p = *p;
        let icon_only = self.text.is_empty();
        let (fill, hover, pressed, stroke, bottom, fg) = match (self.kind, self.enabled) {
            (Kind::Subtle, false) => (
                Color32::TRANSPARENT,
                Color32::TRANSPARENT,
                Color32::TRANSPARENT,
                None,
                None,
                p.text3,
            ),
            (_, false) => (
                p.control_disabled,
                p.control_disabled,
                p.control_disabled,
                Some(p.control_stroke),
                None,
                p.text3,
            ),
            (Kind::Accent, true) => (
                p.accent,
                p.accent_hover,
                p.accent_pressed,
                None,
                Some(Color32(if p.light { 0x0000_003C } else { 0x0000_0028 })),
                p.on_accent,
            ),
            (Kind::Standard, true) => (
                p.control,
                p.control_hover,
                p.control_pressed,
                Some(p.control_stroke),
                Some(p.control_stroke_bottom),
                p.text,
            ),
            (Kind::Subtle, true) => (
                Color32::TRANSPARENT,
                p.subtle_hover,
                p.subtle_pressed,
                None,
                None,
                p.text,
            ),
        };
        let icon_color = if self.enabled {
            self.tint.unwrap_or(fg)
        } else {
            fg
        };
        let enabled = self.enabled;
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .h(px(32.0))
            .min_w(px(32.0))
            .when(icon_only, |d| d.w(px(32.0)))
            .when_some(self.width, |d, w| d.w(w))
            .px(px(if icon_only { 0.0 } else { 12.0 }))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .rounded(px(CONTROL_RADIUS))
            .bg(fill)
            .when_some(stroke, |d, s| d.border_1().border_color(s))
            .when(enabled, |d| {
                d.hover(move |s| s.bg(hover))
                    .active(move |s| s.bg(pressed))
                    .on_click(on_click)
            })
            .when_some(self.icon, |d, g| d.child(glyph_el(g, 14.0, icon_color)))
            .when_some(self.content, |d, e| d.child(e))
            .when(!icon_only, |d| {
                d.child(
                    div()
                        .font_family(fonts().body)
                        .text_size(px(14.0))
                        .text_color(fg)
                        .whitespace_nowrap()
                        .child(self.text.clone()),
                )
            })
            // the darker line along the bottom of a button of WinUI (ControlElevationBorder)
            .when_some(bottom, |d, b| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(-1.0))
                        .left(px(CONTROL_RADIUS - 1.0))
                        .right(px(CONTROL_RADIUS - 1.0))
                        .h(px(1.0))
                        .bg(b),
                )
            })
            .when_some(self.tip, |d, t| {
                d.tooltip(move |window, cx| Tooltip::new(t.clone()).build(window, cx))
            })
    }
}

/// A ToggleSwitch of WinUI: a pill 40 × 20 with a knob, the accent color when on.
pub fn toggle(
    id: impl Into<ElementId>,
    p: &Palette,
    on: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let p = *p;
    div()
        .id(id)
        .flex_none()
        .w(px(40.0))
        .h(px(20.0))
        .rounded(px(10.0))
        .flex()
        .items_center()
        .px(px(4.0))
        .when(on, |d| {
            d.bg(p.accent)
                .justify_end()
                .hover(move |s| s.bg(p.accent_hover))
        })
        .when(!on, |d| {
            d.border_1()
                .border_color(p.text2)
                .justify_start()
                .hover(move |s| s.bg(p.subtle_hover))
        })
        .child(
            div()
                .size(px(12.0))
                .rounded(px(6.0))
                .bg(if on { p.on_accent } else { p.text2 }),
        )
        .on_click(on_click)
}

/// A row of a settings card with a toggle switch and "On" / "Off" before it.
pub fn toggle_row(
    id: &'static str,
    p: &Palette,
    label: &str,
    tip: Option<&str>,
    on: bool,
    words: (&str, &str),
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let label_el = div()
        .id(SharedString::from(format!("{id}-label")))
        .flex_1()
        .min_w_0()
        .child(line(label.to_string(), 14.0, p.text))
        .when_some(tip.map(|t| SharedString::from(t.to_string())), |d, t| {
            d.tooltip(move |window, cx| Tooltip::new(t.clone()).build(window, cx))
        });
    card(p).child(
        row(44.0)
            .child(label_el)
            .child(text(
                if on { words.0 } else { words.1 }.to_string(),
                14.0,
                p.text,
            ))
            .child(toggle(id, p, on, on_click)),
    )
}

/// A ComboBox of WinUI: a standard button with the chosen text and a chevron; the list opens below it while `open`.
#[allow(clippy::too_many_arguments)]
pub fn dropdown(
    id: &'static str,
    p: &Palette,
    current: usize,
    items: &[&str],
    width: f32,
    open: bool,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_close: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_choose: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let p = *p;
    let label = items.get(current).copied().unwrap_or("").to_string();
    let on_choose = std::rc::Rc::new(on_choose);
    let button = div()
        .id(id)
        .relative()
        .w(px(width))
        .h(px(32.0))
        .rounded(px(CONTROL_RADIUS))
        .bg(p.control)
        .border_1()
        .border_color(p.control_stroke)
        .hover(move |s| s.bg(p.control_hover))
        .active(move |s| s.bg(p.control_pressed))
        .pl(px(12.0))
        .pr(px(10.0))
        .flex()
        .flex_row()
        .items_center()
        .child(line(label, 14.0, p.text).flex_1())
        .child(glyph_el(glyph::CHEVRON_DOWN, 12.0, p.text2))
        .child(
            div()
                .absolute()
                .bottom(px(-1.0))
                .left(px(CONTROL_RADIUS - 1.0))
                .right(px(CONTROL_RADIUS - 1.0))
                .h(px(1.0))
                .bg(p.control_stroke_bottom),
        )
        .on_click(on_toggle);
    let mut wrap = div().relative().flex_none().child(button);
    if open {
        let list = div()
            .id(SharedString::from(format!("{id}-list")))
            .occlude()
            .w(px(width))
            .mt(px(4.0))
            .p(px(4.0))
            .rounded(px(CARD_RADIUS))
            .bg(p.dialog)
            .border_1()
            .border_color(p.card_stroke)
            .shadow_lg()
            .on_mouse_down_out(on_close)
            .children(items.iter().enumerate().map(|(i, item)| {
                let chosen = i == current;
                let choose = on_choose.clone();
                div()
                    .id(SharedString::from(format!("{id}-{i}")))
                    .relative()
                    .h(px(34.0))
                    .px(px(14.0))
                    .flex()
                    .items_center()
                    .rounded(px(CONTROL_RADIUS))
                    .when(chosen, |d| d.bg(p.subtle_pressed))
                    .hover(move |s| s.bg(p.subtle_hover))
                    .child(text(item.to_string(), 14.0, p.text))
                    .when(chosen, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(0.0))
                                .top(px(9.0))
                                .w(px(3.0))
                                .h(px(16.0))
                                .rounded(px(2.0))
                                .bg(p.accent),
                        )
                    })
                    .on_click(move |_, window, cx| choose(i, window, cx))
            }));
        wrap = wrap.child(deferred(anchored().snap_to_window().child(list)).with_priority(1));
    }
    wrap
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Success,
    Caution,
    Critical,
}

fn tone_colors(p: &Palette, tone: Tone) -> (Color32, Color32, char) {
    match tone {
        Tone::Success => (p.success_bg, p.success, glyph::COMPLETED),
        Tone::Caution => (p.caution_bg, p.caution, glyph::WARNING),
        Tone::Critical => (p.critical_bg, p.critical, glyph::ERROR),
    }
}

/// An InfoBar of WinUI: a colored strip with an icon.
pub fn info_bar(p: &Palette, tone: Tone, message: &str) -> Div {
    let (bg, fg, g) = tone_colors(p, tone);
    div()
        .w_full()
        .bg(bg)
        .border_1()
        .border_color(p.card_stroke)
        .rounded(px(CONTROL_RADIUS))
        .pl(px(14.0))
        .pr(px(6.0))
        .py(px(6.0))
        .child(
            row(32.0)
                .child(glyph_el(g, 16.0, fg))
                .child(text(message.to_string(), 13.0, p.text).flex_1().min_w_0()),
        )
}

/// A short notice floating above the bottom of the window: a shadow, an icon, the text and a close button.
pub fn toast(
    p: &Palette,
    tone: Tone,
    message: &str,
    bottom: f32,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let (_, fg, g) = tone_colors(p, tone);
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(bottom))
        .flex()
        .justify_center()
        .px(px(24.0))
        .child(
            div()
                .id("toast")
                .occlude()
                .max_w(px(520.0))
                .bg(p.dialog)
                .border_1()
                .border_color(p.card_stroke)
                .rounded(px(CARD_RADIUS))
                .shadow_lg()
                .pl(px(14.0))
                .pr(px(6.0))
                .py(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(glyph_el(g, 16.0, fg))
                .child(text(message.to_string(), 13.0, p.text).flex_1().min_w_0())
                .child(
                    Btn::new("toast-close", "")
                        .icon(glyph::CLOSE)
                        .subtle()
                        .render(p, on_close),
                ),
        )
}

/// Buttons of the same width side by side, filling the row (the links of About); in a narrow window they wrap.
pub fn button_row(p: &Palette, items: Vec<(SharedString, SharedString, OnClick)>) -> Div {
    div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(8.0))
        .children(
            items
                .into_iter()
                .enumerate()
                .map(|(i, (label, tip, click))| {
                    Btn::new(SharedString::from(format!("link-{i}")), label)
                        .tip(tip)
                        .render(p, move |e, w, cx| click(e, w, cx))
                        .flex_1()
                        .min_w(px(150.0))
                }),
        )
}

/// A ProgressBar of WinUI: a thin track with the done part in the accent color.
pub fn progress(p: &Palette, done: f32, width: f32) -> Div {
    let w = width * done.clamp(0.0, 1.0);
    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(4.0))
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(1.5))
                .h(px(1.0))
                .bg(p.text3),
        )
        .when(w > 0.0, |d| {
            d.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(w))
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(p.accent),
            )
        })
}

/// What a menu item does.
pub type OnPick = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// An item of a menu or a line between groups.
pub enum MenuEntry {
    Item { glyph: char, text: SharedString, pick: OnPick },
    Line,
}

pub const MENU_WIDTH: f32 = 260.0;
/// Room around the box of the menu for its shadow (its window is transparent there).
pub const MENU_MARGIN: f32 = 12.0;
const MENU_ROW: f32 = 34.0;
const MENU_PAD: f32 = 4.0;

/// The height of the box of a menu with these items.
pub fn menu_height(items: &[MenuEntry]) -> f32 {
    items
        .iter()
        .map(|i| if matches!(i, MenuEntry::Line) { 9.0 } else { MENU_ROW })
        .sum::<f32>()
        + 2.0 * MENU_PAD
        + 2.0
}

/// The box of a menu in the look of Windows 11 (as the menus of HeMiDock and HeMiPad): rows of 34 with a glyph on
/// the left, thin lines between groups, rounded corners and a shadow. A click on an item closes the menu first.
pub fn menu_box(p: &Palette, items: &[MenuEntry], close: OnPick) -> Stateful<Div> {
    let p = *p;
    let mut list = div()
        .id("menu")
        .occlude()
        .w(px(MENU_WIDTH))
        .p(px(MENU_PAD))
        .rounded(px(CONTROL_RADIUS))
        .bg(p.dialog)
        .border_1()
        .border_color(p.card_stroke)
        .shadow_md()
        .flex()
        .flex_col()
        .font_family(fonts().body);
    for (i, entry) in items.iter().enumerate() {
        match entry {
            MenuEntry::Line => {
                list = list.child(
                    div()
                        .h(px(9.0))
                        .flex()
                        .items_center()
                        .child(div().w_full().h(px(1.0)).bg(p.card_stroke)),
                );
            }
            MenuEntry::Item { glyph, text: label, pick } => {
                let (pick, close) = (pick.clone(), close.clone());
                list = list.child(
                    div()
                        .id(("menu-item", i))
                        .h(px(MENU_ROW))
                        .flex_none()
                        .px(px(10.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .rounded(px(CONTROL_RADIUS - 2.0))
                        .hover(move |s| s.bg(p.subtle_hover))
                        .active(move |s| s.bg(p.subtle_pressed))
                        .on_click(move |_, window, cx| {
                            close(window, cx);
                            pick(window, cx);
                        })
                        .child(glyph_el(*glyph, 16.0, p.text).w(px(16.0)).flex_none())
                        .child(text(label.clone(), 14.0, p.text).flex_1().min_w_0().truncate()),
                );
            }
        }
    }
    list
}
