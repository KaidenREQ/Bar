//! Window creation, message loop, animation timers and app state.
//!
//! Rendering is CPU-side (see `render.rs`) and pushed to a layered window with
//! `UpdateLayeredWindow` (per-pixel alpha). The frame timer only runs fast while
//! something animates; fully idle it ticks 4x/second.
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use island_core::autostart::Autostart;
use island_core::clock::{self, LocalTime};
use island_core::config::{self, log_line, parse_hex, Config, ACCENTS, PET_COLORS};
use island_core::pet::{Pet, PetKind, PetState};
use island_core::spring::Spring;
use island_core::track::TrackInfo;
use tiny_skia::Pixmap;
use windows::core::{w, Error as WinError, Result as WinResult, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::media::{self, MediaShared, WM_MEDIA};
use crate::render::{self, Fonts, Scene, PAD};
use crate::tray::{self, MenuState};
use crate::winreg_key::WinRunKey;

const T_FRAME: usize = 1;
const T_HOVER: usize = 2;
const T_COLLAPSE: usize = 3;
const T_CFG: usize = 4;
const WM_MOUSELEAVE_: u32 = 0x02A3;

fn pixmap(w: i32, h: i32) -> WinResult<Pixmap> {
    Pixmap::new(w.max(1) as u32, h.max(1) as u32).ok_or_else(|| WinError::from(E_OUTOFMEMORY))
}

/// 32-bit top-down DIB selected into a memory DC; target of `UpdateLayeredWindow`.
struct Surface {
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Surface {
    fn new(w: i32, h: i32) -> WinResult<Surface> {
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(screen);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0);
            ReleaseDC(None, screen);
            let bmp = match bmp {
                Ok(b) if !bits.is_null() => b,
                Ok(_) => return Err(WinError::from(E_FAIL)),
                Err(e) => {
                    let _ = DeleteDC(mem);
                    return Err(e);
                }
            };
            let old = SelectObject(mem, HGDIOBJ(bmp.0));
            Ok(Surface { mem, bmp, old, bits: bits as *mut u8, w, h })
        }
    }

    /// Copies the pixmap (premultiplied RGBA) into the DIB (premultiplied BGRA) and shows it.
    fn present(&self, hwnd: HWND, x: i32, y: i32, pm: &Pixmap) -> WinResult<()> {
        let src = pm.data();
        if pm.width() as i32 != self.w || pm.height() as i32 != self.h {
            return Err(WinError::from(E_FAIL));
        }
        unsafe {
            let dst = std::slice::from_raw_parts_mut(self.bits, src.len());
            for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
            let pos = POINT { x, y };
            let size = SIZE { cx: self.w, cy: self.h };
            let zero = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(hwnd, HDC::default(), Some(&pos), Some(&size), self.mem, Some(&zero), COLORREF(0), Some(&blend), ULW_ALPHA)
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let _ = DeleteDC(self.mem);
        }
    }
}

struct App {
    hwnd: HWND,
    cfg: Config,
    cfg_mtime: Option<SystemTime>,
    scale: f32,
    pos: (i32, i32),
    surf: Option<Surface>,
    main: Pixmap,
    content: Pixmap,
    spring: Spring,
    pet: Pet,
    pet_over: bool,
    fonts: Fonts,
    shared: Arc<Mutex<MediaShared>>,
    track: Option<TrackInfo>,
    art: Option<Pixmap>,
    autostart: Autostart<WinRunKey>,
    icon: HICON,
    taskbar_msg: u32,
    start: Instant,
    last_frame: f32,
    last_sec: u8,
    timer_ms: u32,
    hovering: bool,
    visible: bool,
    dirty: bool,
}

fn now_local() -> LocalTime {
    let st = unsafe { GetLocalTime() };
    LocalTime { year: st.wYear, month: st.wMonth as u8, day: st.wDay as u8, weekday: st.wDayOfWeek as u8, hour: st.wHour as u8, minute: st.wMinute as u8, second: st.wSecond as u8 }
}

fn dist(ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    ((ax - bx).powi(2) + (ay - by).powi(2)).sqrt()
}

