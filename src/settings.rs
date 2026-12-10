//! What HeMi Launcher remembers (%AppData%\HeMi\HeMiLauncher\settings.ini), the start with Windows (the Run value of the user)
//! and the place the other HeMi apps find it by (HKCU\Software\HeMi\HeMiLauncher, value Path).

use crate::reg;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    /// Look for new versions after the start and every few hours.
    pub auto_check: bool,
    /// How often (hours, one of CHECK_HOURS), chosen in the settings (the user, 2026-11-25).
    pub check_hours: u32,
    /// Install them by itself (in the background, quietly).
    pub auto_install: bool,
    /// A notification of Windows when there are new versions.
    pub notify: bool,
    /// The × of the window hides it into the notification area (the launcher keeps watching).
    pub tray_on_close: bool,
    /// Where the portable versions go (empty: the Downloads folder).
    pub portable_dir: String,
    /// The folder chosen for the portable version of an app when it was downloaded (Id → folder; the user,
    /// 2026-11-27: Portable asks where to save it). The launcher looks for it and updates it there.
    pub portable_dirs: std::collections::BTreeMap<String, String>,
    /// What the launcher does written to Logs\log-<day>.txt in data_dir (log.rs) – off unless switched on.
    pub logging: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            auto_check: true,
            check_hours: 4,
            auto_install: false,
            notify: true,
            tray_on_close: true,
            portable_dir: String::new(),
            portable_dirs: Default::default(),
            logging: false,
        }
    }
}

/// Explorer by its full path (%SystemRoot%\explorer.exe), never one found in the current folder or the PATH.
pub fn explorer() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("explorer.exe")
}

/// The choices of how often the launcher looks for new versions (hours).
pub const CHECK_HOURS: [u32; 5] = [1, 2, 4, 12, 24];

pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("HeMi")
        .join("HeMiLauncher")
}

/// %AppData%\HeMi\HeMiLauncher\Config – the settings, the downloads and updates.txt, apart from the
/// app and its logs (the user's wish, 2026-12). What older versions kept in the data folder itself is moved there once.
pub fn config_dir() -> PathBuf {
    let base = data_dir();
    let config = base.join("Config");
    if !config.is_dir() {
        let _ = std::fs::create_dir_all(&config);
        for name in [
            "settings.ini",
            "appearance.ini",
            "updates.txt",
            "vlc-intf.txt",
            "downloads",
        ] {
            let _ = std::fs::rename(base.join(name), config.join(name));
        }
    }
    config
}

/// %AppData%\HeMi\HeMiLauncher\cache – the answers of GitHub, beside the app (the user's wish, 2026-12-08: not in
/// Config); the one of 1.8 in Config is moved here once.
pub fn cache_dir() -> PathBuf {
    let cache = data_dir().join("cache");
    let old = data_dir().join("Config").join("cache");
    if !cache.is_dir() && old.is_dir() {
        let _ = std::fs::rename(&old, &cache);
    }
    cache
}

fn file() -> PathBuf {
    config_dir().join("settings.ini")
}

impl Settings {
    /// Where the portable versions go: the folder chosen in the settings, else the Downloads folder.
    pub fn portable(&self) -> PathBuf {
        if self.portable_dir.trim().is_empty() {
            downloads()
        } else {
            PathBuf::from(self.portable_dir.trim())
        }
    }

    /// Where the portable version of an app is: the folder chosen when it was downloaded, else [`Self::portable`].
    pub fn portable_for(&self, id: &str) -> PathBuf {
        self.portable_dirs
            .get(id)
            .map(|d| PathBuf::from(d.trim()))
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or_else(|| self.portable())
    }

    pub fn load() -> Settings {
        let mut s = Settings::read_file();
        s.take_setup_choice();
        crate::log::enable(s.logging);
        s
    }

