//! The look of the HeMi apps (Fluent, as in Windows 11) for GPUI: the colors of the Windows 11 theme, the accent color,
//! Segoe UI Variable and Segoe Fluent Icons, the title bar of Windows in the theme of the window over Mica.
//!
//! Light / dark and the accent: the own setting of the app, else Windows.

use std::ptr::null_mut;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    RegGetValueW,
};

/// A color as 0xRRGGBBAA (what `gpui::rgba` takes).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Color32(pub u32);

impl Color32 {
    pub const TRANSPARENT: Color32 = Color32(0);
    pub fn r(self) -> u8 {
        (self.0 >> 24) as u8
    }
    pub fn g(self) -> u8 {
        (self.0 >> 16) as u8
    }
    pub fn b(self) -> u8 {
        (self.0 >> 8) as u8
    }
    pub fn a(self) -> u8 {
        self.0 as u8
    }
    /// The same color with this alpha (0..=255).
    pub fn alpha(self, a: u8) -> Color32 {
        Color32(self.0 & 0xFFFF_FF00 | u32::from(a))
    }
}

impl From<Color32> for gpui_kit::Hsla {
    fn from(c: Color32) -> Self {
        gpui_kit::rgba(c.0).into()
    }
}

impl From<Color32> for gpui_kit::Rgba {
    fn from(c: Color32) -> Self {
        gpui_kit::rgba(c.0)
    }
}

impl From<Color32> for gpui_kit::Fill {
    fn from(c: Color32) -> Self {
        gpui_kit::Fill::Color(gpui_kit::Hsla::from(c).into())
    }
}

const WHITE: Color32 = Color32(0xFFFF_FFFF);
const BLACK: Color32 = Color32(0x0000_00FF);

const fn black_alpha(a: u8) -> Color32 {
    Color32(a as u32)
}

const fn white_alpha(a: u8) -> Color32 {
    Color32(0xFFFF_FF00 | a as u32)
}

/// The fonts of Windows: Segoe UI Variable (Windows 11) else Segoe UI; Segoe Fluent Icons (Windows 11) else Segoe MDL2
/// Assets (Windows 10).
pub struct Fonts {
    pub body: &'static str,
    pub display: &'static str,
    pub icons: &'static str,
}

pub fn fonts() -> &'static Fonts {
    static FONTS: std::sync::OnceLock<Fonts> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        let dir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()) + r"\Fonts\";
        let has = |f: &str| std::path::Path::new(&format!("{dir}{f}")).is_file();
        let variable = has("SegUIVar.ttf");
        Fonts {
            body: if variable {
                "Segoe UI Variable Text"
            } else {
                "Segoe UI"
            },
            display: if variable {
                "Segoe UI Variable Display"
            } else {
                "Segoe UI"
            },
            icons: if has("SegoeIcons.ttf") {
                "Segoe Fluent Icons"
            } else {
                "Segoe MDL2 Assets"
            },
        }
    })
}

/// Segoe Fluent Icons.
pub mod glyph {
    pub const CHEVRON_DOWN: char = '\u{E70D}';
    pub const CHEVRON_RIGHT: char = '\u{E76C}';
    pub const CLOSE: char = '\u{E711}';
    pub const COMPLETED: char = '\u{E930}';
    pub const BACK: char = '\u{E72B}';
    pub const WARNING: char = '\u{E7BA}';
    pub const ERROR: char = '\u{EA39}';
    pub const DELETE: char = '\u{E74D}';
    pub const SETTINGS: char = '\u{E713}';
    pub const REFRESH: char = '\u{E72C}';
    pub const GLOBE: char = '\u{E774}';
    pub const NOTES: char = '\u{E8A5}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const OPEN: char = '\u{E8A7}';
    pub const QUIT: char = '\u{E7E8}';
}

/// Everything the colors depend on; read again every few seconds and compared.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Source {
    pub light: bool,
    /// Light3, Light2, Light1, accent, Dark1, Dark2, Dark3
    pub accent: [Color32; 7],
}

