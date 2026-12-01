//! Languages: English by default, Czech when the display language of Windows is Czech.

use std::sync::OnceLock;
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// The language chosen in the settings: 0 = as Windows, 1 = English, 2 = Czech.
static CHOICE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set(choice: u8) {
    CHOICE.store(choice.min(2), std::sync::atomic::Ordering::Relaxed);
}

/// True when the app speaks Czech: chosen in the settings, else as the display language of Windows (primary language 0x05).
pub fn cz() -> bool {
    match CHOICE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => return false,
        2 => return true,
        _ => {}
    }
    static CZ: OnceLock<bool> = OnceLock::new();
    *CZ.get_or_init(|| {
        // Debug builds only: HEMILAUNCHER_LANG=en / cs to test the other language on this PC
        if cfg!(debug_assertions) {
            match std::env::var("HEMILAUNCHER_LANG").as_deref() {
                Ok("en") => return false,
                Ok("cs") => return true,
                _ => {}
            }
        }
        // SAFETY: no arguments, it only returns a number.
        (unsafe { GetUserDefaultUILanguage() } & 0x3FF) == 0x05
    })
}

/// The text in the language of the app.
pub fn tr<'a>(en: &'a str, cs: &'a str) -> &'a str {
    if cz() { cs } else { en }
}

/// The form of a word for a count, by the Czech rule: 1 → `one`, 2–4 → `few`, else `many` (English: `few` = `many`).
pub fn plural<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    match n {
        1 => one,
        2..=4 => few,
        _ => many,
    }
}

/// A share in %: "42 %" in Czech, "42%" in English.
pub fn percent(n: impl std::fmt::Display) -> String {
    if cz() {
        format!("{n} %")
    } else {
        format!("{n}%")
    }
}

/// A date from GitHub ("2026-11-23"): as it is in English, "23. 11. 2026" in Czech.
pub fn date(iso: &str) -> String {
    let parts: Vec<u32> = iso.split('-').filter_map(|p| p.parse().ok()).collect();
    match parts[..] {
        [y, m, d] if cz() => format!("{d}. {m}. {y}"),
        _ => iso.to_string(),
    }
}

/// One language for all HeMi apps (idea from WinRust, MIT/Apache-2.0): %AppData%\HeMi\language.txt holds auto, en or cs.
/// A language picked in any HeMi app is written there, and the running apps switch to it at once, without a restart.
const SHARED_KEYS: [&str; 3] = ["auto", "en", "cs"];

fn shared_file() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|d| {
        std::path::PathBuf::from(d)
            .join("HeMi")
            .join("language.txt")
    })
}

fn shared_time() -> Option<std::time::SystemTime> {
    std::fs::metadata(shared_file()?).ok()?.modified().ok()
}

/// The language shared by the HeMi apps (0 = as Windows, 1 = English, 2 = Czech), if one was picked yet.
pub fn read_shared() -> Option<u8> {
    let text = std::fs::read_to_string(shared_file()?).ok()?;
    SHARED_KEYS
        .iter()
        .position(|k| text.trim().eq_ignore_ascii_case(k))
        .map(|i| i as u8)
}

/// The language picked in this app, for the other HeMi apps.
pub fn write_shared(choice: u8) {
    let choice = choice.min(2);
    let Some(file) = shared_file() else { return };
    if read_shared() == Some(choice) {
        return;
    }
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, SHARED_KEYS[choice as usize]);
}

/// The language the app speaks now (0 = as Windows, 1 = English, 2 = Czech).
pub fn choice() -> u8 {
    CHOICE.load(std::sync::atomic::Ordering::Relaxed)
}

/// At the start: the shared language wins over the app's own setting; the file is made from it when there is none.
pub fn start_shared(own: u8) -> u8 {
    let choice = match read_shared() {
        Some(c) => c,
        None => {
            write_shared(own);
            own
        }
    };
    set(choice);
    choice
}

/// Follows the shared language: a thread looks at the time of the file once a second; a change switches the texts and redraws.
pub fn watch_shared(ctx: &eframe::egui::Context) {
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new()
        .name("language".into())
        .spawn(move || {
            let mut seen = shared_time();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let now = shared_time();
                if now == seen {
                    continue;
                }
                seen = now;
                if let Some(c) = read_shared().filter(|&c| c != choice()) {
                    set(c);
                    ctx.request_repaint();
                }
            }
        });
}
