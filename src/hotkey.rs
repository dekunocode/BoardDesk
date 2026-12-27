//! Global hotkey registration (`RegisterHotKey` / `UnregisterHotKey`) running on a dedicated
//! Win32 message-only window thread for zero-reentrancy live preset switching and conflict detection.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HotkeyPreset {
    #[default]
    #[serde(rename = "ctrl_alt_b")]
    CtrlAltB,
    #[serde(rename = "ctrl_alt_n")]
    CtrlAltN,
    #[serde(rename = "alt_shift_b")]
    AltShiftB,
    #[serde(rename = "off")]
    Off,
}

impl HotkeyPreset {
    pub const ALL: [Self; 4] = [
        Self::CtrlAltB,
        Self::CtrlAltN,
        Self::AltShiftB,
        Self::Off,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlAltB => "Ctrl+Alt+B",
            Self::CtrlAltN => "Ctrl+Alt+N",
            Self::AltShiftB => "Alt+Shift+B",
            Self::Off => "Off",
        }
    }

    /// Returns `(win32_modifiers, virtual_key_code)` or `None` when disabled.
    pub fn win32_mod_vk(self) -> Option<(u32, u32)> {
        const MOD_ALT: u32 = 0x0001;
        const MOD_CONTROL: u32 = 0x0002;
        const MOD_SHIFT: u32 = 0x0004;
        const MOD_NOREPEAT: u32 = 0x4000;
        const VK_B: u32 = 0x42;
        const VK_N: u32 = 0x4E;

        match self {
            Self::CtrlAltB => Some((MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_B)),
            Self::CtrlAltN => Some((MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_N)),
            Self::AltShiftB => Some((MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_B)),
            Self::Off => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyStatus {
    Disabled,
    Registered(HotkeyPreset),
    Conflict { preset: HotkeyPreset, error_code: u32 },
}

pub struct GlobalHotkeyManager {
    #[cfg(target_os = "windows")]
    msg_hwnd: isize,
    #[cfg(target_os = "windows")]
    cmd_tx: std::sync::mpsc::Sender<(HotkeyPreset, std::sync::mpsc::Sender<HotkeyStatus>)>,
    #[cfg(target_os = "windows")]
    join: Option<std::thread::JoinHandle<()>>,
    pub status: HotkeyStatus,
}

impl GlobalHotkeyManager {
    pub fn start(
        initial: HotkeyPreset,
    ) -> Result<(Self, async_channel::Receiver<()>), String> {
        let (trigger_tx, trigger_rx) = async_channel::bounded::<()>(8);

        #[cfg(target_os = "windows")]
        {
            let (ready_tx, ready_rx) =
                std::sync::mpsc::channel::<Result<(isize, HotkeyStatus), String>>();
            let (cmd_tx, cmd_rx) =
                std::sync::mpsc::channel::<(HotkeyPreset, std::sync::mpsc::Sender<HotkeyStatus>)>();

            let join = std::thread::Builder::new()
                .name("boarddesk-global-hotkey".into())
                .spawn(move || {
                    win_hotkey::run_loop(initial, trigger_tx, cmd_rx, ready_tx);
                })
                .map_err(|e| format!("Failed to spawn hotkey listener thread: {e}"))?;

            let (msg_hwnd, status) = ready_rx
                .recv()
                .map_err(|_| "Hotkey listener thread exited during startup".to_string())??;

            Ok((
                Self {
                    msg_hwnd,
                    cmd_tx,
                    join: Some(join),
                    status,
                },
                trigger_rx,
            ))
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = trigger_tx;
            let status = if initial == HotkeyPreset::Off {
                HotkeyStatus::Disabled
            } else {
                HotkeyStatus::Registered(initial)
            };
            Ok((Self { status }, trigger_rx))
        }
    }

    pub fn set_preset(&mut self, preset: HotkeyPreset) -> HotkeyStatus {
        #[cfg(target_os = "windows")]
        {
            let (reply_tx, reply_rx) = std::sync::mpsc::channel::<HotkeyStatus>();
            if self.cmd_tx.send((preset, reply_tx)).is_ok() {
                win_hotkey::post_update_message(self.msg_hwnd);
                if let Ok(status) = reply_rx.recv_timeout(std::time::Duration::from_secs(2)) {
                    self.status = status.clone();
                    return status;
                }
            }
            self.status.clone()
        }

        #[cfg(not(target_os = "windows"))]
        {
            self.status = if preset == HotkeyPreset::Off {
                HotkeyStatus::Disabled
            } else {
                HotkeyStatus::Registered(preset)
            };
            self.status.clone()
        }
    }
}

impl Drop for GlobalHotkeyManager {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        {
            if self.msg_hwnd != 0 {
                win_hotkey::post_quit_message(self.msg_hwnd);
            }
            if let Some(handle) = self.join.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod win_hotkey {
    use std::ffi::c_void;
    use std::sync::mpsc;

    use super::{HotkeyPreset, HotkeyStatus};

    const HWND_MESSAGE: isize = -3;
    const WM_HOTKEY: u32 = 0x0312;
    const WM_APP_UPDATE_HOTKEY: u32 = 0x8001;
    const WM_APP_SHUTDOWN: u32 = 0x8002;
    const HOTKEY_ID: i32 = 0x4244;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            hwnd_parent: isize,
            hmenu: isize,
            hinstance: isize,
            lp_param: *mut c_void,
        ) -> isize;
        fn DestroyWindow(hwnd: isize) -> i32;
        fn RegisterHotKey(hwnd: isize, id: i32, fs_modifiers: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: isize, id: i32) -> i32;
        fn GetMessageW(lp_msg: *mut Msg, hwnd: isize, w_min: u32, w_max: u32) -> i32;
        fn PostMessageW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLastError() -> u32;
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn post_update_message(hwnd: isize) {
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_UPDATE_HOTKEY, 0, 0);
        }
    }

    pub fn post_quit_message(hwnd: isize) {
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_SHUTDOWN, 0, 0);
        }
    }

    fn apply_preset(hwnd: isize, preset: HotkeyPreset) -> HotkeyStatus {
        unsafe {
            let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
        }
        let Some((mods, vk)) = preset.win32_mod_vk() else {
            return HotkeyStatus::Disabled;
        };
        let ok = unsafe { RegisterHotKey(hwnd, HOTKEY_ID, mods, vk) };
        if ok != 0 {
            HotkeyStatus::Registered(preset)
        } else {
            let err = unsafe { GetLastError() };
            HotkeyStatus::Conflict {
                preset,
                error_code: err,
            }
        }
    }

    pub fn run_loop(
        initial: HotkeyPreset,
        trigger_tx: async_channel::Sender<()>,
        cmd_rx: mpsc::Receiver<(HotkeyPreset, mpsc::Sender<HotkeyStatus>)>,
        ready_tx: mpsc::Sender<Result<(isize, HotkeyStatus), String>>,
    ) {
        let class_name = to_wide_null("STATIC");
        let win_name = to_wide_null("BoardDeskHotkeyHost");
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                win_name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                0,
                0,
                std::ptr::null_mut(),
            )
        };
        if hwnd == 0 {
            let _ = ready_tx.send(Err("Failed to create Win32 message-only window".into()));
            return;
        }

        let initial_status = apply_preset(hwnd, initial);
        let _ = ready_tx.send(Ok((hwnd, initial_status)));

        let mut msg = Msg {
            hwnd: 0,
            message: 0,
            w_param: 0,
            l_param: 0,
            time: 0,
            pt: Point { x: 0, y: 0 },
            l_private: 0,
        };

        loop {
            let ret = unsafe { GetMessageW(&mut msg, hwnd, 0, 0) };
            if ret <= 0 {
                break;
            }
            match msg.message {
                WM_HOTKEY if msg.w_param as i32 == HOTKEY_ID => {
                    let _ = trigger_tx.try_send(());
                }
                WM_APP_UPDATE_HOTKEY => {
                    while let Ok((preset, reply_tx)) = cmd_rx.try_recv() {
                        let status = apply_preset(hwnd, preset);
                        let _ = reply_tx.send(status);
                    }
                }
                WM_APP_SHUTDOWN => {
                    break;
                }
                _ => {}
            }
        }

        unsafe {
            let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
            let _ = DestroyWindow(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_preset_labels_and_serde_roundtrip() {
        for preset in HotkeyPreset::ALL {
            let json = serde_json::to_string(&preset).unwrap();
            let parsed: HotkeyPreset = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, preset);
        }
        assert_eq!(HotkeyPreset::CtrlAltB.label(), "Ctrl+Alt+B");
        assert_eq!(HotkeyPreset::CtrlAltN.label(), "Ctrl+Alt+N");
        assert_eq!(HotkeyPreset::AltShiftB.label(), "Alt+Shift+B");
        assert_eq!(HotkeyPreset::Off.label(), "Off");
        assert!(HotkeyPreset::Off.win32_mod_vk().is_none());
        assert!(HotkeyPreset::CtrlAltB.win32_mod_vk().is_some());
    }

    #[test]
    fn global_hotkey_manager_starts_switches_to_off_and_drops_cleanly() {
        let (mut mgr, _rx) = GlobalHotkeyManager::start(HotkeyPreset::Off).unwrap();
        assert_eq!(mgr.status, HotkeyStatus::Disabled);
        // Switching to AltShiftB (or Off) returns a well-formed status without crashing.
        let st = mgr.set_preset(HotkeyPreset::AltShiftB);
        assert!(matches!(
            st,
            HotkeyStatus::Registered(HotkeyPreset::AltShiftB)
                | HotkeyStatus::Conflict {
                    preset: HotkeyPreset::AltShiftB,
                    ..
                }
        ));
        assert_eq!(mgr.set_preset(HotkeyPreset::Off), HotkeyStatus::Disabled);
        drop(mgr);
    }
}