/// The colors of the window. Over Mica the page has no fill of its own (`bg` is for the dialogs and the overlays).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    pub light: bool,
    pub bg: Color32,
    pub card: Color32,
    pub card_stroke: Color32,
    pub dialog: Color32,
    pub dialog_foot: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_pressed: Color32,
    pub control_stroke: Color32,
    pub control_stroke_bottom: Color32,
    pub control_disabled: Color32,
    pub subtle_hover: Color32,
    pub subtle_pressed: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub on_accent: Color32,
    pub accent_text: Color32,
    pub critical: Color32,
    pub critical_bg: Color32,
    pub success: Color32,
    pub success_bg: Color32,
    pub caution: Color32,
    pub caution_bg: Color32,
    pub info_bg: Color32,
    pub smoke: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32((r as u32) << 24 | (g as u32) << 16 | (b as u32) << 8 | 0xFF)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub fn palette(s: &Source) -> Palette {
    let a = s.accent;
    if s.light {
        let bg = rgb(243, 243, 243);
        let accent = a[4];
        Palette {
            light: true,
            bg,
            card: white_alpha(0xB3),
            card_stroke: black_alpha(0x0F),
            dialog: rgb(255, 255, 255),
            dialog_foot: rgb(243, 243, 243),
            text: rgb(27, 27, 27),
            text2: rgb(96, 96, 96),
            text3: rgb(142, 142, 142),
            control: rgb(253, 253, 253),
            control_hover: rgb(248, 248, 248),
            control_pressed: rgb(245, 245, 245),
            control_stroke: rgb(229, 229, 229),
            control_stroke_bottom: rgb(204, 204, 204),
            control_disabled: rgb(245, 245, 245),
            subtle_hover: black_alpha(10),
            subtle_pressed: black_alpha(6),
            accent,
            accent_hover: mix(accent, bg, 0.10),
            accent_pressed: mix(accent, bg, 0.20),
            on_accent: WHITE,
            accent_text: a[5],
            critical: rgb(196, 43, 28),
            critical_bg: rgb(253, 231, 233),
            success: rgb(15, 123, 15),
            success_bg: rgb(223, 246, 221),
            caution: rgb(157, 93, 0),
            caution_bg: rgb(255, 244, 206),
            info_bg: rgb(246, 246, 246),
            smoke: black_alpha(77),
        }
    } else {
        let bg = rgb(32, 32, 32);
        let accent = a[1];
        Palette {
            light: false,
            bg,
            card: white_alpha(0x0D),
            card_stroke: black_alpha(0x19),
            dialog: rgb(43, 43, 43),
            dialog_foot: rgb(32, 32, 32),
            text: rgb(255, 255, 255),
            text2: rgb(200, 200, 200),
            text3: rgb(139, 139, 139),
            control: rgb(50, 50, 50),
            control_hover: rgb(56, 56, 56),
            control_pressed: rgb(45, 45, 45),
            control_stroke: rgb(58, 58, 58),
            control_stroke_bottom: rgb(48, 48, 48),
            control_disabled: rgb(46, 46, 46),
            subtle_hover: white_alpha(15),
            subtle_pressed: white_alpha(10),
            accent,
            accent_hover: mix(accent, bg, 0.10),
            accent_pressed: mix(accent, bg, 0.20),
            on_accent: BLACK,
            accent_text: a[0],
            critical: rgb(255, 153, 164),
            critical_bg: rgb(68, 39, 38),
            success: rgb(108, 203, 95),
            success_bg: rgb(57, 61, 27),
            caution: rgb(252, 225, 0),
            caution_bg: rgb(67, 53, 25),
            info_bg: rgb(39, 39, 39),
            smoke: black_alpha(77),
        }
    }
}

// ---------------------------------------------------------------- where the colors come from

