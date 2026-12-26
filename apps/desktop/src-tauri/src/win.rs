//! The few Windows calls the application itself needs: messages, autostart and the notification area.

use std::cell::RefCell;
use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::Shell::{
    ExtractIconExW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn turkish() -> bool {
    // Primary language id in the low ten bits.
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x1f }
}

pub fn error_box(title: &str, text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_OK | MB_ICONERROR | MB_SETFOREGROUND) };
}

/// Brings a window of the application to the front.
pub fn show_open_window() -> bool {
    unsafe {
        let Ok(h) = FindWindowW(w!("Tauri Window"), w!("PathRescue")) else { return false };
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h).as_bool()
    }
}

/// Exists as long as the value lives; other processes can ask for it by name.
pub struct Presence(HANDLE);

impl Presence {
    /// `None` if another process already holds this name.
    pub fn claim(name: &str) -> Option<Presence> {
        unsafe {
            let h = CreateMutexW(None, false, &HSTRING::from(name)).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(h);
                return None;
            }
            Some(Presence(h))
        }
    }

    pub fn is_claimed(name: &str) -> bool {
        unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) }
            .map(|h| unsafe { CloseHandle(h) })
            .is_ok()
    }
}

impl Drop for Presence {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Starts `exe --background` when the current user signs in, or stops doing so.
pub fn set_autostart(exe: Option<&Path>) -> Result<(), String> {
    let (key, value) = (w!(r"Software\Microsoft\Windows\CurrentVersion\Run"), w!("PathRescue"));
    unsafe {
        match exe {
            Some(exe) => {
                let command: Vec<u16> =
                    format!("\"{}\" --background", exe.display()).encode_utf16().chain([0]).collect();
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key,
                    value,
                    REG_SZ.0,
                    Some(command.as_ptr().cast()),
                    command.len() as u32 * 2,
                )
                .ok()
                .map_err(|e| e.message())
            }
            None => {
                // Nothing to delete is fine.
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, key, value);
                Ok(())
            }
        }
    }
}

const FROM_ICON: u32 = WM_APP + 1;
const SHOW_NEWS: u32 = WM_APP + 2;
const OPEN: usize = 1;
const QUIT: usize = 2;
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;

pub struct TrayTexts {
    pub tip: String,
    pub open: String,
    pub quit: String,
    pub news: Box<dyn Fn(usize) -> String>,
}

struct Tray {
    texts: TrayTexts,
    open: Box<dyn Fn()>,
    data: NOTIFYICONDATAW,
    taskbar_created: u32,
}

thread_local!(static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) });

/// Lets the worker thread talk to the icon.
#[derive(Clone, Copy)]
pub struct TrayHandle(isize);

impl TrayHandle {
    fn post(&self, msg: u32, n: usize) {
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as _)), msg, WPARAM(n), LPARAM(0)) };
    }
    pub fn news(&self, broken: usize) {
        self.post(SHOW_NEWS, broken);
    }
    pub fn close(&self) {
        self.post(WM_CLOSE, 0);
    }
}

fn copy_to(field: &mut [u16], s: &str) {
    let room = field.len() - 1;
    field.fill(0);
    for (a, b) in field.iter_mut().zip(s.encode_utf16().take(room)) {
        *a = b;
    }
}

extern "system" fn window(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            FROM_ICON => match lp.0 as u32 {
                WM_LBUTTONUP | NIN_BALLOONUSERCLICK => TRAY.with_borrow(|t| t.iter().for_each(|t| (t.open)())),
                WM_RBUTTONUP | WM_CONTEXTMENU => menu(h),
                _ => {}
            },
            SHOW_NEWS => {
                // Copied out, because the shell can send messages to this window before the call returns.
                let shown = TRAY.with_borrow(|t| t.as_ref().map(|t| (t.data, (t.texts.news)(wp.0))));
                if let Some((mut data, text)) = shown {
                    copy_to(&mut data.szInfoTitle, "PathRescue");
                    copy_to(&mut data.szInfo, &text);
                    data.dwInfoFlags = NIIF_INFO;
                    data.uFlags |= NIF_INFO;
                    let _ok = Shell_NotifyIconW(NIM_MODIFY, &data).as_bool();
                    #[cfg(debug_assertions)]
                    eprintln!("notification shown: {_ok}, {text}");
                }
            }
            WM_DESTROY => {
                TRAY.with_borrow(|t| t.iter().for_each(|t| _ = Shell_NotifyIconW(NIM_DELETE, &t.data)));
                PostQuitMessage(0);
            }
            // Explorer was restarted and has forgotten the icon.
            _ if TRAY.with_borrow(|t| t.as_ref().is_some_and(|t| t.taskbar_created == msg)) => {
                TRAY.with_borrow(|t| t.iter().for_each(|t| _ = Shell_NotifyIconW(NIM_ADD, &t.data)))
            }
            _ => return DefWindowProcW(h, msg, wp, lp),
        }
    }
    LRESULT(0)
}

fn menu(h: HWND) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let (open, quit) = TRAY.with_borrow(|t| {
            t.as_ref().map(|t| (HSTRING::from(&t.texts.open), HSTRING::from(&t.texts.quit))).unwrap_or_default()
        });
        let _ = AppendMenuW(m, MF_STRING, OPEN, &open);
        let _ = AppendMenuW(m, MF_STRING, QUIT, &quit);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Without this the menu stays open when the user clicks elsewhere.
        let _ = SetForegroundWindow(h);
        let pick = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, None, h, None);
        let _ = DestroyMenu(m);
        match pick.0 as usize {
            OPEN => TRAY.with_borrow(|t| t.iter().for_each(|t| (t.open)())),
            QUIT => drop(DestroyWindow(h)),
            _ => {}
        }
    }
}

/// Shows the icon and handles its messages until it is closed. `ready` receives a handle to it.
pub fn run_tray(texts: TrayTexts, open: Box<dyn Fn()>, ready: impl FnOnce(TrayHandle)) -> windows::core::Result<()> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        let class = w!("PathRescueBackground");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: module.into(),
            lpszClassName: class,
            ..Default::default()
        });
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("PathRescue background"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        let mut icon = HICON::default();
        let exe = std::env::current_exe().map(|p| HSTRING::from(p.as_os_str())).unwrap_or_default();
        ExtractIconExW(PCWSTR(exe.as_ptr()), 0, None, Some(&mut icon), 1);
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: h,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: FROM_ICON,
            hIcon: icon,
            ..Default::default()
        };
        copy_to(&mut data.szTip, &texts.tip);
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        TRAY.set(Some(Tray { texts, open, data, taskbar_created }));
        ready(TrayHandle(h.0 as isize));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
