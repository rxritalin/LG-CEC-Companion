use crate::controller::{CompanionController, PowerEvent};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{GetLastError, CloseHandle, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
    RegisterPowerSettingNotification, UnregisterPowerSettingNotification, POWERBROADCAST_SETTING,
};
const PBT_APMSUSPEND: u32 = 0x0004;
const PBT_APMRESUMESUSPEND: u32 = 0x0007;
const PBT_APMRESUMEAUTOMATIC: u32 = 0x0012;
const PBT_POWERSETTINGCHANGE: u32 = 0x8013;
const WM_SYSCOMMAND: u32 = 0x0112;
const SC_MONITORPOWER: usize = 0xF170;

pub fn turn_off_displays() {
    unsafe {
        let hwnd_broadcast = 0xFFFFusize as HWND;
        PostMessageW(hwnd_broadcast, WM_SYSCOMMAND, SC_MONITORPOWER, 2);
    }
}
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};
use windows_sys::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetMessageW, PostMessageW,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, ShowWindow, TranslateMessage,
    UnregisterClassW, DEVICE_NOTIFY_WINDOW_HANDLE, MSG, SW_RESTORE, SW_SHOW, WM_CLOSE,
    WM_DESTROY, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_WTSSESSION_CHANGE, WNDCLASSW,
    WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};
use windows_sys::core::GUID;

// GUID_CONSOLE_DISPLAY_STATE: 6FE69556-704A-47A0-8F24-C28D936FDA47
const GUID_CONSOLE_DISPLAY_STATE: GUID = GUID {
    data1: 0x6FE69556,
    data2: 0x704A,
    data3: 0x47A0,
    data4: [0x8F, 0x24, 0xC2, 0x8D, 0x93, 0x6F, 0xDA, 0x47],
};

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub struct LockHandle(HANDLE);

impl Drop for LockHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub fn acquire_lock() -> Option<LockHandle> {
    let name = to_wide("Global\\LG-CEC-Companion-SingleInstance");
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            return None;
        }
        Some(LockHandle(handle))
    }
}

pub fn get_idle_seconds() -> f64 {
    unsafe {
        let mut lii = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut lii) != 0 {
            let tick = GetTickCount64();
            let elapsed_ms = (tick as u32).wrapping_sub(lii.dwTime);
            return elapsed_ms as f64 / 1000.0;
        }
    }
    0.0
}

pub fn set_run_at_startup(enabled: bool) -> Result<String, String> {
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let value_name = to_wide("LG-CEC-Companion");
    unsafe {
        let mut hkey = std::ptr::null_mut();
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE | KEY_QUERY_VALUE, &mut hkey);
        if rc != 0 {
            return Err(format!("Registry open failed (code {rc})"));
        }
        let res = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\" --tray", exe.display());
            let wide_cmd = to_wide(&cmd);
            let bytes_len = (wide_cmd.len() * 2) as u32;
            let set_rc = RegSetValueExW(hkey, value_name.as_ptr(), 0, REG_SZ, wide_cmd.as_ptr() as *const u8, bytes_len);
            if set_rc == 0 {
                Ok("Enabled Windows startup".into())
            } else {
                Err(format!("Registry write failed (code {set_rc})"))
            }
        } else {
            let _ = RegDeleteValueW(hkey, value_name.as_ptr());
            Ok("Disabled Windows startup".into())
        };
        RegCloseKey(hkey);
        res
    }
}

pub fn is_run_at_startup_enabled() -> bool {
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let value_name = to_wide("LG-CEC-Companion");
    unsafe {
        let mut hkey = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_QUERY_VALUE, &mut hkey) != 0 {
            return false;
        }
        let rc = RegQueryValueExW(hkey, value_name.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        RegCloseKey(hkey);
        rc == 0
    }
}

pub fn restore_main_window() {
    let title = to_wide("LG-CEC-Companion");
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_SHOW);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
}