    /// What was chosen in the installer (Updates: look for them, install them): it writes it to
    /// HKCU\Software\HeMi\HeMiLauncher instead of starting the launcher; taken into the settings once and removed.
    fn take_setup_choice(&mut self) {
        const KEY: &str = r"Software\HeMi\HeMiLauncher";
        let check = reg::read(false, KEY, "SetupAutoCheck");
        let install = reg::read(false, KEY, "SetupAutoInstall");
        if check.is_none() && install.is_none() {
            return;
        }
        if let Some(v) = check {
            self.auto_check = v.trim() == "1";
        }
        if let Some(v) = install {
            self.auto_install = v.trim() == "1";
        }
        // at the start, without a window yet: not saved, the choice is still used now (and saved with the next change)
        let _ = self.save();
        reg::delete_user(KEY, "SetupAutoCheck");
        reg::delete_user(KEY, "SetupAutoInstall");
    }

    fn read_file() -> Settings {
        let mut s = Settings::default();
        let Ok(text) = std::fs::read_to_string(file()) else {
            return s;
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let b = v.trim() == "1";
            match k.trim() {
                "AutoCheck" => s.auto_check = b,
                "CheckHours" => {
                    if let Ok(h) = v.trim().parse::<u32>()
                        && CHECK_HOURS.contains(&h)
                    {
                        s.check_hours = h;
                    }
                }
                "AutoInstall" => s.auto_install = b,
                "Notify" => s.notify = b,
                "TrayOnClose" => s.tray_on_close = b,
                "PortableDir" => s.portable_dir = v.trim().to_string(),
                "Logging" => s.logging = b,
                k => {
                    if let Some(id) = k.strip_prefix("PortableDir.")
                        && !v.trim().is_empty()
                    {
                        s.portable_dirs.insert(id.to_string(), v.trim().to_string());
                    }
                }
            }
        }
        s
    }

    /// Writes the settings; the error is for the window to show.
    pub fn save(&self) -> Result<(), String> {
        let b = |v: bool| if v { "1" } else { "0" };
        let mut text = format!(
            "AutoCheck={}\nCheckHours={}\nAutoInstall={}\nNotify={}\nTrayOnClose={}\nPortableDir={}\nLogging={}\n",
            b(self.auto_check),
            self.check_hours,
            b(self.auto_install),
            b(self.notify),
            b(self.tray_on_close),
            self.portable_dir,
            b(self.logging)
        );
        for (id, dir) in &self.portable_dirs {
            text.push_str(&format!("PortableDir.{id}={dir}\n"));
        }
        let failed = |e: std::io::Error| {
            format!(
                "{} ({e})",
                crate::i18n::tr("The settings could not be saved", "Nastavení nešlo uložit")
            )
        };
        std::fs::create_dir_all(config_dir()).map_err(failed)?;
        std::fs::write(file(), text).map_err(failed)
    }
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "HeMiLauncher";
const APPROVED_RUN: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_FOLDER: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
const LINK: &str = "HeMi Launcher.lnk";
/// Started with Windows: hidden in the notification area, looking for updates.
pub const TRAY: &str = "--tray";

/// The shortcut in the folder Startup of the user.
fn link_path() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Startup, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath};
    // SAFETY: the text Windows gives is copied and freed.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Startup, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0.cast()));
        s.map(|s| PathBuf::from(s).join(LINK))
    }
}

/// Where the shortcut leads (none without it).
fn link_target(link: &std::path::Path) -> Option<String> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};
    // SAFETY: COM calls on live objects; the buffer passes its length.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>()
            .ok()?
            .Load(&HSTRING::from(link.as_os_str()), STGM_READ)
            .ok()?;
        let mut path = [0u16; 1024];
        l.GetPath(&mut path, std::ptr::null_mut(), 0).ok()?;
        let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        Some(String::from_utf16_lossy(&path[..end]))
    }
}

fn write_link(exe: &std::path::Path) -> bool {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};
    let Some(link) = link_path() else {
        return false;
    };
    // SAFETY: COM calls on live objects; the texts live through the calls.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let made = (|| -> windows::core::Result<()> {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&HSTRING::from(exe.as_os_str()))?;
            l.SetArguments(&HSTRING::from(TRAY))?;
            if let Some(dir) = exe.parent() {
                l.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            }
            l.cast::<IPersistFile>()?
                .Save(&HSTRING::from(link.as_os_str()), true)
        })();
        made.is_ok()
    }
}

