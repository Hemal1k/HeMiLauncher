//! Reading and writing strings in the registry (HKCU, or HKLM in its 64-bit view).

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_SZ, RRF_RT_REG_BINARY,
    RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW,
    RegGetValueW, RegSetValueExW,
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A string value; `machine` = HKLM (64-bit view), else HKCU. None when it is not there (or empty).
pub fn read(machine: bool, key: &str, name: &str) -> Option<String> {
    let (k, n) = (wide(key), wide(name));
    let root = if machine {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    let mut buf = vec![0u16; 4096];
    let mut size = (buf.len() * 2) as u32;
    let flags = RRF_RT_REG_SZ | if machine { RRF_SUBKEY_WOW6464KEY } else { 0 };
    // SAFETY: NUL-ended names; `size` is the size of `buf` in bytes, so the API writes no more (a longer value fails).
    let r = unsafe {
        RegGetValueW(
            root,
            k.as_ptr(),
            n.as_ptr(),
            flags,
            null_mut(),
            buf.as_mut_ptr() as _,
            &mut size,
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]);
    (!s.is_empty()).then_some(s)
}

/// The first byte of a binary value of the user (None when it is not there).
pub fn first_byte_user(key: &str, name: &str) -> Option<u8> {
    let (k, n) = (wide(key), wide(name));
    let mut buf = [0u8; 64];
    let mut size = buf.len() as u32;
    // SAFETY: NUL-ended names; `size` is the length of `buf`, so the API writes no more.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            n.as_ptr(),
            RRF_RT_REG_BINARY,
            null_mut(),
            buf.as_mut_ptr() as _,
            &mut size,
        )
    };
    (r == ERROR_SUCCESS && size > 0).then_some(buf[0])
}

/// A string value of the user.
pub fn write_user(key: &str, name: &str, value: &str) -> bool {
    let (k, n, v) = (wide(key), wide(name), wide(value));
    // SAFETY: NUL-ended strings that live through the calls; the key is closed only when it was opened; the data size
    // is the length of `v` in bytes (with its NUL, as REG_SZ wants).
    unsafe {
        let mut hkey: HKEY = null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            0,
            null(),
            0,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let r = RegSetValueExW(
            hkey,
            n.as_ptr(),
            0,
            REG_SZ,
            v.as_ptr() as *const u8,
            (v.len() * 2) as u32,
        );
        RegCloseKey(hkey);
        r == ERROR_SUCCESS
    }
}

pub fn delete_user(key: &str, name: &str) {
    let (k, n) = (wide(key), wide(name));
    // SAFETY: NUL-ended names that live through the call. Not there = nothing to delete (the result is not needed).
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr()) };
}
