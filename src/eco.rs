//! Efficiency mode (idea from WinRust, MIT/Apache-2.0): while its window is not on the screen, HeMi Launcher runs in the
//! efficiency mode of Windows (EcoQoS and a low priority) – its checks, downloads and installs in the background go to the
//! efficient cores and never take the fast ones from what the user does. With its window open it runs at full speed.
//! And while a game or another app is in full screen, the automatic check (with its updates) waits until it ends.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetCurrentProcessId, NORMAL_PRIORITY_CLASS,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetPriorityClass,
    SetProcessInformation,
};
use windows_sys::Win32::UI::Shell::{QUERY_USER_NOTIFICATION_STATE, SHQueryUserNotificationState};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, WS_CAPTION,
};

static ECO: AtomicBool = AtomicBool::new(false);

/// The launcher itself in efficiency mode (`on`) or at full speed.
fn set_self(on: bool) {
    if ECO.swap(on, Ordering::Relaxed) == on {
        return;
    }
    let mask = if on {
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED
    } else {
        0
    };
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: mask,
    };
    // SAFETY: the pseudo handle of this process and a valid struct with its size.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
        SetPriorityClass(
            GetCurrentProcess(),
            if on {
                BELOW_NORMAL_PRIORITY_CLASS
            } else {
                NORMAL_PRIORITY_CLASS
            },
        );
    }
    crate::log::write(if on {
        "Efficiency mode on (window hidden)"
    } else {
        "Efficiency mode off (window shown)"
    });
}

/// Follows the window: efficiency mode while it is hidden or minimized (checked every 2 seconds on a thread).
pub fn follow_window() {
    let _ = std::thread::Builder::new().name("eco".into()).spawn(|| {
        loop {
            let h = crate::tray::main_window();
            if !h.is_null() {
                // SAFETY: only the handle of the app's window is passed.
                let shown = unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 };
                set_self(!shown);
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// A game or another app in full screen now (Direct3D full screen, presentation mode, or a window over a whole monitor
/// without a frame).
pub fn full_screen() -> bool {
    let mut state: QUERY_USER_NOTIFICATION_STATE = 0;
    // SAFETY: a valid pointer to a local value.
    if unsafe { SHQueryUserNotificationState(&mut state) } == 0 && matches!(state, 2..=4) {
        return true; // QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE
    }
    // SAFETY: plain calls on the handle of the foreground window; the structs are local with their sizes set.
    unsafe {
        let fg: HWND = GetForegroundWindow();
        if fg.is_null() || is_shell_or_own(fg) {
            return false;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(fg, &mut r) == 0 {
            return false;
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return false;
        }
        let caption = (GetWindowLongW(fg, GWL_STYLE) as u32 & WS_CAPTION) == WS_CAPTION;
        covers(r, mi.rcMonitor, caption, IsZoomed(fg) != 0)
    }
}

/// The rules of HeMiDock: a framed maximized window is not full screen, a borderless game with the caption style is.
fn covers(r: RECT, m: RECT, caption: bool, zoomed: bool) -> bool {
    if caption && zoomed {
        return false;
    }
    if caption && (r.left < m.left - 1 || r.top < m.top - 1) {
        return false;
    }
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

unsafe fn is_shell_or_own(h: HWND) -> bool {
    let mut pid = 0u32;
    // SAFETY: the caller passes a window handle; the buffers are local.
    unsafe {
        GetWindowThreadProcessId(h, &mut pid);
        if pid == GetCurrentProcessId() {
            return true;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(h, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&name[..n]);
        matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn full_screen_rules() {
        let m = rect(0, 0, 1920, 1080);
        assert!(covers(m, m, false, false), "borderless");
        assert!(
            covers(rect(0, 0, 1921, 1080), m, true, false),
            "SDL game with the caption style"
        );
        assert!(
            !covers(rect(-8, -8, 1928, 1088), m, true, false),
            "framed, sized like maximized"
        );
        assert!(!covers(m, m, true, true), "maximized window");
        assert!(
            !covers(rect(0, 0, 1000, 800), m, false, false),
            "a smaller window"
        );
    }

    #[test]
    fn efficiency_mode_switches() {
        set_self(true);
        assert!(ECO.load(Ordering::Relaxed));
        set_self(false);
        assert!(!ECO.load(Ordering::Relaxed));
    }
}
