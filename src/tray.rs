//! Tray icon and right-click menu.
use island_core::config::{ACCENTS, PET_COLORS};
use island_core::pet::PetKind;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Tray callback message.
pub const WM_TRAY: u32 = WM_APP + 1;

pub const CMD_TOGGLE: u32 = 1;
pub const CMD_PET: u32 = 10; // +0..2
pub const CMD_PET_COLOR: u32 = 20; // +0..5
pub const CMD_ACCENT: u32 = 40; // +0..5
pub const CMD_AUTOSTART: u32 = 60;
pub const CMD_CONFIG: u32 = 61;
pub const CMD_TEST: u32 = 62;
pub const CMD_TIMER: u32 = 70; // 70=5m 71=10m 72=Pomodoro 73=45m 74=stop
pub const CMD_SOUND_MUTE: u32 = 80;
pub const CMD_SOUND_DEFAULT: u32 = 81;
pub const CMD_SOUND_BASE: u32 = 100; // +0..13 (wav files)
pub const CMD_EXIT: u32 = 99;

/// What the menu needs to show check marks.
pub struct MenuState {
    pub visible: bool,
    pub pet: PetKind,
    pub pet_color: String,
    pub accent: String,
    pub autostart: bool,
    pub timer_active: bool,
    /// Current `notif_sound` value ("", "mute" or a path).
    pub sound: String,
    /// (label, path) of selectable .wav files.
    pub wavs: Vec<(String, String)>,
}

/// UTF-16, NUL-terminated.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Draws a 16x16 accent-colored dot as the tray icon.
pub fn make_icon(accent: [u8; 3]) -> windows::core::Result<HICON> {
    let n = 16usize;
    let mut xor = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
            if (dx * dx + dy * dy).sqrt() <= 6.8 {
                let i = (y * n + x) * 4;
                xor[i..i + 4].copy_from_slice(&[accent[2], accent[1], accent[0], 255]);
            }
        }
    }
    let and = vec![0u8; n * n / 8];
    unsafe {
        let hinst = HINSTANCE(GetModuleHandleW(None)?.0);
        CreateIcon(hinst, n as i32, n as i32, 1, 32, and.as_ptr(), xor.as_ptr())
    }
}

/// Adds the tray icon. Returns false on failure (logged by caller).
pub fn add(hwnd: HWND, icon: HICON) -> bool {
    unsafe {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: icon,
            ..Default::default()
        };
        for (i, c) in "Dynamic Island".encode_utf16().enumerate() {
            nid.szTip[i] = c;
        }
        Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
    }
}

/// Removes the tray icon.
pub fn remove(hwnd: HWND) {
    unsafe {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn item(menu: HMENU, id: u32, text: &str, checked: bool) {
    let t = wide(text);
    let flags = if checked { MF_STRING | MF_CHECKED } else { MF_STRING };
    unsafe {
        let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(t.as_ptr()));
    }
}

fn submenu(menu: HMENU, sub: HMENU, text: &str) {
    let t = wide(text);
    unsafe {
        let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(t.as_ptr()));
    }
}

/// Shows the menu at the cursor and returns the chosen command id (0 = none).
pub fn show_menu(hwnd: HWND, st: &MenuState) -> u32 {
    unsafe {
        let (Ok(menu), Ok(pets), Ok(colors), Ok(accents)) =
            (CreatePopupMenu(), CreatePopupMenu(), CreatePopupMenu(), CreatePopupMenu())
        else {
            return 0;
        };
        item(menu, CMD_TOGGLE, if st.visible { "Hide island" } else { "Show island" }, false);
        for (i, k) in PetKind::ALL.iter().enumerate() {
            item(pets, CMD_PET + i as u32, k.label(), *k == st.pet);
        }
        for (i, (name, hex)) in PET_COLORS.iter().enumerate() {
            item(colors, CMD_PET_COLOR + i as u32, name, hex.eq_ignore_ascii_case(&st.pet_color));
        }
        for (i, (name, hex)) in ACCENTS.iter().enumerate() {
            item(accents, CMD_ACCENT + i as u32, name, hex.eq_ignore_ascii_case(&st.accent));
        }
        let (timers, sounds) = match (CreatePopupMenu(), CreatePopupMenu()) {
            (Ok(a), Ok(b)) => (a, b),
            _ => return 0,
        };
        for (i, label) in ["5 minutes", "10 minutes", "Pomodoro 25 + 5", "45 minutes"].iter().enumerate() {
            item(timers, CMD_TIMER + i as u32, label, false);
        }
        if st.timer_active {
            item(timers, CMD_TIMER + 4, "Stop timer", false);
        }
        item(sounds, CMD_SOUND_MUTE, "Mute", st.sound == "mute");
        item(sounds, CMD_SOUND_DEFAULT, "System beep", st.sound.is_empty());
        for (i, (label, path)) in st.wavs.iter().enumerate().take(14) {
            item(sounds, CMD_SOUND_BASE + i as u32, label, *path == st.sound);
        }
        submenu(menu, pets, "Pet");
        submenu(menu, colors, "Pet color");
        submenu(menu, accents, "Accent color");
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        submenu(menu, timers, "Timer");
        submenu(menu, sounds, "Notification sound");
        item(menu, CMD_TEST, "Test notification", false);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        item(menu, CMD_AUTOSTART, "Start with Windows", st.autostart);
        item(menu, CMD_CONFIG, "Edit settings (config.json)", false);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        item(menu, CMD_EXIT, "Exit", false);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd); // required so the menu closes when clicking elsewhere
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, None);
        let _ = PostMessageW(hwnd, WM_NULL, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
        let _ = DestroyMenu(menu); // destroys submenus too
        cmd.0 as u32
    }
}
