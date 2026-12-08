//! A notification of Windows under the name and icon of HeMi Launcher (its own app id), and the state the other HeMi apps
//! read: %AppData%\HeMi\HeMiLauncher\Config\updates.txt – one line "<id> <new version>" per app with an update (HeMiDock shows
//! them as a status icon that opens the launcher).

use std::path::PathBuf;

const APP_ID: &str = "HeMi.HeMiLauncher";
/// Started from a click on its notification: the window comes up.
pub const SHOW: &str = "--show";

fn local_dir() -> PathBuf {
    crate::settings::config_dir()
}

pub fn toast(title: &str, text: &str) -> bool {
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::HSTRING;
    // the icon: from the shortcut of the launcher in Start (it carries the same app id), so from the exe itself – no
    // picture file beside it any more (the user's wish, 2026-12-08); the one of older versions goes
    let key = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
    crate::reg::write_user(&key, "DisplayName", "HeMi Launcher");
    crate::reg::delete_user(&key, "IconUri");
    let _ = std::fs::remove_file(local_dir().join("HeMiLauncher.png"));
    // a click on the notification (also later in the notification centre) opens the link hemilauncher: – it starts
    // the launcher, which brings up the window of the running one
    if let Ok(exe) = std::env::current_exe() {
        let proto = r"Software\Classes\hemilauncher";
        crate::reg::write_user(proto, "", "URL:HeMi Launcher");
        crate::reg::write_user(proto, "URL Protocol", "");
        crate::reg::write_user(
            &format!(r"{proto}\shell\open\command"),
            "",
            &format!("\"{}\" {SHOW}", exe.display()),
        );
    }
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let xml = format!(
        r#"<toast activationType="protocol" launch="hemilauncher:updates"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual></toast>"#,
        esc(title),
        esc(text)
    );
    (|| -> windows::core::Result<()> {
        // SAFETY: WinRT for this thread; "already initialized" (also in another mode) is fine, so the result is not needed.
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml))?;
        let note = ToastNotification::CreateToastNotification(&doc)?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&note)
    })()
    .is_ok()
}

/// The apps with an update, for the other HeMi apps (empty: all up to date).
pub fn write_updates(updates: &[(&str, String)]) {
    let _ = std::fs::create_dir_all(local_dir());
    let text: String = updates
        .iter()
        .map(|(id, v)| format!("{id} {v}\n"))
        .collect();
    let _ = std::fs::write(local_dir().join("updates.txt"), text);
}

fn self_update_mark() -> PathBuf {
    local_dir().join("self-update.txt")
}

/// Before the launcher updates itself in the background: the version it leaves.
pub fn mark_self_update() {
    let _ = std::fs::write(self_update_mark(), env!("CARGO_PKG_VERSION"));
}

/// At the start (or when the update failed): the mark gone; a newer version than the marked one tells it updated
/// itself in the background.
pub fn self_updated() {
    let mark = self_update_mark();
    let Ok(old) = std::fs::read_to_string(&mark) else {
        return;
    };
    let _ = std::fs::remove_file(&mark);
    if old.trim() != env!("CARGO_PKG_VERSION") {
        toast(
            crate::i18n::tr("Updated in the background", "Aktualizováno na pozadí"),
            &format!(
                "HeMi Launcher {} {}",
                crate::i18n::tr("updated to", "aktualizován na"),
                env!("CARGO_PKG_VERSION")
            ),
        );
    }
}
