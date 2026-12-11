//! The tray icon and its menu. The menu is the whole interface: a native
//! popup built fresh each time it opens.

use std::ptr::{null, null_mut};

use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::{
        Shell::{Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW},
        WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, HMENU, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, TPM_NONOTIFY,
            TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
        },
    },
};

use super::util::wide;

fn data(hwnd: HWND, message: u32, icon: HICON, tip: &str) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = 1;
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    d.uCallbackMessage = message;
    d.hIcon = icon;
    for (slot, unit) in d.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
        *slot = unit;
    }
    d
}

pub fn add(hwnd: HWND, message: u32, icon: HICON, tip: &str) {
    unsafe { Shell_NotifyIconW(NIM_ADD, &data(hwnd, message, icon, tip)) };
}

pub fn update(hwnd: HWND, message: u32, icon: HICON, tip: &str) {
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data(hwnd, message, icon, tip)) };
}

pub fn remove(hwnd: HWND) {
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data(hwnd, 0, null_mut(), "")) };
}

/// A short notice next to the tray icon, for the rare thing worth saying.
pub fn notify(hwnd: HWND, title: &str, text: &str) {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = 1;
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_INFO;
    for (slot, unit) in d.szInfoTitle.iter_mut().zip(title.encode_utf16().take(63)) {
        *slot = unit;
    }
    for (slot, unit) in d.szInfo.iter_mut().zip(text.encode_utf16().take(255)) {
        *slot = unit;
    }
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
}

pub struct Menu(HMENU);

impl Menu {
    pub fn new() -> Self {
        Self(unsafe { CreatePopupMenu() })
    }

    pub fn item(&mut self, id: usize, text: &str, checked: bool) {
        // A literal & would be read as a keyboard shortcut marker.
        let text = wide(&text.replace('&', "&&"));
        unsafe { AppendMenuW(self.0, MF_STRING | if checked { MF_CHECKED } else { 0 }, id, text.as_ptr()) };
    }

    pub fn label(&mut self, text: &str) {
        let text = wide(&text.replace('&', "&&"));
        unsafe { AppendMenuW(self.0, MF_STRING | MF_GRAYED, 0, text.as_ptr()) };
    }

    pub fn separator(&mut self) {
        unsafe { AppendMenuW(self.0, MF_SEPARATOR, 0, null()) };
    }

    /// The parent menu owns the submenu from here on.
    pub fn submenu(&mut self, text: &str, sub: Menu) {
        let text = wide(&text.replace('&', "&&"));
        unsafe { AppendMenuW(self.0, MF_POPUP, sub.0 as usize, text.as_ptr()) };
        std::mem::forget(sub);
    }

    /// Shows the menu at the pointer and waits. Returns the chosen id, or 0.
    pub fn show(self, hwnd: HWND) -> usize {
        unsafe {
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            // Without this the menu does not close when the person clicks away.
            SetForegroundWindow(hwnd);
            let chosen = TrackPopupMenu(self.0, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, null());
            PostMessageW(hwnd, WM_NULL, 0, 0);
            chosen as usize
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe { DestroyMenu(self.0) };
    }
}
