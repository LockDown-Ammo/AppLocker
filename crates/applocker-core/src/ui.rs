use std::cell::{Cell, RefCell};
use std::mem::zeroed;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, GetDC, GetDeviceCaps, ReleaseDC, HBRUSH, HGDIOBJ, LOGPIXELSX,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, GetWindowTextLengthW, GetWindowTextW, LoadCursorW, MessageBoxW,
    PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow, SetProcessDPIAware,
    SetWindowDisplayAffinity, TranslateMessage, UnregisterClassW, HMENU, IDC_ARROW, MB_ICONERROR,
    MB_ICONINFORMATION, MB_SETFOREGROUND, MB_TOPMOST, MSG, SM_CXSCREEN, SM_CYSCREEN, WM_CLOSE,
    WM_COMMAND, WM_DESTROY, WM_KEYDOWN, WM_SETFONT, WNDCLASSW,
};

use crate::util::wide;

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_BORDER: u32 = 0x0080_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const ES_PASSWORD: u32 = 0x0020;
const ES_AUTOHSCROLL: u32 = 0x0080;
const BS_PUSHBUTTON: u32 = 0x0000;
const BS_DEFPUSHBUTTON: u32 = 0x0001;
const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;
const ID_OK: usize = 1;
const ID_CANCEL: usize = 2;
const VK_RETURN: usize = 0x0D;
const VK_ESCAPE: usize = 0x1B;
const COLOR_WINDOW: i32 = 5;

pub const ICON_INFO: u32 = MB_ICONINFORMATION;
pub const ICON_ERR: u32 = MB_ICONERROR;

thread_local! {
    static EDIT: Cell<isize> = const { Cell::new(0) };
    static RESULT: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn message(text: &str, icon: u32) {
    let t = wide(text);
    let c = wide("AppLocker");
    unsafe {
        MessageBoxW(
            null_mut(),
            t.as_ptr(),
            c.as_ptr(),
            icon | MB_TOPMOST | MB_SETFOREGROUND,
        );
    }
}

unsafe fn submit(hwnd: HWND) {
    let edit = EDIT.with(|e| e.get()) as HWND;
    let n = GetWindowTextLengthW(edit).max(0) as usize;
    let mut buf = vec![0u16; n + 1];
    let got = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
    let s = String::from_utf16_lossy(&buf[..got]);
    for b in buf.iter_mut() {
        *b = 0; // Scrub our copy of the buffer
    }
    RESULT.with(|r| *r.borrow_mut() = Some(s));
    DestroyWindow(hwnd);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = wp & 0xFFFF;
            if id == ID_OK {
                submit(hwnd);
            } else if id == ID_CANCEL {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn child(
    class: &str,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    parent: HWND,
    id: usize,
    hinst: HINSTANCE,
    font: HGDIOBJ,
) -> HWND {
    let c = wide(class);
    let t = wide(text);
    let hw = CreateWindowExW(
        0,
        c.as_ptr(),
        t.as_ptr(),
        style,
        x,
        y,
        w,
        h,
        parent,
        id as HMENU,
        hinst,
        null(),
    );
    SendMessageW(hw, WM_SETFONT, font as usize, 1);
    hw
}

/// Password Prompt, Returns None on Cancel/Escape/close
pub fn password_prompt(title: &str, label: &str) -> Option<String> {
    unsafe {
        RESULT.with(|r| *r.borrow_mut() = None);
        let hinst = GetModuleHandleW(null());
        let class = wide("AppLockerPasswordWnd");

        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.hbrBackground = (COLOR_WINDOW as usize + 1) as HBRUSH;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);

        SetProcessDPIAware();
        let dc = GetDC(null_mut());
        let dpi = GetDeviceCaps(dc, LOGPIXELSX as i32).max(96);
        ReleaseDC(null_mut(), dc);
        let sc = |v: i32| v * dpi / 96;

        let (w, h) = (sc(460), sc(220));
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h) / 3;
        let ttl = wide(title);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            class.as_ptr(),
            ttl.as_ptr(),
            WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            UnregisterClassW(class.as_ptr(), hinst);
            return None;
        }

        let face = wide("Segoe UI");
        let font = CreateFontW(
            -(12 * dpi / 72),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            face.as_ptr(),
        );
        child(
            "STATIC",
            label,
            WS_CHILD | WS_VISIBLE,
            sc(20),
            sc(16),
            sc(410),
            sc(28),
            hwnd,
            0,
            hinst,
            font,
        );
        let edit = child(
            "EDIT",
            "",
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | ES_PASSWORD | ES_AUTOHSCROLL,
            sc(20),
            sc(50),
            sc(410),
            sc(32),
            hwnd,
            100,
            hinst,
            font,
        );
        child(
            "BUTTON",
            "OK",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON,
            sc(222),
            sc(104),
            sc(100),
            sc(36),
            hwnd,
            ID_OK,
            hinst,
            font,
        );
        child(
            "BUTTON",
            "Cancel",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
            sc(330),
            sc(104),
            sc(100),
            sc(36),
            hwnd,
            ID_CANCEL,
            hinst,
            font,
        );
        EDIT.with(|e| e.set(edit as isize));

        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        SetForegroundWindow(hwnd);
        SetFocus(edit);

        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if m.message == WM_KEYDOWN {
                if m.wParam == VK_RETURN {
                    submit(hwnd);
                    continue;
                }
                if m.wParam == VK_ESCAPE {
                    DestroyWindow(hwnd);
                    continue;
                }
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        DeleteObject(font);
        UnregisterClassW(class.as_ptr(), hinst);
        RESULT.with(|r| r.borrow_mut().take())
    }
}
