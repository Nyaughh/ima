//! The first-run window: pick a name, choose what to share, start. It is the
//! only window the tracker has, and it is how a device joins a name too.
//!
//! Everything a person can type or switch is a real Windows control, so
//! keyboards and screen readers work as they do anywhere else. Only the
//! painting is ours: the colours are the site's.

use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
};

use ima_core::{
    config::Categories,
    id,
    sync::{self, sentence, Http},
};
use windows_sys::Win32::{
    Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::{
        Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE},
        Gdi::{
            BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject, LineTo, MoveToEx, RedrawWindow, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor,
            CLEARTYPE_QUALITY, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC, HFONT, NULL_BRUSH, NULL_PEN, PAINTSTRUCT, PS_SOLID, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, TRANSPARENT,
        },
    },
    System::{
        LibraryLoader::GetModuleHandleW,
        Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
    },
    UI::{
        Controls::{
            InitCommonControlsEx, BST_CHECKED, BST_UNCHECKED, CDDS_PREPAINT, CDIS_DISABLED, CDIS_FOCUS, CDRF_SKIPDEFAULT, EM_SETCUEBANNER, EM_SETLIMITTEXT, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, NMCUSTOMDRAW, NMHDR,
            NM_CUSTOMDRAW,
        },
        HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow},
        Input::KeyboardAndMouse::{EnableWindow, SetFocus},
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowTextLengthW, GetWindowTextW, IsDialogMessageW, LoadCursorW, PostMessageW, RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowPos,
            SetWindowTextW, ShowWindow, BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CW_USEDEFAULT, EN_CHANGE, ES_AUTOHSCROLL, ES_UPPERCASE, IDCANCEL, IDC_ARROW, IDOK, MSG,
            SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOWNORMAL, UISF_HIDEFOCUS, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED,
            WM_ERASEBKGND, WM_NOTIFY, WM_PAINT, WM_QUERYUISTATE, WM_SETFONT, WM_SETICON, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_CONTROLPARENT, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
        },
    },
};

use super::{
    icon,
    keys::KeyStore,
    util::{from_wide, wide},
};

/// Posted to this window by the thread that talks to the server.
const WM_ANSWER: u32 = WM_APP + 20;

const ID_NAME: i32 = 101;
const ID_CODE: i32 = 102;
const ID_SWITCH: i32 = 103;

/// Client width, margin and the height of a field or button, in pixels at 100% scale.
const WIDTH: i32 = 400;
const MARGIN: i32 = 28;
const FIELD: i32 = 42;

struct Colors {
    bg: COLORREF,
    line: COLORREF,
    text: COLORREF,
    muted: COLORREF,
    accent: COLORREF,
}

/// 0xRRGGBB, as the site writes a colour, to the 0x00BBGGRR Windows wants.
const fn rgb(hex: u32) -> COLORREF {
    ((hex & 0xff) << 16) | (hex & 0xff00) | (hex >> 16)
}

// The site's light and dark colours (apps/server/src/home.ts).
const LIGHT: Colors = Colors { bg: rgb(0xfff8fa), line: rgb(0xf5d0dc), text: rgb(0x5b3f4a), muted: rgb(0x84616f), accent: rgb(0xc93d76) };
const DARK: Colors = Colors { bg: rgb(0x1e161a), line: rgb(0x3b2831), text: rgb(0xe4dde1), muted: rgb(0xa3959c), accent: rgb(0xff79c6) };

fn apps_are_dark() -> bool {
    let mut value = 1u32;
    let mut size = 4u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    found == 0 && value == 0
}

/// What the window starts from: the settings as they are now.
pub struct Start {
    pub server: String,
    pub handle: String,
    pub categories: Categories,
    pub public_history: bool,
    pub autostart: bool,
    pub device: String,
    pub keys: KeyStore,
}

/// What the person chose, once the server has agreed and the key is stored.
pub struct Outcome {
    pub server: String,
    pub handle: String,
    pub categories: Categories,
    pub public_history: bool,
    pub autostart: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    /// Pick a new name.
    New,
    /// Add this computer to a name that exists, with a code.
    Join,
    Done,
}

