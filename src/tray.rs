// The owning eframe thread pumps this hidden notification window.
use std::{
    mem::size_of,
    ptr::{null, null_mut},
    sync::atomic::{AtomicI32, Ordering},
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};
static EVENT: AtomicI32 = AtomicI32::new(-1);
const CALLBACK: u32 = WM_APP + 7;
unsafe extern "system" fn events(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message != CALLBACK {
            return DefWindowProcW(hwnd, message, w, l);
        }
        match l as u32 {
            WM_LBUTTONUP => EVENT.store(0, Ordering::Release),
            WM_RBUTTONUP => {
                let menu = CreatePopupMenu();
                if menu.is_null() {
                    return 0;
                }
                for (i, label) in [
                    "Show dashboard",
                    "Start runner",
                    "Stop runner",
                    "Restart runner",
                    "Open Actions",
                    "Exit Manager",
                ]
                .iter()
                .enumerate()
                {
                    let text: Vec<u16> = label.encode_utf16().chain([0]).collect();
                    AppendMenuW(menu, MF_STRING, i + 1, text.as_ptr());
                }
                let mut pos = POINT::default();
                if GetCursorPos(&mut pos) != 0 {
                    SetForegroundWindow(hwnd);
                    let id = TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_RIGHTBUTTON,
                        pos.x,
                        pos.y,
                        0,
                        hwnd,
                        null(),
                    );
                    if id > 0 {
                        EVENT.store(id - 1, Ordering::Release)
                    }
                    PostMessageW(hwnd, WM_NULL, 0, 0);
                }
                DestroyMenu(menu);
            }
            _ => {}
        }
        0
    }
}
pub struct Tray(HWND);
fn fill<const N: usize>(buf: &mut [u16; N], s: &str) {
    for (slot, c) in buf.iter_mut().take(N - 1).zip(s.encode_utf16()) {
        *slot = c
    }
}
impl Tray {
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            hWnd: self.0,
            uID: 1,
            ..Default::default()
        }
    }
    pub fn new() -> Option<Self> {
        unsafe {
            let class = windows_sys::w!("LcaRunnerManager.Notification");
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                hInstance: instance,
                lpszClassName: class,
                lpfnWndProc: Some(events),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class,
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let tray = Self(hwnd);
            let mut data = tray.data();
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = CALLBACK;
            data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
            fill(&mut data.szTip, "Runner Manager");
            (Shell_NotifyIconW(NIM_ADD, &data) != 0).then_some(tray)
        }
    }
    pub fn update(&self, message: &str, notify: bool) {
        let mut data = self.data();
        data.uFlags = NIF_TIP;
        fill(&mut data.szTip, message);
        if notify {
            data.uFlags |= NIF_INFO;
            data.dwInfoFlags = NIIF_INFO;
            fill(&mut data.szInfoTitle, "Runner Manager");
            fill(&mut data.szInfo, message);
        }
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }
}
pub fn poll() -> i32 {
    EVENT.swap(-1, Ordering::AcqRel)
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data());
            DestroyWindow(self.0);
        }
    }
}