impl App {
    fn new(hwnd: HWND) -> WinResult<App> {
        let cfg = config::load();
        let start = Instant::now();
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
        let icon = tray::make_icon(cfg.accent_rgb())?;
        let mut app = App {
            hwnd,
            cfg_mtime: std::fs::metadata(config::config_path()).and_then(|m| m.modified()).ok(),
            scale: 1.0,
            pos: (0, 0),
            surf: None,
            main: pixmap(1, 1)?,
            content: pixmap(1, 1)?,
            spring: Spring::new(0.0),
            pet: Pet::new(PetKind::from_name(&cfg.pet), cfg.sleep_after_secs, 0.0),
            pet_over: false,
            fonts: Fonts::load(),
            shared: Arc::new(Mutex::new(MediaShared::default())),
            track: None,
            art: None,
            autostart: Autostart::new(WinRunKey, "DynamicIslandRust", &exe),
            icon,
            taskbar_msg: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            start,
            last_frame: 0.0,
            last_sec: 255,
            timer_ms: 250,
            hovering: false,
            visible: true,
            dirty: true,
            cfg,
        };
        app.relayout()?;
        Ok(app)
    }

    fn now(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }

    /// Recomputes DPI scale, canvas size and screen position (also on monitor/DPI change).
    fn relayout(&mut self) -> WinResult<()> {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd);
            self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
            let cw = ((self.cfg.width_expanded + 2.0 * PAD) * self.scale).ceil() as i32;
            let ch = ((self.cfg.height_expanded + PAD) * self.scale).ceil() as i32;
            let main = pixmap(cw, ch)?;
            let content = pixmap(cw, ch)?;
            let surf = Surface::new(cw, ch)?;
            let sw = GetSystemMetrics(SM_CXSCREEN);
            self.pos = ((sw - cw) / 2, (self.cfg.top_offset * self.scale) as i32);
            self.main = main;
            self.content = content;
            self.surf = Some(surf);
        }
        self.dirty = true;
        Ok(())
    }

    fn start_services(&mut self) {
        if !tray::add(self.hwnd, self.icon) {
            log_line("tray icon could not be added");
        }
        media::spawn(self.hwnd.0 as isize, self.shared.clone());
        unsafe {
            SetTimer(self.hwnd, T_FRAME, self.timer_ms, None);
            SetTimer(self.hwnd, T_CFG, 2000, None);
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.kick();
    }

    fn set_timer(&mut self, ms: u32) {
        if self.timer_ms != ms {
            unsafe { SetTimer(self.hwnd, T_FRAME, ms, None) };
            self.timer_ms = ms;
        }
    }

    /// Mark dirty and run the frame timer fast.
    fn kick(&mut self) {
        self.dirty = true;
        self.set_timer(16);
    }

    fn frame(&mut self) {
        let now = self.now();
        let dt = (now - self.last_frame).clamp(0.0, 0.05);
        self.last_frame = now;
        self.spring.step(dt, self.cfg.spring_stiffness, self.cfg.spring_damping);
        self.pet.tick(now);
        if !self.visible {
            self.set_timer(1000);
            return;
        }
        let lt = now_local();
        let sec_changed = lt.second != self.last_sec;
        self.last_sec = lt.second;
        let animating = !self.spring.settled();
        let playing = self.track.as_ref().map_or(false, |t| t.playing);
        let ambient = (self.cfg.show_pet && self.pet.state != PetState::Sleep) || (playing && self.cfg.show_equalizer);
        if animating || ambient || sec_changed || self.dirty {
            self.render(&lt);
            self.dirty = false;
        }
        let want = if animating {
            16
        } else if ambient {
            if self.spring.x > 0.5 { 33 } else { 66 }
        } else {
            250
        };
        self.set_timer(want);
    }

    fn render(&mut self, lt: &LocalTime) {
        let Some(surf) = self.surf.as_ref() else { return };
        let time = clock::format_time(lt, self.cfg.use_24h, self.cfg.show_seconds);
        let date = clock::format_date(lt);
        let progress = self.track.as_ref().map_or(0.0, |t| t.progress());
        let sc = Scene {
            cfg: &self.cfg,
            p: self.spring.x.max(0.0),
            t: self.start.elapsed().as_secs_f32(),
            time: &time,
            date: &date,
            track: self.track.as_ref(),
            progress,
            art: self.art.as_ref(),
            pet: &self.pet,
            scale: self.scale,
            fonts: &self.fonts,
            accent: self.cfg.accent_rgb(),
            pet_color: parse_hex(&self.cfg.pet_color).unwrap_or([242, 242, 242]),
        };
        render::draw(&sc, &mut self.main, &mut self.content);
        if let Err(e) = surf.present(self.hwnd, self.pos.0, self.pos.1, &self.main) {
            log_line(&format!("present failed: {e}"));
        }
    }

    // ---- input ----

    fn pet_hit(&self, lx: f32, ly: f32) -> bool {
        if !self.cfg.show_pet {
            return false;
        }
        let (cx, cy, r) = if self.spring.x > 0.5 { render::pet_spot_expanded(&self.cfg) } else { render::pet_spot_collapsed(&self.cfg) };
        dist(lx, ly, cx, cy) <= r + 6.0
    }

    fn on_mouse_move(&mut self, x: i32, y: i32) {
        let now = self.now();
        if !self.hovering {
            self.hovering = true;
            unsafe {
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                let _ = KillTimer(self.hwnd, T_COLLAPSE);
                SetTimer(self.hwnd, T_HOVER, self.cfg.hover_delay_ms.max(10), None);
            }
        }
        let over = self.pet_hit(x as f32 / self.scale, y as f32 / self.scale);
        if over != self.pet_over {
            self.pet_over = over;
            if over { self.pet.hover(now) } else { self.pet.leave(now) }
            self.kick();
        }
    }

    fn on_mouse_leave(&mut self) {
        let now = self.now();
        self.hovering = false;
        if self.pet_over {
            self.pet_over = false;
            self.pet.leave(now);
        }
        unsafe {
            let _ = KillTimer(self.hwnd, T_HOVER);
            SetTimer(self.hwnd, T_COLLAPSE, self.cfg.collapse_delay_ms.max(10), None);
        }
        self.kick();
    }

    fn on_click(&mut self, x: i32, y: i32) {
        let (lx, ly) = (x as f32 / self.scale, y as f32 / self.scale);
        let now = self.now();
        if self.pet_hit(lx, ly) {
            self.pet.click(now);
            self.kick();
            return;
        }
        if self.spring.x > 0.8 {
            if self.track.is_some() {
                let (pv, pl, nx) = render::control_centers(&self.cfg);
                if dist(lx, ly, pv.0, pv.1) <= 20.0 {
                    media::prev(&self.shared);
                } else if dist(lx, ly, pl.0, pl.1) <= 20.0 {
                    media::play_pause(&self.shared);
                } else if dist(lx, ly, nx.0, nx.1) <= 20.0 {
                    media::next(&self.shared);
                }
            }
        } else {
            self.spring.target = 1.0;
            self.kick();
        }
    }

    fn on_timer(&mut self, id: usize) {
        match id {
            T_FRAME => self.frame(),
            T_HOVER => {
                unsafe { let _ = KillTimer(self.hwnd, T_HOVER); }
                if self.hovering {
                    self.spring.target = 1.0;
                    self.kick();
                }
            }
            T_COLLAPSE => {
                unsafe { let _ = KillTimer(self.hwnd, T_COLLAPSE); }
                if !self.hovering {
                    self.spring.target = 0.0;
                    self.kick();
                }
            }
            T_CFG => {
                self.check_config();
                unsafe {
                    // Stay above other topmost windows.
                    let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            _ => {}
        }
    }

    /// Called when SMTC state changed.
    fn on_media(&mut self) {
        let new = {
            let g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            g.track.clone()
        };
        let changed = match (&self.track, &new) {
            (Some(a), Some(b)) => !a.same_track(b),
            (None, Some(_)) => true,
            _ => false,
        };
        if changed {
            self.art = new.as_ref().and_then(|t| t.art.as_ref()).and_then(|rgba| art_pixmap(rgba));
            // Peek: briefly expand on a new track while playing.
            if new.as_ref().map_or(false, |t| t.playing) && !self.hovering {
                self.spring.target = 1.0;
                unsafe { SetTimer(self.hwnd, T_COLLAPSE, 2600, None) };
            }
        }
        self.track = new;
        self.kick();
    }

    // ---- config / tray ----

    fn check_config(&mut self) {
        let m = std::fs::metadata(config::config_path()).and_then(|m| m.modified()).ok();
        if m != self.cfg_mtime {
            self.cfg_mtime = m;
            let old = (self.cfg.width_expanded, self.cfg.height_expanded, self.cfg.top_offset);
            self.cfg = config::load();
            self.apply_cfg(old);
        }
    }

    fn apply_cfg(&mut self, old: (f32, f32, f32)) {
        self.pet.kind = PetKind::from_name(&self.cfg.pet);
        self.pet.sleep_after = self.cfg.sleep_after_secs;
        if old != (self.cfg.width_expanded, self.cfg.height_expanded, self.cfg.top_offset) {
            if let Err(e) = self.relayout() {
                log_line(&format!("relayout failed: {e}"));
            }
        }
        self.kick();
    }

    fn save_cfg(&mut self) {
        if let Err(e) = self.cfg.save() {
            log_line(&format!("config save failed: {e}"));
        }
        self.cfg_mtime = std::fs::metadata(config::config_path()).and_then(|m| m.modified()).ok();
        self.pet.kind = PetKind::from_name(&self.cfg.pet);
        self.kick();
    }

    fn menu_state(&self) -> MenuState {
        MenuState {
            visible: self.visible,
            pet: self.pet.kind,
            pet_color: self.cfg.pet_color.clone(),
            accent: self.cfg.accent.clone(),
            autostart: self.autostart.is_enabled().unwrap_or(false),
        }
    }

    fn handle_cmd(&mut self, cmd: u32) {
        match cmd {
            tray::CMD_TOGGLE => self.toggle_visible(),
            c if (tray::CMD_PET..tray::CMD_PET + 3).contains(&c) => {
                self.cfg.pet = PetKind::ALL[(c - tray::CMD_PET) as usize].name().into();
                self.save_cfg();
            }
            c if (tray::CMD_PET_COLOR..tray::CMD_PET_COLOR + 6).contains(&c) => {
                self.cfg.pet_color = PET_COLORS[(c - tray::CMD_PET_COLOR) as usize].1.into();
                self.save_cfg();
            }
            c if (tray::CMD_ACCENT..tray::CMD_ACCENT + 6).contains(&c) => {
                self.cfg.accent = ACCENTS[(c - tray::CMD_ACCENT) as usize].1.into();
                self.save_cfg();
            }
            tray::CMD_AUTOSTART => {
                if let Err(e) = self.autostart.toggle() {
                    log_line(&format!("autostart toggle failed: {e}"));
                }
            }
            tray::CMD_CONFIG => unsafe {
                let path = tray::wide(&config::config_path().display().to_string());
                ShellExecuteW(HWND::default(), w!("open"), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
            },
            tray::CMD_EXIT => unsafe {
                let _ = DestroyWindow(self.hwnd);
            },
            _ => {}
        }
    }

    fn toggle_visible(&mut self) {
        self.visible = !self.visible;
        unsafe {
            let _ = ShowWindow(self.hwnd, if self.visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        self.kick();
    }
}

/// Converts straight RGBA bytes (128x128) into a premultiplied pixmap.
fn art_pixmap(rgba: &[u8]) -> Option<Pixmap> {
    if rgba.len() != 128 * 128 * 4 {
        return None;
    }
    let mut pm = Pixmap::new(128, 128)?;
    for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        let a = s[3] as u32;
        d[0] = (s[0] as u32 * a / 255) as u8;
        d[1] = (s[1] as u32 * a / 255) as u8;
        d[2] = (s[2] as u32 * a / 255) as u8;
        d[3] = s[3];
    }
    Some(pm)
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let (x, y) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
        match msg {
            WM_TIMER => (*ptr).on_timer(wp.0),
            WM_MOUSEMOVE => (*ptr).on_mouse_move(x, y),
            WM_MOUSELEAVE_ => (*ptr).on_mouse_leave(),
            WM_LBUTTONUP => (*ptr).on_click(x, y),
            WM_MEDIA => (*ptr).on_media(),
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                if let Err(e) = (*ptr).relayout() {
                    log_line(&format!("relayout failed: {e}"));
                }
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            tray::WM_TRAY => {
                let ev = (lp.0 & 0xFFFF) as u32;
                if ev == WM_RBUTTONUP {
                    // Re-borrow around the blocking menu: it pumps messages into this proc.
                    let st = (*ptr).menu_state();
                    let cmd = tray::show_menu(hwnd, &st);
                    (*ptr).handle_cmd(cmd);
                } else if ev == WM_LBUTTONUP {
                    (*ptr).toggle_visible();
                }
            }
            WM_DESTROY => {
                tray::remove(hwnd);
                PostQuitMessage(0);
            }
            m if m == (*ptr).taskbar_msg && m != 0 => {
                let _ = tray::add(hwnd, (*ptr).icon);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}

/// Creates the overlay and runs the message loop until exit.
pub fn run() -> WinResult<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _guard = CreateMutexW(None, false, w!("Local\\DynamicIslandRustSingleton"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        let hinst = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("DynamicIslandWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("Dynamic Island"),
            WS_POPUP,
            0,
            0,
            10,
            10,
            None,
            None,
            hinst,
            None,
        )?;
        let app = Box::into_raw(Box::new(App::new(hwnd)?));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, app as isize);
        (*app).start_services();

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        drop(Box::from_raw(app));
    }
    Ok(())
}