struct Answer {
    handle: String,
    key: String,
    result: Result<sync::Registered, String>,
}

struct Setup {
    hwnd: HWND,
    owner: HWND,
    done_message: u32,
    view: View,
    start: Start,
    colors: &'static Colors,
    background: HBRUSH,
    fonts: Vec<HFONT>,
    busy: bool,
    error: String,
    /// The name, once it is ours.
    handle: String,
    title: HWND,
    lead: HWND,
    name_label: HWND,
    name: HWND,
    name_hint: HWND,
    code_label: HWND,
    code: HWND,
    code_hint: HWND,
    share_label: HWND,
    music: HWND,
    apps: HWND,
    games: HWND,
    public: HWND,
    autostart: HWND,
    problem: HWND,
    primary: HWND,
    switch: HWND,
}

/// What painting needs, kept apart from [`Setup`]: Windows asks for colours
/// in the middle of our own calls, when the rest is busy.
#[derive(Clone, Copy)]
struct Look {
    hwnd: HWND,
    colors: &'static Colors,
    background: HBRUSH,
    done: bool,
    title: HWND,
    lead: HWND,
    name_hint: HWND,
    code_hint: HWND,
    problem: HWND,
    primary: HWND,
    switch: HWND,
    /// Where the field outlines go, in pixels.
    boxes: [RECT; 2],
    box_count: usize,
}

thread_local! {
    static SETUP: RefCell<Option<Setup>> = const { RefCell::new(None) };
    static LOOK: Cell<Option<Look>> = const { Cell::new(None) };
}

fn look() -> Option<Look> {
    LOOK.with(Cell::get)
}

fn with<R>(f: impl FnOnce(&mut Setup) -> R) -> Option<R> {
    SETUP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

/// Lets Tab, Enter and Escape work in the window. True when the message was for it.
pub fn handles(msg: &MSG) -> bool {
    let hwnd = SETUP.with(|cell| cell.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.hwnd)));
    hwnd.is_some_and(|hwnd| unsafe { IsDialogMessageW(hwnd, msg) } != 0)
}

fn text_of(hwnd: HWND) -> String {
    unsafe {
        let mut buf = vec![0u16; GetWindowTextLengthW(hwnd) as usize + 1];
        GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        from_wide(&buf)
    }
}

fn set_text(hwnd: HWND, text: &str) {
    if text_of(hwnd) != text {
        unsafe { SetWindowTextW(hwnd, wide(text).as_ptr()) };
    }
}

fn checked(hwnd: HWND) -> bool {
    unsafe { SendMessageW(hwnd, BM_GETCHECK, 0, 0) == BST_CHECKED as isize }
}

/// The same rule the server has, so most mistakes are caught before asking it.
fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (2..=24).contains(&bytes.len()) && bytes[0].is_ascii_alphanumeric() && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
}

fn page(server: &str, handle: &str) -> String {
    format!("{}/u/{}", server.trim_end_matches('/'), handle)
}

fn shown(address: &str) -> &str {
    address.trim_start_matches("https://").trim_start_matches("http://")
}

impl Setup {
    fn scale(&self, v: i32) -> i32 {
        v * unsafe { GetDpiForWindow(self.hwnd) } as i32 / 96
    }