fn reg_dword(key: &str, value: &str) -> Option<u32> {
    let (k, v) = (crate::reg::wide(key), crate::reg::wide(value));
    let mut data = 0u32;
    let mut size = 4u32;
    // SAFETY: the names end with a NUL; the out buffer is one u32 and `size` says 4 bytes
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            v.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            &mut data as *mut u32 as _,
            &mut size,
        )
    };
    (r == 0).then_some(data)
}

fn reg_binary(key: &str, value: &str) -> Option<Vec<u8>> {
    let (k, v) = (crate::reg::wide(key), crate::reg::wide(value));
    let mut data = vec![0u8; 64];
    let mut size = data.len() as u32;
    // SAFETY: the names end with a NUL; `size` is the size of the buffer in bytes
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            v.as_ptr(),
            RRF_RT_REG_BINARY,
            null_mut(),
            data.as_mut_ptr() as _,
            &mut size,
        )
    };
    (r == 0).then(|| {
        data.truncate(size as usize);
        data
    })
}

fn shades(base: Color32) -> [Color32; 7] {
    let (w, b) = (WHITE, BLACK);
    [
        mix(base, w, 0.72),
        mix(base, w, 0.5),
        mix(base, w, 0.25),
        base,
        mix(base, b, 0.2),
        mix(base, b, 0.4),
        mix(base, b, 0.6),
    ]
}

/// `mode`: the theme chosen in the app (0 automatic – as Windows; 1 light; 2 dark).
pub fn read_source(mode: u8) -> Source {
    // each app has its own look: "as Windows" is the light / dark mode and the accent color of Windows
    let theme_mode = match mode {
        1 | 2 => i32::from(mode),
        _ => 0,
    };
    // Debug builds only: HEMI_THEME=light / dark for screenshots, without changing Windows
    let theme_mode = match std::env::var("HEMI_THEME")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .as_deref()
    {
        Some("light") => 1,
        Some("dark") => 2,
        _ => theme_mode,
    };
    let light = match theme_mode {
        1 => true,
        2 => false,
        _ => {
            reg_dword(
                r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "AppsUseLightTheme",
            )
            .unwrap_or(1)
                != 0
        }
    };

    let accent = match reg_binary(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
        "AccentPalette",
    ) {
        Some(p) if p.len() >= 28 => {
            std::array::from_fn(|i| rgb(p[i * 4], p[i * 4 + 1], p[i * 4 + 2]))
        }
        _ => shades(rgb(0x00, 0x78, 0xD4)),
    };
    Source { light, accent }
}

// ---------------------------------------------------------------- the window

/// The title bar of Windows dark or light with the theme (Mica shows through it and the page).
pub fn style_window(hwnd: isize, p: &Palette) {
    if hwnd == 0 {
        return;
    }
    let dark: i32 = (!p.light) as i32;
    // SAFETY: the value is a 4-byte local that lives through the call (a wrong window only makes the call fail)
    unsafe {
        DwmSetWindowAttribute(
            hwnd as HWND,
            DWMWA_USE_IMMERSIVE_DARK_MODE as _,
            &dark as *const i32 as _,
            4,
        );
    }
}

/// Mica behind the window: Windows 11 22H2 and newer (the system backdrop of DWM); older Windows get the plain color.
pub fn mica() -> bool {
    static MICA: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MICA.get_or_init(|| {
        let (k, v) = (
            crate::reg::wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            crate::reg::wide("CurrentBuildNumber"),
        );
        let mut data = [0u16; 16];
        let mut size = std::mem::size_of_val(&data) as u32;
        // SAFETY: NUL-ended names; `size` is the size of `data` in bytes, so the API writes no more (longer fails)
        let ok = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                k.as_ptr(),
                v.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                data.as_mut_ptr() as _,
                &mut size,
            )
        } == 0;
        let n = data.iter().position(|&c| c == 0).unwrap_or(data.len());
        ok && String::from_utf16_lossy(&data[..n])
            .trim()
            .parse::<u32>()
            .is_ok_and(|b| b >= 22621)
    })
}