pub fn autostart() -> bool {
    link_path().is_some_and(|l| l.exists()) || reg::read(false, RUN, VALUE).is_some()
}

/// The start with Windows is a shortcut in the folder Startup, as for any app (it shows in Task Manager → Startup apps,
/// where it can be switched off). Older versions wrote a Run value and a task at sign-in: Microsoft Defender took such
/// a start together with other things for malware (the user, 2026-12-10); they are removed. False when the shortcut
/// could not be written.
pub fn set_autostart(on: bool) -> bool {
    remove_old();
    reg::delete_user(APPROVED_FOLDER, LINK);
    match (on, std::env::current_exe()) {
        (true, Ok(exe)) => write_link(&exe),
        (true, Err(_)) => false,
        _ => {
            if let Some(l) = link_path() {
                let _ = std::fs::remove_file(l);
            }
            true
        }
    }
}

/// The Run value and the task of older versions (only when the Run value is there: no schtasks at every start).
fn remove_old() {
    if reg::read(false, RUN, VALUE).is_some() {
        reg::delete_user(RUN, VALUE);
        reg::delete_user(APPROVED_RUN, VALUE);
        delete_task();
    }
}

/// Switched off in Task Manager → Startup apps: Windows marks the shortcut (or the Run value of older versions) – the
/// first byte odd = off.
pub fn startup_switched_off() -> bool {
    let off = |key: &str, name: &str| reg::first_byte_user(key, name).is_some_and(|b| b & 1 == 1);
    off(APPROVED_FOLDER, LINK) || off(APPROVED_RUN, VALUE)
}

/// One task per user (the tasks of all users share one folder).
fn task_name() -> String {
    format!(
        "HeMiLauncher ({})",
        std::env::var("USERNAME").unwrap_or_default()
    )
}

fn delete_task() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // fails also when there is no task (nothing to tell)
    let _ = std::process::Command::new("schtasks.exe")
        .args(["/Delete", "/TN", &task_name(), "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

/// Moved (another folder, an update of the portable one) or from a version with the Run value: the start with Windows is
/// the shortcut and points to this exe. Off the window's thread.
pub fn repair_autostart() {
    if autostart() {
        std::thread::spawn(fix_autostart);
    }
}

/// The work of `repair_autostart` on this thread (also `--repair` of the installer, which waits for it).
pub fn fix_autostart() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if reg::read(false, RUN, VALUE).is_some() {
        // switched off in Task Manager stays off
        let off = reg::first_byte_user(APPROVED_RUN, VALUE).is_some_and(|b| b & 1 == 1);
        remove_old();
        if !off {
            write_link(&exe);
        }
        return;
    }
    let Some(link) = link_path().filter(|l| l.exists()) else {
        return;
    };
    let here = exe.display().to_string();
    if !link_target(&link).is_some_and(|t| t.eq_ignore_ascii_case(&here)) {
        write_link(&exe);
    }
}

/// Where the other HeMi apps find the launcher: they leave their updates to it then.
pub fn register() {
    if let Ok(exe) = std::env::current_exe() {
        // written only when it changed: not at every start
        let here = exe.display().to_string();
        if reg::read(false, r"Software\HeMi\HeMiLauncher", "Path").as_deref() == Some(here.as_str())
        {
            return;
        }
        reg::write_user(
            r"Software\HeMi\HeMiLauncher",
            "Path",
            &exe.display().to_string(),
        );
    }
}

/// The Downloads folder of the user (a moved one too).
pub fn downloads() -> PathBuf {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};
    // SAFETY: SHGetKnownFolderPath writes a NUL-ended string it allocated into `p` (only read when it succeeded and `p`
    // is not null); it is read up to its NUL, copied, and freed once with CoTaskMemFree as the API wants.
    unsafe {
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut p) == 0
            && !p.is_null()
        {
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            CoTaskMemFree(p as _);
            return PathBuf::from(s);
        }
    }
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Downloads")
}