pub struct ListenerHandle {
    hwnd: Arc<AtomicIsize>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for ListenerHandle {
    fn drop(&mut self) {
        let raw = self.hwnd.load(Ordering::SeqCst);
        if raw != 0 {
            unsafe {
                PostMessageW(raw as HWND, WM_CLOSE, 0, 0);
            }
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct WindowCtx {
    controller: CompanionController,
    power_notify: isize,
    service_handles_cec: bool,
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
        hwnd,
        windows_sys::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
    ) as *mut WindowCtx;

    if !ptr.is_null() {
        let ctx = &mut *ptr;
        match msg {
            WM_POWERBROADCAST if !ctx.service_handles_cec => {
                match wparam as u32 {
                    PBT_APMSUSPEND => {
                        ctx.controller.log("Win32 event: PBT_APMSUSPEND (PC sleeping)");
                        let ctrl = ctx.controller.clone();
                        std::thread::spawn(move || ctrl.handle_event(PowerEvent::Suspend));
                    }
                    PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
                        ctx.controller.log("Win32 event: PBT_APMRESUME (PC waking)");
                        let ctrl = ctx.controller.clone();
                        std::thread::spawn(move || ctrl.handle_event(PowerEvent::Resume));
                    }
                    PBT_POWERSETTINGCHANGE if lparam != 0 => {
                        let setting = &*(lparam as *const POWERBROADCAST_SETTING);
                        if setting.PowerSetting.data1 == GUID_CONSOLE_DISPLAY_STATE.data1
                            && setting.PowerSetting.data2 == GUID_CONSOLE_DISPLAY_STATE.data2
                            && setting.PowerSetting.data3 == GUID_CONSOLE_DISPLAY_STATE.data3
                            && setting.PowerSetting.data4 == GUID_CONSOLE_DISPLAY_STATE.data4
                            && setting.DataLength >= 1
                        {
                            let state = setting.Data[0];
                            if state == 0 {
                                ctx.controller.log("Win32 event: Console Display OFF");
                                let ctrl = ctx.controller.clone();
                                std::thread::spawn(move || ctrl.handle_event(PowerEvent::DisplayOff));
                            } else if state == 1 {
                                ctx.controller.log("Win32 event: Console Display ON");
                                let ctrl = ctx.controller.clone();
                                std::thread::spawn(move || ctrl.handle_event(PowerEvent::DisplayOn));
                            }
                        }
                    }
                    _ => {}
                }
                return 1;
            }
            WM_WTSSESSION_CHANGE => {
                if wparam as u32 == WTS_SESSION_LOCK {
                    let sleep_displays = ctx
                        .controller
                        .state
                        .lock()
                        .map(|s| !s.paused && s.config.sleep_displays_on_lock)
                        .unwrap_or(false);
                    if sleep_displays {
                        ctx.controller.log("Win32 event: Session LOCKED -> sleeping Windows displays in 2s");
                        std::thread::spawn(|| {
                            std::thread::sleep(std::time::Duration::from_secs(2));
                            turn_off_displays();
                        });
                    }
                    if !ctx.service_handles_cec {
                        ctx.controller.log("Win32 event: Session LOCKED");
                        let ctrl = ctx.controller.clone();
                        std::thread::spawn(move || ctrl.handle_event(PowerEvent::SessionLock));
                    }
                } else if wparam as u32 == WTS_SESSION_UNLOCK && !ctx.service_handles_cec {
                    ctx.controller.log("Win32 event: Session UNLOCKED");
                    let ctrl = ctx.controller.clone();
                    std::thread::spawn(move || ctrl.handle_event(PowerEvent::SessionUnlock));
                }
                return 0;
            }
            WM_QUERYENDSESSION if !ctx.service_handles_cec => {
                ctx.controller.log("Win32 event: WM_QUERYENDSESSION (Shutdown/Logoff)");
                ctx.controller.handle_event(PowerEvent::Shutdown);
                return 1;
            }
            WM_DESTROY => {
                if ctx.power_notify != 0 {
                    UnregisterPowerSettingNotification(ctx.power_notify);
                }
                WTSUnRegisterSessionNotification(hwnd);
                PostQuitMessage(0);
                let _ = Box::from_raw(ptr);
                windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                    hwnd,
                    windows_sys::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                    0,
                );
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn start_listener(controller: CompanionController, service_handles_cec: bool) -> ListenerHandle {
    let hwnd_atomic = Arc::new(AtomicIsize::new(0));
    let hwnd_clone = hwnd_atomic.clone();

    let thread = std::thread::spawn(move || unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let class_name = to_wide("LGCECCompanionWinPowerClass");
        let wnd_name = to_wide("LG-CEC-Companion Power Listener");

        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            wnd_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );

        if !hwnd.is_null() {
            hwnd_clone.store(hwnd as isize, Ordering::SeqCst);
            let power_notify = if service_handles_cec {
                0
            } else {
                RegisterPowerSettingNotification(
                    hwnd as HANDLE,
                    &GUID_CONSOLE_DISPLAY_STATE,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                )
            };
            WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);

            let ctx = Box::new(WindowCtx {
                controller,
                power_notify,
                service_handles_cec,
            });
            windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                Box::into_raw(ctx) as isize,
            );

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        UnregisterClassW(class_name.as_ptr(), hinstance);
    });

    ListenerHandle {
        hwnd: hwnd_atomic,
        thread: Some(thread),
    }
}
