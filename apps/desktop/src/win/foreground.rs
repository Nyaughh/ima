//! Identify the focused window and, when enabled, open application windows.

use std::{collections::HashMap, ffi::c_void, ptr::null_mut};

use ima_core::Foreground;
use windows_sys::Win32::{
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    Foundation::{CloseHandle, BOOL, HWND, LPARAM},
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
    System::Threading::{GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::WindowsAndMessaging::{EnumWindows, GetWindowLongW, GetWindow, GWL_EXSTYLE, GW_OWNER, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE, IsWindowVisible, EnumChildWindows, GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId},
};

use super::util::{from_wide, wide};

/// Shell surfaces that take focus without being something the person is "in":
/// the desktop, the taskbar, the Start menu, Alt-Tab.
const SHELL_CLASSES: &[&str] = &["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "NotifyIconOverflowWindow", "TopLevelWindowForOverflowXamlIsland", "XamlExplorerHostIslandWindow", "MultitaskingViewFrame", "TaskSwitcherWnd", "ForegroundStaging"];
const SHELL_EXES: &[&str] = &["lockapp.exe", "logonui.exe", "searchhost.exe", "searchapp.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "textinputhost.exe", "dwm.exe", "applicationframehost.exe"];

pub fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    from_wide(&buf[..len.max(0) as usize])
}

fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0).then(|| from_wide(&buf[..len as usize]))
    }
}

/// Store apps all show up as ApplicationFrameHost; the real app is a child
/// window owned by another process.
fn hosted_pid(frame: HWND, host_pid: u32) -> Option<u32> {
    struct Find {
        host: u32,
        found: u32,
    }
    unsafe extern "system" fn each(child: HWND, lparam: LPARAM) -> BOOL {
        let find = &mut *(lparam as *mut Find);
        let mut pid = 0;
        GetWindowThreadProcessId(child, &mut pid);
        if pid != 0 && pid != find.host {
            find.found = pid;
            return 0;
        }
        1
    }
    let mut find = Find { host: host_pid, found: 0 };
    unsafe { EnumChildWindows(frame, Some(each), &mut find as *mut Find as LPARAM) };
    (find.found != 0).then_some(find.found)
}

/// The name the app gives itself in its file properties, e.g. "Visual Studio Code".
fn described_name(path: &str) -> Option<String> {
    unsafe {
        let file = wide(path);
        let size = GetFileVersionInfoSizeW(file.as_ptr(), null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let query = |key: &str| -> Option<(*const u16, u32)> {
            let mut value: *mut c_void = null_mut();
            let mut len = 0u32;
            (VerQueryValueW(data.as_ptr().cast(), wide(key).as_ptr(), &mut value, &mut len) != 0 && !value.is_null() && len > 0).then_some((value as *const u16, len))
        };
        let (langs, bytes) = query("\\VarFileInfo\\Translation")?;
        let (lang, codepage) = (bytes >= 4).then(|| (*langs, *langs.add(1)))?;
        for field in ["FileDescription", "ProductName"] {
            if let Some((text, len)) = query(&format!("\\StringFileInfo\\{lang:04x}{codepage:04x}\\{field}")) {
                let name = from_wide(std::slice::from_raw_parts(text, len as usize));
                // Some packaged apps describe themselves by an internal name.
                let name = name.trim().trim_end_matches(".Root").trim_end_matches(".exe").to_string();
                if !name.is_empty() {
                    return Some(name);
                }
            }
        }
        None
    }
}

fn stem(exe: &str) -> String {
    let base = exe.strip_suffix(".exe").unwrap_or(exe);
    let mut chars = base.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// What `hwnd` is, and the id of the process behind it. `None` for the shell,
/// for our own windows and for anything we are not allowed to look at.
/// `names` caches display names so a file's properties are read once.
pub fn read(hwnd: HWND, names: &mut HashMap<String, String>) -> Option<(Foreground, u32)> {
    identify(hwnd, names, true)
}

fn identify(hwnd: HWND, names: &mut HashMap<String, String>, focused: bool) -> Option<(Foreground, u32)> {
    if hwnd.is_null() {
        return None;
    }
    let mut class = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    let class = from_wide(&class[..len.max(0) as usize]);
    if SHELL_CLASSES.contains(&class.as_str()) {
        return None;
    }

    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
        return None;
    }
    let mut path = process_path(pid)?;
    if path.to_lowercase().ends_with("\\applicationframehost.exe") {
        pid = hosted_pid(hwnd, pid)?;
        path = process_path(pid)?;
    }

    let exe = path.rsplit('\\').next().unwrap_or(&path).to_lowercase();
    if SHELL_EXES.contains(&exe.as_str()) {
        return None;
    }
    let name = names.entry(path.clone()).or_insert_with(|| described_name(&path).unwrap_or_else(|| stem(&exe))).clone();
    Some((Foreground { exe, path, name, title: if focused { window_title(hwnd) } else { String::new() } }, pid))
}

/// Visible top-level windows include minimized apps. Skip tool palettes,
/// overlays, owned dialogs and cloaked shell windows, and never read titles.
pub fn open(names: &mut HashMap<String, String>) -> Vec<Foreground> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let owned = !GetWindow(hwnd, GW_OWNER).is_null();
        if style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 || (owned && style & WS_EX_APPWINDOW == 0) {
            return 1;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&mut cloaked as *mut u32).cast(), 4);
        if cloaked == 0 {
            (*(data as *mut Vec<HWND>)).push(hwnd);
        }
        1
    }
    let mut windows = Vec::<HWND>::new();
    unsafe { EnumWindows(Some(collect), &mut windows as *mut _ as LPARAM) };
    windows.into_iter().filter_map(|hwnd| identify(hwnd, names, false).map(|(app, _)| app)).collect()
}

pub fn current() -> HWND {
    unsafe { GetForegroundWindow() }
}
