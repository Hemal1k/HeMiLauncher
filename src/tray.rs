//! The icon of HeMi Launcher in the notification area (also in the one of HeMiDock, which hosts the icons of the apps):
//! a click opens the window, the right click offers Open / Check for updates / Quit. Its own thread with a hidden window
//! for the messages of the icon; the window of the app is shown and hidden from here directly (Win32 calls on its
//! window handle).

use crate::reg::wide;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Open,
    Check,
    Quit,
}

const CALLBACK: u32 = WM_APP + 1;
/// From another start of the launcher: the window up (`wparam` 1: and look for updates).
const WAKE: u32 = WM_APP + 2;
/// The argument the other HeMi apps start the launcher with: look for updates now.
pub const CHECK: &str = "--check";
static TRAY: AtomicIsize = AtomicIsize::new(0);
static MAIN: AtomicIsize = AtomicIsize::new(0);
/// Quit from the menu: the window really closes (not into the notification area).
pub static QUITTING: AtomicBool = AtomicBool::new(false);
static EVENTS: OnceLock<Mutex<Sender<Event>>> = OnceLock::new();
static TIP: Mutex<String> = Mutex::new(String::new());

pub fn send(e: Event) {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.lock().unwrap().send(e);
    }
    crate::watch::DIRTY.store(true, Ordering::Relaxed);
}

/// The window of the app (null before it exists).
pub fn main_window() -> HWND {
    MAIN.load(Ordering::Relaxed) as HWND
}

/// The window of the app back on the screen, in front.
pub fn show_main() {
    let h = MAIN.load(Ordering::Relaxed) as HWND;
    if h.is_null() {
        return;
    }
    // SAFETY: `h` is the window of the app (not null); these calls only take its handle.
    unsafe {
        ShowWindow(
            h,
            if IsIconic(h) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(h);
    }
    crate::watch::DIRTY.store(true, Ordering::Relaxed);
}

/// The window of the app hidden (the icon stays).
/// The window of the app is on the screen (not hidden in the notification area, not minimized).
pub fn visible() -> bool {
    let h = MAIN.load(Ordering::Relaxed) as HWND;
    // SAFETY: the window of the app (or null, then false); only its handle is passed.
    !h.is_null() && unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 }
}

pub fn hide_main() {
    let h = MAIN.load(Ordering::Relaxed) as HWND;
    if !h.is_null() {
        // SAFETY: the window of the app (not null), only its handle is passed.
        unsafe { ShowWindow(h, SW_HIDE) };
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    // SAFETY: NOTIFYICONDATAW is plain data; all zeroes is a valid (empty) value.
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid
}

fn add_icon(hwnd: HWND) {
    let mut nid = data(hwnd);
    nid.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    nid.uCallbackMessage = CALLBACK;
    // SAFETY: the icon of this exe (resource 1) or the system one; `nid` is filled with its size set and lives through
    // the call.
    unsafe {
        let icon = LoadIconW(GetModuleHandleW(null()), 1 as _);
        nid.hIcon = if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        };
        copy(&mut nid.szTip, &TIP.lock().unwrap());
        Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

/// The tooltip of the icon (e.g. how many updates there are).
pub fn set_tip(text: &str) {
    *TIP.lock().unwrap() = text.to_string();
    let h = TRAY.load(Ordering::Relaxed) as HWND;
    if h.is_null() {
        return;
    }
    let mut nid = data(h);
    nid.uFlags = NIF_TIP;
    copy(&mut nid.szTip, text);
    // SAFETY: `nid` is a filled NOTIFYICONDATAW (its size set) that lives through the call.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
}

pub fn remove() {
    let h = TRAY.load(Ordering::Relaxed) as HWND;
    if !h.is_null() {
        let nid = data(h);
        // SAFETY: as in `set_tip`.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
    }
}

fn copy<const N: usize>(to: &mut [u16; N], text: &str) {
    let w: Vec<u16> = text.encode_utf16().take(N - 1).collect();
    to[..w.len()].copy_from_slice(&w);
    to[w.len()] = 0;
}

static TASKBAR_CREATED: AtomicIsize = AtomicIsize::new(0);

/// The window procedure of the hidden window of the icon (called by Windows on the thread of the icon only).
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows passes a valid `hwnd` and the message; the rest is passed on unchanged to DefWindowProcW.
    unsafe {
        if msg == CALLBACK {
            match lparam as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    show_main();
                    send(Event::Open);
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => menu(hwnd),
                _ => {}
            }
            return 0;
        }
        if msg == WAKE {
            show_main();
            send(Event::Open);
            if wparam == 1 {
                send(Event::Check);
            }
            return 0;
        }
        // File Explorer (or HeMiDock) started again: the icon is put back
        if msg as isize == TASKBAR_CREATED.load(Ordering::Relaxed) && msg != 0 {
            add_icon(hwnd);
            return 0;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// Where the menu of the icon was asked for (the cursor, in pixels of the screen); the app shows it (app.rs, a
/// window in the look of Windows 11 instead of the menu of Win32).
static MENU: OnceLock<async_channel::Sender<(i32, i32)>> = OnceLock::new();

/// The requests for the menu of the icon (called once, by the app).
pub fn menu_requests() -> async_channel::Receiver<(i32, i32)> {
    let (tx, rx) = async_channel::unbounded();
    let _ = MENU.set(tx);
    rx
}

/// The menu of the icon asked for. Safety: `hwnd` is the window of the icon, on its thread.
unsafe fn menu(hwnd: HWND) {
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: `pt` lives through the call; `hwnd` is the window of the icon. In front, the launcher may bring its
    // menu window in front too (Windows lets only the app in front do that).
    unsafe {
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
    }
    if let Some(tx) = MENU.get() {
        let _ = tx.try_send((pt.x, pt.y));
    }
}

/// True when this is the first launcher of the user (the mutex stays for the life of the process).
pub fn first() -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name = wide("Local\\HeMiLauncher.Window");
    // SAFETY: a NUL-ended name; the handle is left open on purpose (the mutex lives as long as the process).
    unsafe {
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        !handle.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Wakes the running launcher (through the window of its icon – it finds also the hidden one).
pub fn wake(check: bool) {
    let class = wide("HeMiLauncherTray");
    // SAFETY: a NUL-ended class name; the window found is only asked for its process and sent a message.
    unsafe {
        let h = FindWindowW(class.as_ptr(), null());
        if !h.is_null() {
            // the running one (only it, not any process) may bring its window to the front
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            if pid != 0 {
                AllowSetForegroundWindow(pid);
            }
            PostMessageW(h, WAKE, check as usize, 0);
        }
    }
}

/// Starts the icon on its own thread.
pub fn start(main_hwnd: isize, events: Sender<Event>, tip: &str) {
    MAIN.store(main_hwnd, Ordering::Relaxed);
    let _ = EVENTS.set(Mutex::new(events));
    *TIP.lock().unwrap() = tip.to_string();
    // SAFETY: the class and the window are made on this thread, which then runs their message loop; the names are
    // NUL-ended and live while used (the class name for the whole loop); WNDCLASSW and MSG are plain data.
    std::thread::spawn(|| unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("HeMiLauncherTray");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let name = wide("HeMiLauncherTray");
        // a hidden top-level window (not message-only): it gets "TaskbarCreated" when the notification area starts again
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        TRAY.store(hwnd as isize, Ordering::Relaxed);
        let tc = wide("TaskbarCreated");
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(tc.as_ptr()) as isize,
            Ordering::Relaxed,
        );
        add_icon(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}