    /// Fonts are made for the screen the window is on.
    fn make_fonts(&mut self) {
        for font in self.fonts.drain(..) {
            unsafe { DeleteObject(font) };
        }
        let face = wide("Segoe UI");
        let font = |size: i32, weight: i32| unsafe { CreateFontW(-self.scale(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr()) };
        // Title, labels, body, small, button.
        let fonts = vec![font(22, 600), font(13, 600), font(15, 400), font(13, 400), font(15, 600)];
        self.fonts = fonts;
        let set = |hwnd: HWND, font: HFONT| unsafe { SendMessageW(hwnd, WM_SETFONT, font as usize, 1) };
        set(self.title, self.fonts[0]);
        for label in [self.name_label, self.code_label, self.share_label] {
            set(label, self.fonts[1]);
        }
        for body in [self.lead, self.name, self.code, self.music, self.apps, self.games, self.public, self.autostart] {
            set(body, self.fonts[2]);
        }
        for small in [self.name_hint, self.code_hint, self.problem, self.switch] {
            set(small, self.fonts[3]);
        }
        set(self.primary, self.fonts[4]);
    }

    fn hint(&self) -> String {
        let name = text_of(self.name).trim().to_lowercase();
        let name = if valid_name(&name) { name } else { "yourname".to_string() };
        format!("Your page will be {}", shown(&page(&self.start.server, &name)))
    }

    /// Words, then places. Run again whenever the view or the error changes.
    fn arrange(&mut self) {
        let view = self.view;
        let mut look = Look {
            hwnd: self.hwnd,
            colors: self.colors,
            background: self.background,
            done: view == View::Done,
            title: self.title,
            lead: self.lead,
            name_hint: self.name_hint,
            code_hint: self.code_hint,
            problem: self.problem,
            primary: self.primary,
            switch: self.switch,
            boxes: [RECT { left: 0, top: 0, right: 0, bottom: 0 }; 2],
            box_count: 0,
        };
        LOOK.with(|cell| cell.set(Some(look)));
        let (lead, name_label, primary, switch) = match view {
            View::New => ("Show what you are doing right now.".to_string(), "Pick a name", if self.busy { "Setting up" } else { "Start sharing" }, "I already use ima on another device"),
            View::Join => ("Add this computer to a name you already have.".to_string(), "Your name", if self.busy { "Adding" } else { "Add this computer" }, "Pick a new name instead"),
            View::Done => (format!("You are set, {}.", self.handle), "Your page", "Open my page", "Close"),
        };
        set_text(self.lead, &lead);
        set_text(self.name_label, name_label);
        set_text(self.primary, primary);
        set_text(self.switch, switch);
        set_text(self.problem, &self.error);
        match view {
            View::New => set_text(self.name_hint, &self.hint()),
            View::Join => {}
            View::Done => {
                set_text(self.name_hint, shown(&page(&self.start.server, &self.handle)));
                set_text(self.code_hint, "ima is in the tray, next to the clock. Right-click its icon to pause it or to change what is shared.");
            }
        }
        if view == View::Join {
            set_text(self.code_hint, "On the other device, open ima and choose Add a device.");
        }

        let (inner, mut y) = (WIDTH - 2 * MARGIN, MARGIN);
        let mut boxes: Vec<RECT> = Vec::new();
        let scale = |v: i32| self.scale(v);
        let mut row = |hwnd: HWND, show: bool, height: i32, gap: i32, field: bool| unsafe {
            if !show {
                SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE | SWP_HIDEWINDOW);
                return;
            }
            if field {
                // The control sits inside an outline that the window paints.
                boxes.push(RECT { left: scale(MARGIN), top: scale(y), right: scale(MARGIN + inner), bottom: scale(y + FIELD) });
                SetWindowPos(hwnd, null_mut(), scale(MARGIN + 13), scale(y + 10), scale(inner - 26), scale(FIELD - 20), SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            } else {
                SetWindowPos(hwnd, null_mut(), scale(MARGIN), scale(y), scale(inner), scale(height), SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            y += if field { FIELD } else { height } + gap;
        };

        let form = view != View::Done;
        row(self.title, true, 30, 2, false);
        row(self.lead, true, 22, 22, false);
        row(self.name_label, true, 18, 6, false);
        row(self.name, form, 0, if view == View::Join { 18 } else { 6 }, true);
        row(self.name_hint, view != View::Join, 20, if form { 18 } else { 16 }, false);
        row(self.code_label, view == View::Join, 18, 6, false);
        row(self.code, view == View::Join, 0, 6, true);
        row(self.code_hint, view != View::New, if form { 20 } else { 62 }, 18, false);
        row(self.share_label, form, 18, 4, false);
        row(self.music, form, 30, 0, false);
        row(self.apps, form, 30, 0, false);
        row(self.games, form, 30, 10, false);
        row(self.public, view == View::New, 30, 0, false);
        row(self.autostart, form, 30, 14, false);
        row(self.problem, form && !self.error.is_empty(), 40, 8, false);
        row(self.primary, true, FIELD, 10, false);
        row(self.switch, true, 26, 0, false);
        let height = y + MARGIN - 6;
        look.box_count = boxes.len().min(2);
        look.boxes[..look.box_count].copy_from_slice(&boxes[..look.box_count]);
        LOOK.with(|cell| cell.set(Some(look)));

        unsafe {
            for field in [self.name, self.code, self.music, self.apps, self.games, self.public, self.autostart, self.primary, self.switch] {
                EnableWindow(field, i32::from(!self.busy));
            }
            let dpi = GetDpiForWindow(self.hwnd);
            let mut frame = RECT { left: 0, top: 0, right: self.scale(WIDTH), bottom: self.scale(height) };
            AdjustWindowRectExForDpi(&mut frame, STYLE, 0, WS_EX_CONTROLPARENT, dpi);
            SetWindowPos(self.hwnd, null_mut(), 0, 0, frame.right - frame.left, frame.bottom - frame.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE);
            RedrawWindow(self.hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
        }
    }

    fn fail(&mut self, why: &str) {
        self.busy = false;
        self.error = why.to_string();
        self.arrange();
    }

    /// The button: ask the server, on another thread so the window stays alive.
    fn submit(&mut self) {
        if self.view == View::Done {
            return open(&page(&self.start.server, &self.handle));
        }
        let handle = text_of(self.name).trim().to_lowercase();
        if !valid_name(&handle) {
            unsafe { SetFocus(self.name) };
            return self.fail("A name is 2 to 24 letters, numbers, dashes or underscores.");
        }
        let code = text_of(self.code).trim().to_string();
        let pair = (self.view == View::Join).then_some(code);
        if pair.as_deref() == Some("") {
            unsafe { SetFocus(self.code) };
            return self.fail("Enter the code your other device shows.");
        }
        self.busy = true;
        self.error.clear();
        self.arrange();

        let (server, device) = (self.start.server.clone(), self.start.device.clone());
        // Setting up again keeps the key, so the server sees the same device.
        let key = self.start.keys.load(&server, &handle).unwrap_or_else(id::device_key);
        let target = self.hwnd as isize;
        let spawned = std::thread::Builder::new().name("ima-setup".into()).spawn(move || {
            let result = sync::register(&Http::new(), &server, &handle, &key, &device, "windows", None, pair.as_deref());
            let answer = Box::into_raw(Box::new(Answer { handle, key, result }));
            if unsafe { PostMessageW(target as HWND, WM_ANSWER, 0, answer as LPARAM) } == 0 {
                // The window is gone; nobody else will free this.
                drop(unsafe { Box::from_raw(answer) });
            }
        });
        if spawned.is_err() {
            self.fail("Could not start. Close ima and open it again.");
        }
    }

    fn on_answer(&mut self, answer: Answer) {
        let registered = match answer.result {
            Ok(registered) => registered,
            Err(why) => return self.fail(&sentence(&why)),
        };
        if !self.start.keys.save(&self.start.server, &answer.handle, &answer.key) {
            return self.fail("The name is yours, but this computer could not store its key. Try again.");
        }
        let outcome = Outcome {
            server: self.start.server.clone(),
            handle: answer.handle.clone(),
            categories: Categories { music: checked(self.music), apps: checked(self.apps), games: checked(self.games) },
            // A computer that joins a name takes on that name's choice.
            public_history: if self.view == View::Join { registered.public_history } else { checked(self.public) },
            autostart: checked(self.autostart),
        };
        unsafe { PostMessageW(self.owner, self.done_message, 0, Box::into_raw(Box::new(outcome)) as LPARAM) };
        self.handle = answer.handle;
        self.busy = false;
        self.view = View::Done;
        self.arrange();
        unsafe { SetFocus(self.primary) };
    }

    fn switch(&mut self) {
        match self.view {
            View::Done => unsafe {
                PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
            },
            view => {
                self.view = if view == View::New { View::Join } else { View::New };
                self.error.clear();
                self.arrange();
                unsafe { SetFocus(self.name) };
            }
        }
    }

}

impl Look {
    fn scale(&self, v: i32) -> i32 {
        v * unsafe { GetDpiForWindow(self.hwnd) } as i32 / 96
    }

    /// Buttons and checkboxes are drawn here; Windows still runs them.
    fn draw(&self, cd: &NMCUSTOMDRAW) {
        let (hwnd, dc, c) = (cd.hdr.hwndFrom, cd.hdc, self.colors);
        let mut rc = cd.rc;
        let label = wide(&text_of(hwnd));
        let disabled = cd.uItemState & CDIS_DISABLED != 0;
        let focus = cd.uItemState & CDIS_FOCUS != 0 && unsafe { SendMessageW(self.hwnd, WM_QUERYUISTATE, 0, 0) } as u32 & UISF_HIDEFOCUS == 0;
        unsafe {
            FillRect(dc, &rc, self.background);
            SetBkMode(dc, TRANSPARENT as i32);
            let pen = |colour: COLORREF, width: i32| CreatePen(PS_SOLID, self.scale(width).max(1), colour);
            let round = self.scale(8);

            if hwnd == self.primary {
                let fill = CreateSolidBrush(if disabled { c.muted } else { c.text });
                let (old_brush, old_pen) = (SelectObject(dc, fill), SelectObject(dc, GetStockObject(NULL_PEN)));
                RoundRect(dc, rc.left, rc.top, rc.right + 1, rc.bottom + 1, round, round);
                SelectObject(dc, old_brush);
                SelectObject(dc, old_pen);
                DeleteObject(fill);
                SetTextColor(dc, c.bg);
                DrawTextW(dc, label.as_ptr(), -1, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                if focus {
                    self.outline(dc, &RECT { left: rc.left + self.scale(3), top: rc.top + self.scale(3), right: rc.right - self.scale(3), bottom: rc.bottom - self.scale(3) }, c.bg, self.scale(5));
                }
            } else if hwnd == self.switch {
                SetTextColor(dc, if disabled { c.muted } else { c.accent });
                DrawTextW(dc, label.as_ptr(), -1, &mut rc, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                if focus {
                    self.outline(dc, &rc, c.accent, self.scale(4));
                }
            } else {
                // A checkbox: the box, the tick when it is on, and its words.
                let side = self.scale(18);
                let top = rc.top + (rc.bottom - rc.top - side) / 2;
                let on = checked(hwnd);
                let fill = CreateSolidBrush(if on { c.text } else { c.bg });
                let edge = pen(if on { c.text } else { c.muted }, 1);
                let (old_brush, old_pen) = (SelectObject(dc, fill), SelectObject(dc, edge));
                RoundRect(dc, rc.left, top, rc.left + side, top + side, self.scale(5), self.scale(5));
                SelectObject(dc, old_brush);
                SelectObject(dc, old_pen);
                DeleteObject(fill);
                DeleteObject(edge);
                if on {
                    let tick = pen(c.bg, 2);
                    let old = SelectObject(dc, tick);
                    MoveToEx(dc, rc.left + side * 5 / 18, top + side * 9 / 18, null_mut());
                    LineTo(dc, rc.left + side * 8 / 18, top + side * 12 / 18);
                    LineTo(dc, rc.left + side * 13 / 18 + 1, top + side * 6 / 18 - 1);
                    SelectObject(dc, old);
                    DeleteObject(tick);
                }
                SetTextColor(dc, if disabled { c.muted } else { c.text });
                let mut words = RECT { left: rc.left + side + self.scale(10), ..rc };
                DrawTextW(dc, label.as_ptr(), -1, &mut words, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                if focus {
                    self.outline(dc, &RECT { left: rc.left - self.scale(3), top: top - self.scale(3), right: rc.left + side + self.scale(3), bottom: top + side + self.scale(3) }, c.accent, self.scale(7));
                }
            }
        }
    }

    fn outline(&self, dc: HDC, rc: &RECT, colour: COLORREF, round: i32) {
        unsafe {
            let pen = CreatePen(PS_SOLID, self.scale(1).max(1), colour);
            let (old_pen, old_brush) = (SelectObject(dc, pen), SelectObject(dc, GetStockObject(NULL_BRUSH)));
            RoundRect(dc, rc.left, rc.top, rc.right, rc.bottom, round, round);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(pen);
        }
    }

    fn paint(&self) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(self.hwnd, &mut ps);
            let mut all: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut all);
            FillRect(dc, &all, self.background);
            for rc in &self.boxes[..self.box_count] {
                self.outline(dc, rc, self.colors.line, self.scale(8));
            }
            EndPaint(self.hwnd, &ps);
        }
    }
}

fn open(target: &str) {
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(target).as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let (id, what) = ((wparam & 0xffff) as i32, (wparam >> 16) as u32);
            with(|s| match (id, what) {
                (IDOK, _) if !s.busy => s.submit(),
                (ID_SWITCH, BN_CLICKED) if !s.busy => s.switch(),
                (IDCANCEL, _) => {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                (ID_NAME, EN_CHANGE) if s.view == View::New => {
                    let hint = s.hint();
                    set_text(s.name_hint, &hint);
                }
                _ => {}
            });
            0
        }
        WM_ANSWER => {
            let answer = *Box::from_raw(lparam as *mut Answer);
            with(|s| s.on_answer(answer));
            0
        }
        WM_NOTIFY => {
            let header = &*(lparam as *const NMHDR);
            if header.code == NM_CUSTOMDRAW {
                let cd = &*(lparam as *const NMCUSTOMDRAW);
                if let (CDDS_PREPAINT, Some(look)) = (cd.dwDrawStage, look()) {
                    look.draw(cd);
                    return CDRF_SKIPDEFAULT as LRESULT;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let Some(s) = look() else { return DefWindowProcW(hwnd, msg, wparam, lparam) };
            let (dc, control) = (wparam as HDC, lparam as HWND);
            let c = s.colors;
            let colour = if msg == WM_CTLCOLOREDIT || control == s.title || (s.done && (control == s.lead || control == s.code_hint)) {
                c.text
            } else if control == s.problem || (s.done && control == s.name_hint) {
                c.accent
            } else {
                c.muted
            };
            SetTextColor(dc, colour);
            SetBkColor(dc, c.bg);
            s.background as LRESULT
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let Some(look) = look() else { return DefWindowProcW(hwnd, msg, wparam, lparam) };
            look.paint();
            0
        }
        WM_DPICHANGED => {
            // Windows suggests where the window should go on the new screen.
            let to = &*(lparam as *const RECT);
            SetWindowPos(hwnd, null_mut(), to.left, to.top, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | 1);
            with(|s| {
                s.make_fonts();
                s.arrange();
            });
            0
        }
        WM_DESTROY => {
            LOOK.with(|cell| cell.set(None));
            if let Some(s) = SETUP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut s| s.take())) {
                for font in s.fonts {
                    DeleteObject(font);
                }
                DeleteObject(s.background);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Opens the window, or brings it forward if it is open. When the person is
/// set up, `owner` gets `done_message` with a boxed [`Outcome`] as its LPARAM.
pub fn open_window(owner: HWND, done_message: u32, start: Start) {
    if let Some(hwnd) = SETUP.with(|cell| cell.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.hwnd))) {
        unsafe {
            ShowWindow(hwnd, SW_SHOWNORMAL);
            SetForegroundWindow(hwnd);
        }
        return;
    }
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_STANDARD_CLASSES });
        let instance = GetModuleHandleW(null());
        let class = wide("ima-setup");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(WS_EX_CONTROLPARENT, class.as_ptr(), wide("ima").as_ptr(), STYLE, CW_USEDEFAULT, CW_USEDEFAULT, 0, 0, null_mut(), null_mut(), instance, null());
        if hwnd.is_null() {
            return;
        }
        let dark = apps_are_dark();
        let colors = if dark { &DARK } else { &LIGHT };
        // The title bar follows the app's light or dark setting too.
        let on = i32::from(dark);
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&on as *const i32).cast(), 4);
        SendMessageW(hwnd, WM_SETICON, 0, icon::make(true) as LPARAM);

        let child = |class: &str, text: &str, style: u32, id: i32| {
            CreateWindowExW(0, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | style, 0, 0, 0, 0, hwnd, id as usize as _, instance, null())
        };
        let words = |text: &str| child("STATIC", text, WS_VISIBLE, -1);
        let field = |id: i32, style: u32| child("EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32 | style, id);
        let check = |text: &str, on: bool| {
            let hwnd = child("BUTTON", text, WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0);
            SendMessageW(hwnd, BM_SETCHECK, if on { BST_CHECKED } else { BST_UNCHECKED } as usize, 0);
            hwnd
        };

        // Made in reading order, which is also the order Tab moves in.
        let title = words("ima");
        let lead = words("");
        let name_label = words("");
        let name = field(ID_NAME, 0);
        let name_hint = words("");
        let code_label = words("Code from your other device");
        let code = field(ID_CODE, ES_UPPERCASE as u32);
        let code_hint = words("");
        let share_label = words("Share");
        let music = check("Music I am listening to", start.categories.music);
        let apps = check("The app I have open", start.categories.apps);
        let games = check("The game I am playing", start.categories.games);
        let public = check("Let anyone see my totals for the day and week", start.public_history);
        let autostart = check("Start ima when Windows starts", start.autostart);
        let problem = words("");
        let primary = child("BUTTON", "", WS_TABSTOP | BS_DEFPUSHBUTTON as u32, IDOK);
        let switch = child("BUTTON", "", WS_TABSTOP | BS_PUSHBUTTON as u32, ID_SWITCH);

        SendMessageW(name, EM_SETLIMITTEXT, 24, 0);
        SendMessageW(code, EM_SETLIMITTEXT, 12, 0);
        SendMessageW(name, EM_SETCUEBANNER, 1, wide("yourname").as_ptr() as LPARAM);
        SendMessageW(code, EM_SETCUEBANNER, 1, wide("ABCD-2345").as_ptr() as LPARAM);
        SetWindowTextW(name, wide(&start.handle).as_ptr());

        let mut setup = Setup {
            hwnd,
            owner,
            done_message,
            view: View::New,
            start,
            colors,
            background: CreateSolidBrush(colors.bg),
            fonts: Vec::new(),
            busy: false,
            error: String::new(),
            handle: String::new(),
            title,
            lead,
            name_label,
            name,
            name_hint,
            code_label,
            code,
            code_hint,
            share_label,
            music,
            apps,
            games,
            public,
            autostart,
            problem,
            primary,
            switch,
        };
        setup.make_fonts();
        setup.arrange();
        SETUP.with(|cell| *cell.borrow_mut() = Some(setup));

        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
        SetFocus(name);
    }
}

/// Closes the window, if it is open.
pub fn close() {
    if let Some(hwnd) = SETUP.with(|cell| cell.try_borrow().ok().and_then(|s| s.as_ref().map(|s| s.hwnd))) {
        unsafe { DestroyWindow(hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_servers_rule() {
        for good in ["ab", "aarin", "a-b_c", "9lives", "a".repeat(24).as_str()] {
            assert!(valid_name(good), "{good}");
        }
        for bad in ["", "a", "-ab", "_ab", "Aarin", "two words", "a.b", "a".repeat(25).as_str()] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn colours_are_the_sites() {
        assert_eq!(rgb(0xfff8fa), 0x00faf8ff);
        assert_eq!(shown("https://ima.lh3k.dev/u/aarin"), "ima.lh3k.dev/u/aarin");
    }
}
