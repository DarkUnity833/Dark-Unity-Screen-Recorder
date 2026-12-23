#![windows_subsystem = "windows"]
// SPDX-License-Identifier: GPL-3.0-only
// Dark Unity Screen Recorder

use anyhow::{anyhow, Result};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::ptr::{copy_nonoverlapping, null_mut};
use std::sync::{Arc, Condvar, Mutex};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, COLORREF, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, MonitorFromRect, DEVMODEW, ENUM_CURRENT_SETTINGS,
    MONITOR_DEFAULTTOPRIMARY,
    AlphaBlend, BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
    CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint,
    CombineRgn, CreateRectRgn, ExcludeClipRect, FillRect, GetDC, GetDIBits, GetStockObject,
    HRGN, IntersectClipRect, RGN_DIFF, SetWindowRgn,
    InvalidateRect, LineTo, MoveToEx, Polygon, Rectangle, ReleaseDC, SelectClipRgn, SelectObject,
    SetBkColor, SetBkMode, SetTextColor, StretchDIBits, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_LEFT, DT_NOCLIP, DT_SINGLELINE,
    DT_VCENTER, HBRUSH, HDC, HOLLOW_BRUSH, OUT_DEFAULT_PRECIS, PS_DASH, PS_SOLID, SRCCOPY,
    TRANSPARENT,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey,
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_A, VK_BACK,
    VK_C, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_R, VK_RETURN, VK_S, VK_SHIFT, VK_SNAPSHOT, VK_Z,
};
use windows::Win32::UI::Shell::{
    SHBrowseForFolderW, Shell_NotifyIconW, BROWSEINFOW, NOTIFYICONDATAW, NIF_ICON, NIF_MESSAGE,
    NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWCP_ROUND, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
    DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW,
    GetAncestor, GetCursorPos, GetDlgItem, GetMessageW, GetSystemMetrics, GetWindowRect,
    InsertMenuW, IsWindowVisible, KillTimer, LoadCursorW, LoadIconW, MessageBoxW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer,
    SetWindowDisplayAffinity, SetWindowPos, SetWindowTextW, ShowWindow,
    TrackPopupMenu,
    TranslateMessage, WindowFromPoint, BN_CLICKED, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL,
    CB_SETCURSEL, CS_HREDRAW, CS_VREDRAW, GA_ROOT, HMENU, HWND_TOPMOST, IDC_ARROW, IDC_CROSS,
    IDI_APPLICATION, LWA_ALPHA, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MF_BYPOSITION,
    MF_SEPARATOR, MF_STRING, MSG, SET_WINDOW_POS_FLAGS, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD, WDA_EXCLUDEFROMCAPTURE, WINDOW_STYLE, WM_APP, WM_CHAR, WM_CLOSE, WM_COMMAND,
    WM_DESTROY, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_PAINT, WM_RBUTTONUP,
    WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_CAPTION, WS_CHILD,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU,
    WS_VISIBLE,
    BS_OWNERDRAW,
};

const WM_TRAYICON: u32 = WM_APP + 1;
const HOTKEY_PRTSCN: i32 = 1;
const HOTKEY_CUSTOM_SNIP: i32 = 2;
const HOTKEY_RECORD: i32 = 3;

const CMD_SNIP: usize = 1001;
const CMD_EXIT: usize = 1002;
const CMD_SETTINGS: usize = 1003;
const CMD_STOP_REC: usize = 1004;

// Настройки (без чекбоксов Ctrl/Alt/Shift — оба хоткея задаются захватом кнопок)
const IDC_BTN_CAPTURE_SNIP_HK: isize = 2004;
const IDC_BTN_SAVE: isize = 2005;
const IDC_BTN_CANCEL: isize = 2006;
const IDC_BTN_CAPTURE_REC_HK: isize = 2007;
const IDC_EDT_OUTPUT_DIR: isize = 2008;
const IDC_BTN_BROWSE_DIR: isize = 2009;
const IDC_CMB_FPS: isize = 2010;
const IDC_CMB_BITRATE: isize = 2011;
const IDC_CMB_QUALITY: isize = 2012;
const IDC_CMB_COUNTDOWN: isize = 2013;
const IDC_CHK_AUTOSTART: isize = 2014;

const COUNTDOWN_OPTIONS: &[u32] = &[0, 3, 5, 10];
const COUNTDOWN_TIMER_ID: usize = 2;
const TOAST_TIMER_ID: usize = 3;

const STARTUP_TOASTS: &[&str] = &[
    "Я тут",
    "Я здесь",
    "Я запущен",
    "i'm here",
    "тутачки",
    "я готов",
    "готов",
    "загружено",
];

// Меню выбора источника записи
const CMD_REC_REGION: usize = 3001;
const CMD_REC_WINDOW: usize = 3002;
const CMD_REC_SCREEN: usize = 3003;

// HUD записи
const HUD_TIMER_ID: usize = 1;
const HUD_BTN_PAUSE: isize = 4001;
const HUD_BTN_STOP: isize = 4002;

const CF_DIB_ID: u32 = 8;

const FPS_OPTIONS: &[u32] = &[30, 60, 120, 180];
const BITRATE_OPTIONS: &[u32] = &[15, 30, 60, 100];

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

const PALETTE: &[COLORREF] = &[
    rgb(239, 68, 68),   // красный
    rgb(250, 204, 21),  // жёлтый
    rgb(34, 197, 94),   // зелёный
    rgb(56, 189, 248),  // голубой
    rgb(59, 130, 246),  // синий
    rgb(255, 255, 255), // белый
    rgb(17, 24, 39),    // чёрный
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    None,
    Pen,
    Marker,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Text,
}

#[derive(Clone)]
enum Annotation {
    Stroke {
        points: Vec<POINT>,
        color: COLORREF,
        width: i32,
        marker: bool,
    },
    Line {
        a: POINT,
        b: POINT,
        color: COLORREF,
        width: i32,
    },
    Arrow {
        a: POINT,
        b: POINT,
        color: COLORREF,
        width: i32,
    },
    Rect {
        rect: RECT,
        color: COLORREF,
        width: i32,
    },
    Ellipse {
        rect: RECT,
        color: COLORREF,
        width: i32,
    },
    Text {
        pos: POINT,
        text: String,
        color: COLORREF,
    },
}

#[derive(Clone, Copy)]
struct UiButton {
    rect: RECT,
    kind: UiButtonKind,
}

#[derive(Clone, Copy)]
enum UiButtonKind {
    Tool(Tool),
    Color(usize),
    Undo,
    RecordRegion,
    SavePng,
    CopyClipboard,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureTarget {
    Snip,
    Record,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct HotkeyConfig {
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
    vk: u32,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: true,
            win: false,
            vk: VK_A.0 as u32,
        }
    }
}

impl HotkeyConfig {
    fn default_record() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: true,
            win: false,
            vk: VK_R.0 as u32,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VideoQuality {
    Max,
    High,
    Balanced,
}

impl VideoQuality {
    fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::High,
            2 => Self::Balanced,
            _ => Self::Max,
        }
    }

    fn to_index(self) -> usize {
        match self {
            Self::Max => 0,
            Self::High => 1,
            Self::Balanced => 2,
        }
    }

    fn to_cfg_str(self) -> &'static str {
        match self {
            Self::Max => "max",
            Self::High => "high",
            Self::Balanced => "balanced",
        }
    }

    fn from_cfg_str(s: &str) -> Self {
        match s {
            "high" => Self::High,
            "balanced" => Self::Balanced,
            _ => Self::Max,
        }
    }
}

#[derive(Clone, Copy)]
struct VideoConfig {
    fps: u32,
    bitrate_mbps: u32,
    quality: VideoQuality,
    countdown_sec: u32,
}

impl Default for VideoConfig {
    fn default() -> Self {
        Self {
            fps: 60,
            bitrate_mbps: 60,
            quality: VideoQuality::Max,
            countdown_sec: 3,
        }
    }
}

struct AppConfig {
    snip_hotkey: HotkeyConfig,
    record_hotkey: HotkeyConfig,
    video: VideoConfig,
    output_dir: PathBuf,
}

struct PendingRecording {
    rect: RECT,
    remaining_sec: u32,
}

struct RecordingSession {
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    elapsed_ms: Arc<AtomicU64>,
    output_path: PathBuf,
    ffmpeg_ok: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

fn vk_name(vk: u32) -> String {
    match vk {
        0x91 => "Scroll Lock".to_string(),
        0x13 => "Pause".to_string(),
        0x2D => "Insert".to_string(),
        0x2E => "Delete".to_string(),
        0x24 => "Home".to_string(),
        0x23 => "End".to_string(),
        0x21 => "Page Up".to_string(),
        0x22 => "Page Down".to_string(),
        0x20 => "Space".to_string(),
        0x0D => "Enter".to_string(),
        0x09 => "Tab".to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x30..=0x39 | 0x41..=0x5A => ((vk as u8) as char).to_string(),
        _ => format!("VK_0x{:02X}", vk),
    }
}

fn is_modifier_vk(vk: u32) -> bool {
    matches!(
        vk,
        0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5
    )
}

impl HotkeyConfig {
    fn modifiers(self) -> HOT_KEY_MODIFIERS {
        let mut m = MOD_NOREPEAT;
        if self.ctrl {
            m |= MOD_CONTROL;
        }
        if self.alt {
            m |= MOD_ALT;
        }
        if self.shift {
            m |= MOD_SHIFT;
        }
        if self.win {
            m |= MOD_WIN;
        }
        m
    }

    fn format_human(self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push("Win".to_string());
        }
        parts.push(vk_name(self.vk));
        parts.join("+")
    }
}

fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Dark Unity Screen Recorder").join("config.cfg")
}

fn dark_unity_content_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Documents").join("DarkUnityContent")
}

fn screenshots_dir() -> PathBuf {
    dark_unity_content_dir().join("screenshots")
}

fn default_videos_dir() -> PathBuf {
    dark_unity_content_dir().join("video")
}

fn load_app_config() -> AppConfig {
    let path = config_path();
    let mut cfg = AppConfig {
        snip_hotkey: HotkeyConfig::default(),
        record_hotkey: HotkeyConfig::default_record(),
        video: VideoConfig::default(),
        output_dir: default_videos_dir(),
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return cfg;
    };
    for line in raw.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "ctrl" => cfg.snip_hotkey.ctrl = v == "1",
            "alt" => cfg.snip_hotkey.alt = v == "1",
            "shift" => cfg.snip_hotkey.shift = v == "1",
            "win" => cfg.snip_hotkey.win = v == "1",
            "vk" => {
                if let Ok(parsed) = v.parse::<u32>() {
                    if parsed > 0 && !is_modifier_vk(parsed) {
                        cfg.snip_hotkey.vk = parsed;
                    }
                }
            }
            "rec_ctrl" => cfg.record_hotkey.ctrl = v == "1",
            "rec_alt" => cfg.record_hotkey.alt = v == "1",
            "rec_shift" => cfg.record_hotkey.shift = v == "1",
            "rec_win" => cfg.record_hotkey.win = v == "1",
            "rec_vk" => {
                if let Ok(parsed) = v.parse::<u32>() {
                    if parsed > 0 && !is_modifier_vk(parsed) {
                        cfg.record_hotkey.vk = parsed;
                    }
                }
            }
            "fps" => {
                if let Ok(parsed) = v.parse::<u32>() {
                    if FPS_OPTIONS.contains(&parsed) {
                        cfg.video.fps = parsed;
                    }
                }
            }
            "bitrate_mbps" => {
                if let Ok(parsed) = v.parse::<u32>() {
                    if BITRATE_OPTIONS.contains(&parsed) {
                        cfg.video.bitrate_mbps = parsed;
                    }
                }
            }
            "quality" => cfg.video.quality = VideoQuality::from_cfg_str(v),
            "countdown_sec" => {
                if let Ok(parsed) = v.parse::<u32>() {
                    if COUNTDOWN_OPTIONS.contains(&parsed) {
                        cfg.video.countdown_sec = parsed;
                    }
                }
            }
            "output_dir" => {
                if !v.is_empty() {
                    cfg.output_dir = PathBuf::from(v);
                }
            }
            _ => {}
        }
    }
    cfg
}


const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP_RUN_NAME: &str = "DarkUnityScreenRecorder";

fn current_exe_quoted() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.display()))
}

fn is_autostart_enabled() -> bool {
    let Ok(out) = Command::new("reg")
        .args(["query", &format!("HKCU\\{}", RUN_KEY_PATH), "/v", APP_RUN_NAME])
        .output()
    else {
        return false;
    };
    out.status.success()
}

fn set_autostart_enabled(enable: bool) -> Result<()> {
    let key = format!("HKCU\\{}", RUN_KEY_PATH);
    if enable {
        let exe_cmd = current_exe_quoted().ok_or_else(|| anyhow!("Cannot resolve exe path"))?;
        let status = Command::new("reg")
            .args(["add", &key, "/v", APP_RUN_NAME, "/t", "REG_SZ", "/d", &exe_cmd, "/f"])
            .status()?;
        if !status.success() {
            return Err(anyhow!("reg add failed"));
        }
    } else {
        let _ = Command::new("reg")
            .args(["delete", &key, "/v", APP_RUN_NAME, "/f"])
            .status();
    }
    Ok(())
}

fn save_app_config(
    hk: HotkeyConfig,
    rec_hk: HotkeyConfig,
    video: VideoConfig,
    output_dir: &PathBuf,
) -> Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let body = format!(
        "ctrl={}\nalt={}\nshift={}\nwin={}\nvk={}\nrec_ctrl={}\nrec_alt={}\nrec_shift={}\nrec_win={}\nrec_vk={}\nfps={}\nbitrate_mbps={}\nquality={}\ncountdown_sec={}\noutput_dir={}\n",
        u8::from(hk.ctrl),
        u8::from(hk.alt),
        u8::from(hk.shift),
        u8::from(hk.win),
        hk.vk,
        u8::from(rec_hk.ctrl),
        u8::from(rec_hk.alt),
        u8::from(rec_hk.shift),
        u8::from(rec_hk.win),
        rec_hk.vk,
        video.fps,
        video.bitrate_mbps,
        video.quality.to_cfg_str(),
        video.countdown_sec,
        output_dir.display(),
    );
    fs::write(path, body)?;
    Ok(())
}

fn browse_for_folder(owner: HWND, initial: &PathBuf) -> Option<PathBuf> {
    unsafe {
        let title = to_wide_null("Выберите папку для сохранения видео");
        let mut display_name = [0u16; 260];
        let mut bi: BROWSEINFOW = zeroed();
        bi.hwndOwner = owner;
        bi.pszDisplayName = windows::core::PWSTR(display_name.as_mut_ptr());
        bi.lpszTitle = PCWSTR(title.as_ptr());
        bi.ulFlags = 0x00000040 | 0x00000010; // BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS

        let pidl = SHBrowseForFolderW(&mut bi);
        if pidl.is_null() {
            return None;
        }

        let mut path_buf = [0u16; 260];
        let ok = windows::Win32::UI::Shell::SHGetPathFromIDListW(pidl, &mut path_buf).as_bool();
        CoTaskMemFree(Some(pidl.cast()));
        if !ok {
            return None;
        }
        let len = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
        let s = String::from_utf16_lossy(&path_buf[..len]);
        if s.is_empty() {
            Some(initial.clone())
        } else {
            Some(PathBuf::from(s))
        }
    }
}

struct CapturedFrame {
    width: i32,
    height: i32,
    bgra: Vec<u8>,
}

struct AppState {
    tray_hwnd: HWND,
    overlay_hwnd: HWND,
    settings_hwnd: HWND,
    hud_hwnd: HWND,
    border_hwnd: HWND,
    countdown_hwnd: HWND,
    toast_hwnd: HWND,
    toast_text: String,
    pending_recording: Option<PendingRecording>,
    output_dir: PathBuf,
    draft_output_dir: PathBuf,
    virt_x: i32,
    virt_y: i32,
    virt_w: i32,
    virt_h: i32,
    frame: Option<CapturedFrame>,
    pending_new_sel: bool,
    dragging_sel: bool,
    drawing_ann: bool,
    start_pt: POINT,
    curr_pt: POINT,
    selection: Option<RECT>,
    recording_region: bool,
    recording: Option<RecordingSession>,
    tool: Tool,
    color_idx: usize,
    annotations: Vec<Annotation>,
    draft_ann: Option<Annotation>,
    typing_pos: Option<POINT>,
    typing_buf: String,
    buttons: Vec<UiButton>,
    tools_rect: Option<RECT>,
    actions_rect: Option<RECT>,
    active: AtomicBool,
    hotkey: HotkeyConfig,
    draft_hotkey: HotkeyConfig,
    record_hotkey: HotkeyConfig,
    draft_record_hotkey: HotkeyConfig,
    video_cfg: VideoConfig,
    capture_target: Option<CaptureTarget>,
    settings_font: windows::Win32::Graphics::Gdi::HFONT,
    settings_font_bold: windows::Win32::Graphics::Gdi::HFONT,
    settings_bg_brush: HBRUSH,
    settings_card_brush: HBRUSH,
    settings_input_brush: HBRUSH,
    custom_hotkey_registered: bool,
    record_hotkey_registered: bool,
    nid: NOTIFYICONDATAW,
}

static STATE_PTR: AtomicPtr<AppState> = AtomicPtr::new(null_mut());
static LAST_ERR: AtomicI32 = AtomicI32::new(0);

fn format_elapsed(ms: u64) -> String {
    let total_sec = ms / 1000;
    let h = total_sec / 3600;
    let m = (total_sec % 3600) / 60;
    let s = total_sec % 60;
    if h > 0 {
        format!("{:02}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

fn reveal_in_explorer(path: &PathBuf) {
    if path.exists() {
        let _ = Command::new("explorer.exe")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    } else if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
        let _ = Command::new("explorer.exe").arg(parent).spawn();
    }
}

fn pick_startup_toast() -> &'static str {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos() as usize;
    STARTUP_TOASTS[nanos % STARTUP_TOASTS.len()]
}

fn show_tray_toast(state: &mut AppState, text: &str, duration_ms: u32) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        if state.toast_hwnd == HWND::default() {
            let cls = w!("DarkUnityTrayToastWnd");
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(toast_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: cls,
                ..zeroed()
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                cls,
                w!("Dark Unity Toast"),
                WS_POPUP,
                0,
                0,
                220,
                46,
                state.tray_hwnd,
                HMENU::default(),
                hinstance,
                None,
            )
            .unwrap_or_default();
            let _ = SetLayeredWindowAttributes(hwnd, rgb(1, 2, 3), 245, LWA_ALPHA);
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            state.toast_hwnd = hwnd;
        }

        state.toast_text = text.to_string();

        let mut work_area = RECT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            windows::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA,
            0,
            Some((&mut work_area as *mut RECT).cast()),
            windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );

        let w = 220;
        let h = 46;
        let margin = 14;
        let x = if work_area.right > work_area.left {
            work_area.right - w - margin
        } else {
            state.virt_x + state.virt_w - w - margin
        };
        let y = if work_area.bottom > work_area.top {
            work_area.bottom - h - margin
        } else {
            state.virt_y + state.virt_h - h - margin
        };

        let _ = SetWindowPos(
            state.toast_hwnd,
            HWND_TOPMOST,
            x,
            y,
            w,
            h,
            windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
        );
        let _ = SetTimer(state.tray_hwnd, TOAST_TIMER_ID, duration_ms, None);
        let _ = ShowWindow(state.toast_hwnd, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNA);
        let _ = InvalidateRect(state.toast_hwnd, None, true);
    }
}

fn hide_tray_toast(state: &mut AppState) {
    unsafe {
        let _ = KillTimer(state.tray_hwnd, TOAST_TIMER_ID);
        if state.toast_hwnd != HWND::default() {
            let _ = ShowWindow(state.toast_hwnd, SW_HIDE);
        }
    }
}

unsafe extern "system" fn toast_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = STATE_PTR.load(Ordering::SeqCst);
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            let w = (r.right - r.left).max(1);
            let h = (r.bottom - r.top).max(1);

            let bg = CreateSolidBrush(rgb(24, 26, 30));
            let rc = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            FillRect(hdc, &rc, bg);
            let _ = DeleteObject(bg);

            let border = CreatePen(PS_SOLID, 1, rgb(82, 88, 102));
            let old_p = SelectObject(hdc, border);
            let old_b = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
            let _ = Rectangle(hdc, 0, 0, w, h);
            SelectObject(hdc, old_b);
            SelectObject(hdc, old_p);
            let _ = DeleteObject(border);

            let dot_br = CreateSolidBrush(rgb(34, 197, 94));
            let dot_p = CreatePen(PS_SOLID, 1, rgb(34, 197, 94));
            let old_db = SelectObject(hdc, dot_br);
            let old_dp = SelectObject(hdc, dot_p);
            let _ = Ellipse(hdc, 14, h / 2 - 5, 24, h / 2 + 5);
            SelectObject(hdc, old_db);
            SelectObject(hdc, old_dp);
            let _ = DeleteObject(dot_br);
            let _ = DeleteObject(dot_p);

            let text = if !state_ptr.is_null() {
                (*state_ptr).toast_text.clone()
            } else {
                "Я тут".to_string()
            };
            let font = CreateFontW(
                -18,
                0,
                0,
                0,
                600,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                0,
                0,
                0,
                w!("Segoe UI"),
            );
            let old_f = SelectObject(hdc, font);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, rgb(243, 244, 246));
            let mut wide: Vec<u16> = text.encode_utf16().collect();
            let mut tr = RECT {
                left: 34,
                top: 0,
                right: w - 12,
                bottom: h,
            };
            let _ = DrawTextW(hdc, &mut wide, &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            SelectObject(hdc, old_f);
            let _ = DeleteObject(font);

            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn update_tray_tooltip(state: &mut AppState) {
    let tip = if state.recording_region {
        format!(
            "Dark Unity Screen Recorder — запись ({}), снимок ({})",
            state.record_hotkey.format_human(),
            state.hotkey.format_human()
        )
    } else {
        format!(
            "Dark Unity Screen Recorder — снимок: {} | запись: {}",
            state.hotkey.format_human(),
            state.record_hotkey.format_human()
        )
    };
    state.nid.szTip = [0; 128];
    for (i, ch) in tip.encode_utf16().take(127).enumerate() {
        state.nid.szTip[i] = ch;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &state.nid);
    }
}

fn read_current_modifiers() -> (bool, bool, bool, bool) {
    unsafe {
        let down = |vk: i32| (GetKeyState(vk) as u16 & 0x8000) != 0;
        let ctrl = down(VK_CONTROL.0 as i32) || down(0xA2) || down(0xA3);
        let alt = down(VK_MENU.0 as i32) || down(0xA4) || down(0xA5);
        let shift = down(VK_SHIFT.0 as i32) || down(0xA0) || down(0xA1);
        let win = down(0x5B) || down(0x5C);
        (ctrl, alt, shift, win)
    }
}

fn apply_hotkeys(
    state: &mut AppState,
    snip_cfg: HotkeyConfig,
    rec_cfg: HotkeyConfig,
) -> Result<()> {
    let old_snip = state.hotkey;
    let old_rec = state.record_hotkey;

    unsafe {
        if state.custom_hotkey_registered {
            let _ = UnregisterHotKey(state.tray_hwnd, HOTKEY_CUSTOM_SNIP);
            state.custom_hotkey_registered = false;
        }
        if state.record_hotkey_registered {
            let _ = UnregisterHotKey(state.tray_hwnd, HOTKEY_RECORD);
            state.record_hotkey_registered = false;
        }

        let res_snip = RegisterHotKey(
            state.tray_hwnd,
            HOTKEY_CUSTOM_SNIP,
            snip_cfg.modifiers(),
            snip_cfg.vk,
        );
        if let Err(e) = res_snip {
            let _ = RegisterHotKey(
                state.tray_hwnd,
                HOTKEY_CUSTOM_SNIP,
                old_snip.modifiers(),
                old_snip.vk,
            );
            state.custom_hotkey_registered = true;
            let _ = RegisterHotKey(
                state.tray_hwnd,
                HOTKEY_RECORD,
                old_rec.modifiers(),
                old_rec.vk,
            );
            state.record_hotkey_registered = true;
            return Err(e.into());
        }
        state.custom_hotkey_registered = true;

        let res_rec = RegisterHotKey(
            state.tray_hwnd,
            HOTKEY_RECORD,
            rec_cfg.modifiers(),
            rec_cfg.vk,
        );
        if let Err(e) = res_rec {
            let _ = UnregisterHotKey(state.tray_hwnd, HOTKEY_CUSTOM_SNIP);
            state.custom_hotkey_registered = false;
            let _ = RegisterHotKey(
                state.tray_hwnd,
                HOTKEY_CUSTOM_SNIP,
                old_snip.modifiers(),
                old_snip.vk,
            );
            state.custom_hotkey_registered = true;
            let _ = RegisterHotKey(
                state.tray_hwnd,
                HOTKEY_RECORD,
                old_rec.modifiers(),
                old_rec.vk,
            );
            state.record_hotkey_registered = true;
            return Err(e.into());
        }
        state.record_hotkey_registered = true;

        state.hotkey = snip_cfg;
        state.record_hotkey = rec_cfg;
        update_tray_tooltip(state);
    }
    Ok(())
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn normalize_rect(a: POINT, b: POINT) -> RECT {
    RECT {
        left: a.x.min(b.x),
        top: a.y.min(b.y),
        right: a.x.max(b.x),
        bottom: a.y.max(b.y),
    }
}

fn point_in_rect(pt: POINT, r: RECT) -> bool {
    pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom
}

fn capture_virtual_screen(x: i32, y: i32, w: i32, h: i32) -> Result<CapturedFrame> {
    unsafe {
        let screen_dc = GetDC(HWND(null_mut()));
        if screen_dc.is_invalid() {
            return Err(anyhow!("GetDC failed"));
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmp = CreateCompatibleBitmap(screen_dc, w, h);
        let old_bmp = SelectObject(mem_dc, bmp);

        let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, SRCCOPY).is_ok();

        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
        let lines = GetDIBits(
            mem_dc,
            bmp,
            0,
            h as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND(null_mut()), screen_dc);

        if !ok || lines == 0 {
            return Err(anyhow!("Screen capture failed"));
        }
        Ok(CapturedFrame {
            width: w,
            height: h,
            bgra,
        })
    }
}

fn draw_arrow_gdi(hdc: HDC, a: POINT, b: POINT, color: COLORREF, width: i32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width, color);
        let brush = CreateSolidBrush(color);
        let old_pen = SelectObject(hdc, pen);
        let old_br = SelectObject(hdc, brush);
        let _ = MoveToEx(hdc, a.x, a.y, None);
        let _ = LineTo(hdc, b.x, b.y);

        let dx = (b.x - a.x) as f64;
        let dy = (b.y - a.y) as f64;
        let len = (dx * dx + dy * dy).sqrt();
        if len > 1.0 {
            let angle = dy.atan2(dx);
            let head = 13.0_f64;
            let spread = 0.45_f64;
            let pts = [
                b,
                POINT {
                    x: (b.x as f64 - head * (angle - spread).cos()).round() as i32,
                    y: (b.y as f64 - head * (angle - spread).sin()).round() as i32,
                },
                POINT {
                    x: (b.x as f64 - head * (angle + spread).cos()).round() as i32,
                    y: (b.y as f64 - head * (angle + spread).sin()).round() as i32,
                },
            ];
            let _ = Polygon(hdc, &pts);
        }
        SelectObject(hdc, old_br);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(brush);
        let _ = DeleteObject(pen);
    }
}

fn draw_annotations_gdi(hdc: HDC, annotations: &[Annotation], draft: Option<&Annotation>) {
    unsafe {
        let font = CreateFontW(
            -20,
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            0,
            0,
            0,
            w!("Segoe UI"),
        );
        let old_font = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT);

        let draw_one = |ann: &Annotation| match ann {
            Annotation::Stroke {
                points,
                color,
                width,
                marker,
            } => {
                if points.len() < 2 {
                    return;
                }
                if *marker {
                    let mut min_x = points[0].x;
                    let mut max_x = points[0].x;
                    let mut min_y = points[0].y;
                    let mut max_y = points[0].y;
                    for p in points {
                        min_x = min_x.min(p.x);
                        max_x = max_x.max(p.x);
                        min_y = min_y.min(p.y);
                        max_y = max_y.max(p.y);
                    }
                    let pad = *width * 2 + 8;
                    let bx = min_x - pad;
                    let by = min_y - pad;
                    let bw = (max_x - min_x + pad * 2).max(16);
                    let bh = (max_y - min_y + pad * 2).max(16);

                    let tmp_dc = CreateCompatibleDC(hdc);
                    let tmp_bmp = CreateCompatibleBitmap(hdc, bw, bh);
                    let old_tmp = SelectObject(tmp_dc, tmp_bmp);

                    let bg_brush = CreateSolidBrush(rgb(0, 0, 0));
                    let r = RECT {
                        left: 0,
                        top: 0,
                        right: bw,
                        bottom: bh,
                    };
                    FillRect(tmp_dc, &r, bg_brush);

                    let pen = CreatePen(PS_SOLID, *width, *color);
                    let old_pen = SelectObject(tmp_dc, pen);
                    let _ = MoveToEx(tmp_dc, points[0].x - bx, points[0].y - by, None);
                    for p in &points[1..] {
                        let _ = LineTo(tmp_dc, p.x - bx, p.y - by);
                    }
                    SelectObject(tmp_dc, old_pen);
                    let _ = DeleteObject(pen);

                    let blend = BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: 115,
                        AlphaFormat: 0,
                    };
                    let _ = AlphaBlend(hdc, bx, by, bw, bh, tmp_dc, 0, 0, bw, bh, blend);

                    SelectObject(tmp_dc, old_tmp);
                    let _ = DeleteObject(bg_brush);
                    let _ = DeleteObject(tmp_bmp);
                    let _ = DeleteDC(tmp_dc);
                } else {
                    let pen = CreatePen(PS_SOLID, *width, *color);
                    let old_pen = SelectObject(hdc, pen);
                    let _ = MoveToEx(hdc, points[0].x, points[0].y, None);
                    for p in &points[1..] {
                        let _ = LineTo(hdc, p.x, p.y);
                    }
                    SelectObject(hdc, old_pen);
                    let _ = DeleteObject(pen);
                }
            }
            Annotation::Line { a, b, color, width } => {
                let pen = CreatePen(PS_SOLID, *width, *color);
                let old_pen = SelectObject(hdc, pen);
                let _ = MoveToEx(hdc, a.x, a.y, None);
                let _ = LineTo(hdc, b.x, b.y);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(pen);
            }
            Annotation::Arrow { a, b, color, width } => {
                draw_arrow_gdi(hdc, *a, *b, *color, *width);
            }
            Annotation::Rect { rect, color, width } => {
                let pen = CreatePen(PS_SOLID, *width, *color);
                let old_pen = SelectObject(hdc, pen);
                let old_br = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
                let _ = Rectangle(hdc, rect.left, rect.top, rect.right, rect.bottom);
                SelectObject(hdc, old_br);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(pen);
            }
            Annotation::Ellipse { rect, color, width } => {
                let pen = CreatePen(PS_SOLID, *width, *color);
                let old_pen = SelectObject(hdc, pen);
                let old_br = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
                let _ = Ellipse(hdc, rect.left, rect.top, rect.right, rect.bottom);
                SelectObject(hdc, old_br);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(pen);
            }
            Annotation::Text { pos, text, color } => {
                if text.is_empty() {
                    return;
                }
                SetTextColor(hdc, *color);
                let mut wide: Vec<u16> = text.encode_utf16().collect();
                let mut r = RECT {
                    left: pos.x,
                    top: pos.y,
                    right: pos.x + 1200,
                    bottom: pos.y + 120,
                };
                let _ = DrawTextW(hdc, &mut wide, &mut r, DT_LEFT | DT_NOCLIP);
            }
        };

        for ann in annotations {
            draw_one(ann);
        }
        if let Some(d) = draft {
            draw_one(d);
        }

        SelectObject(hdc, old_font);
        let _ = DeleteObject(font);
    }
}

fn render_composite_bgra(state: &AppState, sel: RECT) -> Result<(i32, i32, Vec<u8>)> {
    let frame = state.frame.as_ref().ok_or_else(|| anyhow!("No frame"))?;
    let x0 = sel.left.clamp(0, frame.width);
    let y0 = sel.top.clamp(0, frame.height);
    let x1 = sel.right.clamp(0, frame.width);
    let y1 = sel.bottom.clamp(0, frame.height);
    let w = (x1 - x0).max(0);
    let h = (y1 - y0).max(0);
    if w == 0 || h == 0 {
        return Err(anyhow!("Empty selection"));
    }

    unsafe {
        let screen_dc = GetDC(HWND(null_mut()));
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmp = CreateCompatibleBitmap(screen_dc, w, h);
        let old_bmp = SelectObject(mem_dc, bmp);

        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = frame.width;
        bmi.bmiHeader.biHeight = -frame.height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        StretchDIBits(
            mem_dc,
            0,
            0,
            w,
            h,
            x0,
            y0,
            w,
            h,
            Some(frame.bgra.as_ptr().cast()),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );

        let shifted: Vec<Annotation> = state
            .annotations
            .iter()
            .map(|ann| match ann {
                Annotation::Stroke {
                    points,
                    color,
                    width,
                    marker,
                } => Annotation::Stroke {
                    points: points
                        .iter()
                        .map(|p| POINT {
                            x: p.x - x0,
                            y: p.y - y0,
                        })
                        .collect(),
                    color: *color,
                    width: *width,
                    marker: *marker,
                },
                Annotation::Line { a, b, color, width } => Annotation::Line {
                    a: POINT {
                        x: a.x - x0,
                        y: a.y - y0,
                    },
                    b: POINT {
                        x: b.x - x0,
                        y: b.y - y0,
                    },
                    color: *color,
                    width: *width,
                },
                Annotation::Arrow { a, b, color, width } => Annotation::Arrow {
                    a: POINT {
                        x: a.x - x0,
                        y: a.y - y0,
                    },
                    b: POINT {
                        x: b.x - x0,
                        y: b.y - y0,
                    },
                    color: *color,
                    width: *width,
                },
                Annotation::Rect { rect, color, width } => Annotation::Rect {
                    rect: RECT {
                        left: rect.left - x0,
                        top: rect.top - y0,
                        right: rect.right - x0,
                        bottom: rect.bottom - y0,
                    },
                    color: *color,
                    width: *width,
                },
                Annotation::Ellipse { rect, color, width } => Annotation::Ellipse {
                    rect: RECT {
                        left: rect.left - x0,
                        top: rect.top - y0,
                        right: rect.right - x0,
                        bottom: rect.bottom - y0,
                    },
                    color: *color,
                    width: *width,
                },
                Annotation::Text { pos, text, color } => Annotation::Text {
                    pos: POINT {
                        x: pos.x - x0,
                        y: pos.y - y0,
                    },
                    text: text.clone(),
                    color: *color,
                },
            })
            .collect();

        draw_annotations_gdi(mem_dc, &shifted, None);

        let mut out_bmi: BITMAPINFO = zeroed();
        out_bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        out_bmi.bmiHeader.biWidth = w;
        out_bmi.bmiHeader.biHeight = -h;
        out_bmi.bmiHeader.biPlanes = 1;
        out_bmi.bmiHeader.biBitCount = 32;
        out_bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
        let lines = GetDIBits(
            mem_dc,
            bmp,
            0,
            h as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut out_bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND(null_mut()), screen_dc);

        if lines == 0 {
            return Err(anyhow!("GetDIBits composite failed"));
        }
        Ok((w, h, bgra))
    }
}

fn copy_composite_to_clipboard(state: &AppState, sel: RECT) -> Result<()> {
    let (w, h, bgra) = render_composite_bgra(state, sel)?;
    let stride = (w as usize) * 4;
    let pixels_bytes = stride * (h as usize);
    let header_size = size_of::<BITMAPINFOHEADER>();
    let total_size = header_size + pixels_bytes;

    unsafe {
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, total_size)?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return Err(anyhow!("GlobalLock failed"));
        }

        let mut bih: BITMAPINFOHEADER = zeroed();
        bih.biSize = header_size as u32;
        bih.biWidth = w;
        bih.biHeight = -h;
        bih.biPlanes = 1;
        bih.biBitCount = 32;
        bih.biCompression = BI_RGB.0;

        copy_nonoverlapping(
            (&bih as *const BITMAPINFOHEADER).cast::<u8>(),
            ptr.cast(),
            header_size,
        );
        copy_nonoverlapping(bgra.as_ptr(), (ptr as *mut u8).add(header_size), pixels_bytes);
        let _ = GlobalUnlock(hmem);

        OpenClipboard(HWND(null_mut()))?;
        EmptyClipboard()?;
        let res = SetClipboardData(CF_DIB_ID, HANDLE(hmem.0));
        let _ = CloseClipboard();

        if res.is_err() {
            let _ = CloseHandle(HANDLE(hmem.0));
            return Err(anyhow!("SetClipboardData failed"));
        }
    }
    Ok(())
}

fn save_composite_png(state: &AppState, sel: RECT) -> Result<PathBuf> {
    let (w, h, bgra) = render_composite_bgra(state, sel)?;
    let dir = screenshots_dir();
    fs::create_dir_all(&dir)?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let path = dir.join(format!("snip_{}.png", ts));

    let file = File::create(&path)?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Best);

    let mut rgba = vec![0u8; bgra.len()];
    for i in (0..bgra.len()).step_by(4) {
        rgba[i] = bgra[i + 2];
        rgba[i + 1] = bgra[i + 1];
        rgba[i + 2] = bgra[i];
        rgba[i + 3] = 255;
    }

    let mut png_writer = encoder.write_header()?;
    png_writer.write_image_data(&rgba)?;
    Ok(path)
}

fn begin_snip(state: &mut AppState) {
    let frame = match capture_virtual_screen(state.virt_x, state.virt_y, state.virt_w, state.virt_h)
    {
        Ok(f) => f,
        Err(_) => return,
    };
    state.frame = Some(frame);
    state.pending_new_sel = false;
    state.dragging_sel = false;
    state.drawing_ann = false;
    state.selection = None;
    state.tool = Tool::None;
    state.annotations.clear();
    state.draft_ann = None;
    state.typing_pos = None;
    state.typing_buf.clear();
    state.buttons.clear();
    state.tools_rect = None;
    state.actions_rect = None;
    state.active.store(true, Ordering::SeqCst);

    unsafe {
        let _ = SetWindowPos(
            state.overlay_hwnd,
            HWND_TOPMOST,
            state.virt_x,
            state.virt_y,
            state.virt_w,
            state.virt_h,
            SET_WINDOW_POS_FLAGS(0),
        );
        let _ = ShowWindow(state.overlay_hwnd, SW_SHOW);
        let _ = SetForegroundWindow(state.overlay_hwnd);
    }
}

fn end_snip(state: &mut AppState) {
    state.pending_new_sel = false;
    state.dragging_sel = false;
    state.drawing_ann = false;
    state.selection = None;
    state.frame = None;
    state.annotations.clear();
    state.draft_ann = None;
    state.typing_pos = None;
    state.typing_buf.clear();
    state.buttons.clear();
    state.tools_rect = None;
    state.actions_rect = None;
    state.active.store(false, Ordering::SeqCst);
    unsafe {
        let _ = ShowWindow(state.overlay_hwnd, SW_HIDE);
    }
}

fn commit_typing(state: &mut AppState) {
    if let Some(pos) = state.typing_pos.take() {
        let txt = std::mem::take(&mut state.typing_buf);
        if !txt.trim().is_empty() {
            state.annotations.push(Annotation::Text {
                pos,
                text: txt,
                color: PALETTE[state.color_idx],
            });
        }
    }
}

fn clamp_box_to_screen(
    mut x: i32,
    mut y: i32,
    w: i32,
    h: i32,
    screen_w: i32,
    screen_h: i32,
) -> (i32, i32) {
    let pad = 4;
    if x + w > screen_w - pad {
        x = screen_w - pad - w;
    }
    if x < pad {
        x = pad;
    }
    if y + h > screen_h - pad {
        y = screen_h - pad - h;
    }
    if y < pad {
        y = pad;
    }
    (x, y)
}

fn build_lightshot_bars(sel: RECT, frame_w: i32, frame_h: i32) -> (Vec<UiButton>, RECT, RECT) {
    let mut btns = Vec::new();
    let btn_sz = 26;
    let gap = 3;
    let pad = 4;

    let tools = [
        Tool::Pen,
        Tool::Marker,
        Tool::Line,
        Tool::Arrow,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Text,
    ];
    let colors_w = (PALETTE.len() as i32) * 15 + 6;
    let tools_w = pad * 2 + (tools.len() as i32) * (btn_sz + gap) + colors_w + (btn_sz + gap);
    let bar_h = pad * 2 + btn_sz;

    let actions_count = 4;
    let actions_w = pad * 2 + actions_count * btn_sz + (actions_count - 1) * gap;

    let tx = sel.right - tools_w;
    let mut ty = sel.bottom + 6;
    if ty + bar_h + 6 > frame_h {
        ty = sel.top - bar_h - 6;
    }
    if ty < 4 {
        ty = (sel.bottom - bar_h - 6).max(4);
    }
    let (tx, ty) = clamp_box_to_screen(tx, ty, tools_w, bar_h, frame_w, frame_h);

    let mut x = tx + pad;
    let y = ty + pad;
    for t in tools {
        btns.push(UiButton {
            rect: RECT {
                left: x,
                top: y,
                right: x + btn_sz,
                bottom: y + btn_sz,
            },
            kind: UiButtonKind::Tool(t),
        });
        x += btn_sz + gap;
    }

    x += 3;
    for (idx, _) in PALETTE.iter().enumerate() {
        btns.push(UiButton {
            rect: RECT {
                left: x,
                top: y + 6,
                right: x + 12,
                bottom: y + btn_sz - 6,
            },
            kind: UiButtonKind::Color(idx),
        });
        x += 15;
    }

    x += 3;
    btns.push(UiButton {
        rect: RECT {
            left: x,
            top: y,
            right: x + btn_sz,
            bottom: y + btn_sz,
        },
        kind: UiButtonKind::Undo,
    });

    let mut ax = tx + tools_w - actions_w;
    let mut ay = ty + bar_h + 4;
    if ay + bar_h + 4 > frame_h {
        ay = ty - bar_h - 4;
    }
    if ay < 4 {
        ax = tx - actions_w - 6;
        ay = ty;
    }
    let (ax, ay) = clamp_box_to_screen(ax, ay, actions_w, bar_h, frame_w, frame_h);

    let mut x = ax + pad;
    let y = ay + pad;
    for kind in [
        UiButtonKind::RecordRegion,
        UiButtonKind::SavePng,
        UiButtonKind::CopyClipboard,
        UiButtonKind::Close,
    ] {
        btns.push(UiButton {
            rect: RECT {
                left: x,
                top: y,
                right: x + btn_sz,
                bottom: y + btn_sz,
            },
            kind,
        });
        x += btn_sz + gap;
    }

    let tools_rect = RECT {
        left: tx,
        top: ty,
        right: tx + tools_w,
        bottom: ty + bar_h,
    };
    let actions_rect = RECT {
        left: ax,
        top: ay,
        right: ax + actions_w,
        bottom: ay + bar_h,
    };
    (btns, tools_rect, actions_rect)
}

fn draw_lightshot_icon(hdc: HDC, r: RECT, kind: UiButtonKind, active: bool, recording: bool) {
    unsafe {
        let fg = if active {
            rgb(255, 255, 255)
        } else {
            rgb(218, 222, 228)
        };
        let pen = CreatePen(PS_SOLID, 2, fg);
        let old_pen = SelectObject(hdc, pen);
        let old_br = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));

        let cx = (r.left + r.right) / 2;
        let cy = (r.top + r.bottom) / 2;

        match kind {
            UiButtonKind::Tool(Tool::Pen) => {
                let _ = MoveToEx(hdc, r.left + 6, r.bottom - 6, None);
                let _ = LineTo(hdc, r.right - 7, r.top + 6);
                let p_tip = CreatePen(PS_SOLID, 2, rgb(125, 211, 252));
                let old_t = SelectObject(hdc, p_tip);
                let _ = MoveToEx(hdc, r.left + 5, r.bottom - 5, None);
                let _ = LineTo(hdc, r.left + 8, r.bottom - 8);
                SelectObject(hdc, old_t);
                let _ = DeleteObject(p_tip);
            }
            UiButtonKind::Tool(Tool::Marker) => {
                let p_m = CreatePen(PS_SOLID, 5, rgb(250, 204, 21));
                let old_m = SelectObject(hdc, p_m);
                let _ = MoveToEx(hdc, r.left + 6, r.bottom - 7, None);
                let _ = LineTo(hdc, r.right - 6, r.top + 7);
                SelectObject(hdc, old_m);
                let _ = DeleteObject(p_m);
            }
            UiButtonKind::Tool(Tool::Line) => {
                let _ = MoveToEx(hdc, r.left + 6, r.bottom - 6, None);
                let _ = LineTo(hdc, r.right - 6, r.top + 6);
            }
            UiButtonKind::Tool(Tool::Arrow) => {
                draw_arrow_gdi(
                    hdc,
                    POINT {
                        x: r.left + 6,
                        y: r.bottom - 6,
                    },
                    POINT {
                        x: r.right - 6,
                        y: r.top + 6,
                    },
                    fg,
                    2,
                );
            }
            UiButtonKind::Tool(Tool::Rect) => {
                let _ = Rectangle(hdc, r.left + 6, r.top + 7, r.right - 6, r.bottom - 7);
            }
            UiButtonKind::Tool(Tool::Ellipse) => {
                let _ = Ellipse(hdc, r.left + 6, r.top + 6, r.right - 6, r.bottom - 6);
            }
            UiButtonKind::Tool(Tool::Text) => {
                let _ = MoveToEx(hdc, r.left + 6, r.top + 6, None);
                let _ = LineTo(hdc, r.right - 6, r.top + 6);
                let _ = MoveToEx(hdc, cx, r.top + 6, None);
                let _ = LineTo(hdc, cx, r.bottom - 6);
            }
            UiButtonKind::Undo => {
                let _ = MoveToEx(hdc, r.right - 7, cy - 3, None);
                let _ = LineTo(hdc, r.left + 6, cy - 3);
                let _ = MoveToEx(hdc, r.left + 6, cy - 3, None);
                let _ = LineTo(hdc, r.left + 10, cy - 7);
                let _ = MoveToEx(hdc, r.left + 6, cy - 3, None);
                let _ = LineTo(hdc, r.left + 10, cy + 1);
                let _ = LineTo(hdc, r.right - 8, cy + 6);
            }
            UiButtonKind::RecordRegion => {
                if recording {
                    let br_stop = CreateSolidBrush(rgb(255, 255, 255));
                    let p_stop = CreatePen(PS_SOLID, 1, rgb(255, 255, 255));
                    SelectObject(hdc, br_stop);
                    SelectObject(hdc, p_stop);
                    let _ = Rectangle(hdc, cx - 5, cy - 5, cx + 5, cy + 5);
                    let _ = DeleteObject(br_stop);
                    let _ = DeleteObject(p_stop);
                } else {
                    let br_rec = CreateSolidBrush(rgb(239, 68, 68));
                    let p_rec = CreatePen(PS_SOLID, 1, rgb(239, 68, 68));
                    SelectObject(hdc, br_rec);
                    SelectObject(hdc, p_rec);
                    let _ = Ellipse(hdc, cx - 6, cy - 6, cx + 6, cy + 6);
                    let _ = DeleteObject(br_rec);
                    let _ = DeleteObject(p_rec);
                }
            }
            UiButtonKind::SavePng => {
                let p = CreatePen(PS_SOLID, 2, rgb(125, 211, 252));
                let old_p = SelectObject(hdc, p);
                let _ = Rectangle(hdc, r.left + 6, r.top + 6, r.right - 6, r.bottom - 6);
                let _ = Rectangle(hdc, r.left + 10, r.top + 6, r.right - 10, r.top + 12);
                SelectObject(hdc, old_p);
                let _ = DeleteObject(p);
            }
            UiButtonKind::CopyClipboard => {
                let p = CreatePen(PS_SOLID, 2, rgb(134, 239, 172));
                let old_p = SelectObject(hdc, p);
                let _ = Rectangle(hdc, r.left + 6, r.top + 9, r.right - 9, r.bottom - 6);
                let _ = Rectangle(hdc, r.left + 9, r.top + 6, r.right - 6, r.bottom - 9);
                SelectObject(hdc, old_p);
                let _ = DeleteObject(p);
            }
            UiButtonKind::Close => {
                let p = CreatePen(PS_SOLID, 2, rgb(248, 113, 113));
                let old_p = SelectObject(hdc, p);
                let _ = MoveToEx(hdc, r.left + 7, r.top + 7, None);
                let _ = LineTo(hdc, r.right - 7, r.bottom - 7);
                let _ = MoveToEx(hdc, r.right - 7, r.top + 7, None);
                let _ = LineTo(hdc, r.left + 7, r.bottom - 7);
                SelectObject(hdc, old_p);
                let _ = DeleteObject(p);
            }
            _ => {}
        }

        SelectObject(hdc, old_br);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(pen);
    }
}

fn draw_bars_gdi(hdc: HDC, state: &AppState) {
    unsafe {
        let panel_bg = CreateSolidBrush(rgb(28, 30, 34));
        let active_bg = CreateSolidBrush(rgb(0, 122, 204));
        let rec_bg = CreateSolidBrush(rgb(185, 28, 28));
        let border_pen = CreatePen(PS_SOLID, 1, rgb(75, 80, 90));
        let white_pen = CreatePen(PS_SOLID, 2, rgb(255, 255, 255));

        let old_pen = SelectObject(hdc, border_pen);
        let old_br = SelectObject(hdc, panel_bg);

        if let Some(tr) = state.tools_rect {
            let _ = Rectangle(hdc, tr.left, tr.top, tr.right, tr.bottom);
        }
        if let Some(ar) = state.actions_rect {
            let _ = Rectangle(hdc, ar.left, ar.top, ar.right, ar.bottom);
        }

        for b in &state.buttons {
            match b.kind {
                UiButtonKind::Color(idx) => {
                    let c_br = CreateSolidBrush(PALETTE[idx]);
                    SelectObject(
                        hdc,
                        if idx == state.color_idx {
                            white_pen
                        } else {
                            border_pen
                        },
                    );
                    SelectObject(hdc, c_br);
                    let _ = Rectangle(hdc, b.rect.left, b.rect.top, b.rect.right, b.rect.bottom);
                    SelectObject(hdc, panel_bg);
                    let _ = DeleteObject(c_br);
                }
                UiButtonKind::RecordRegion => {
                    let active = state.recording_region;
                    SelectObject(hdc, if active { rec_bg } else { panel_bg });
                    SelectObject(hdc, border_pen);
                    let _ = Rectangle(hdc, b.rect.left, b.rect.top, b.rect.right, b.rect.bottom);
                    draw_lightshot_icon(hdc, b.rect, b.kind, active, active);
                }
                kind => {
                    let active = matches!(kind, UiButtonKind::Tool(t) if state.tool == t);
                    SelectObject(hdc, if active { active_bg } else { panel_bg });
                    SelectObject(hdc, border_pen);
                    let _ = Rectangle(hdc, b.rect.left, b.rect.top, b.rect.right, b.rect.bottom);
                    draw_lightshot_icon(hdc, b.rect, kind, active, false);
                }
            }
        }

        SelectObject(hdc, old_br);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(white_pen);
        let _ = DeleteObject(border_pen);
        let _ = DeleteObject(rec_bg);
        let _ = DeleteObject(active_bg);
        let _ = DeleteObject(panel_bg);
    }
}

fn paint_overlay(hwnd: HWND, state: &mut AppState) {
    unsafe {
        let mut ps = zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);

        let Some(frame) = state.frame.as_ref() else {
            let _ = EndPaint(hwnd, &ps);
            return;
        };

        let mem_dc = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, frame.width, frame.height);
        let old_bmp = SelectObject(mem_dc, bmp);

        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = frame.width;
        bmi.bmiHeader.biHeight = -frame.height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        StretchDIBits(
            mem_dc,
            0,
            0,
            frame.width,
            frame.height,
            0,
            0,
            frame.width,
            frame.height,
            Some(frame.bgra.as_ptr().cast()),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );

        let sel_opt = if state.dragging_sel {
            Some(normalize_rect(state.start_pt, state.curr_pt))
        } else {
            state.selection
        };

        let dark_brush: HBRUSH = CreateSolidBrush(rgb(0, 0, 0));
        let dim_dc = CreateCompatibleDC(hdc);
        let dim_bmp = CreateCompatibleBitmap(hdc, frame.width, frame.height);
        let old_dim = SelectObject(dim_dc, dim_bmp);

        let full_rect = RECT {
            left: 0,
            top: 0,
            right: frame.width,
            bottom: frame.height,
        };
        FillRect(dim_dc, &full_rect, dark_brush);

        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 110,
            AlphaFormat: 0,
        };

        if let Some(sel) = sel_opt {
            let x0 = sel.left.clamp(0, frame.width);
            let y0 = sel.top.clamp(0, frame.height);
            let x1 = sel.right.clamp(0, frame.width);
            let y1 = sel.bottom.clamp(0, frame.height);

            let _ = ExcludeClipRect(dim_dc, x0, y0, x1, y1);
            let _ = AlphaBlend(
                mem_dc,
                0,
                0,
                frame.width,
                frame.height,
                dim_dc,
                0,
                0,
                frame.width,
                frame.height,
                blend,
            );
            let _ = SelectClipRgn(dim_dc, HRGN(null_mut()));

            let w = x1 - x0;
            let h = y1 - y0;
            if w > 0 && h > 0 {
                let _ = IntersectClipRect(mem_dc, x0, y0, x1, y1);
                draw_annotations_gdi(mem_dc, &state.annotations, state.draft_ann.as_ref());

                if let Some(pos) = state.typing_pos {
                    let preview = format!("{}|", state.typing_buf);
                    let mut wide: Vec<u16> = preview.encode_utf16().collect();
                    SetTextColor(mem_dc, PALETTE[state.color_idx]);
                    SetBkMode(mem_dc, TRANSPARENT);
                    let mut r = RECT {
                        left: pos.x,
                        top: pos.y,
                        right: pos.x + 1200,
                        bottom: pos.y + 120,
                    };
                    let _ = DrawTextW(mem_dc, &mut wide, &mut r, DT_LEFT | DT_NOCLIP);
                }
                let _ = SelectClipRgn(mem_dc, HRGN(null_mut()));

                let pen = CreatePen(PS_DASH, 1, rgb(255, 255, 255));
                let old_pen = SelectObject(mem_dc, pen);
                let old_brush = SelectObject(mem_dc, GetStockObject(HOLLOW_BRUSH));
                let _ = Rectangle(mem_dc, x0, y0, x1, y1);

                let dim_text = if state.recording_region {
                    format!("REC {}x{}", w, h)
                } else {
                    format!("{}x{}", w, h)
                };
                let bg_pill = CreateSolidBrush(if state.recording_region {
                    rgb(127, 29, 29)
                } else {
                    rgb(24, 26, 30)
                });
                let pill_rect = RECT {
                    left: x0,
                    top: (y0 - 20).max(2),
                    right: x0 + 104,
                    bottom: (y0 - 2).max(20),
                };
                FillRect(mem_dc, &pill_rect, bg_pill);
                let mut wide: Vec<u16> = dim_text.encode_utf16().collect();
                let mut label_rect = RECT {
                    left: pill_rect.left + 5,
                    top: pill_rect.top + 2,
                    right: pill_rect.right,
                    bottom: pill_rect.bottom,
                };
                SetBkMode(mem_dc, TRANSPARENT);
                SetTextColor(mem_dc, rgb(235, 238, 242));
                let _ = DrawTextW(mem_dc, &mut wide, &mut label_rect, DT_LEFT | DT_NOCLIP);

                SelectObject(mem_dc, old_brush);
                SelectObject(mem_dc, old_pen);
                let _ = DeleteObject(bg_pill);
                let _ = DeleteObject(pen);

                if !state.dragging_sel {
                    draw_bars_gdi(mem_dc, state);
                }
            }
        } else {
            let _ = AlphaBlend(
                mem_dc,
                0,
                0,
                frame.width,
                frame.height,
                dim_dc,
                0,
                0,
                frame.width,
                frame.height,
                blend,
            );
        }

        let _ = BitBlt(hdc, 0, 0, frame.width, frame.height, mem_dc, 0, 0, SRCCOPY);

        SelectObject(dim_dc, old_dim);
        let _ = DeleteObject(dark_brush);
        let _ = DeleteObject(dim_bmp);
        let _ = DeleteDC(dim_dc);

        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);

        let _ = EndPaint(hwnd, &ps);
    }
}

// ---------- HUD записи (таймер + пауза + стоп, исключён из захвата) ----------

fn show_record_hud(state: &mut AppState, target_rect: RECT) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let hud_w = 270;
        let hud_h = 44;

        let mut hx = target_rect.right - hud_w;
        let mut hy = target_rect.top - hud_h - 8;
        if hy < state.virt_y + 6 {
            hy = target_rect.bottom + 8;
        }
        if hy + hud_h > state.virt_y + state.virt_h - 6 {
            hy = state.virt_y + 12;
        }
        if hx < state.virt_x + 6 {
            hx = state.virt_x + 12;
        }
        if hx + hud_w > state.virt_x + state.virt_w - 6 {
            hx = state.virt_x + state.virt_w - hud_w - 12;
        }

        if state.hud_hwnd == HWND::default() {
            let cls = w!("DarkUnityHudWnd");
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(hud_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: CreateSolidBrush(rgb(24, 26, 30)),
                lpszClassName: cls,
                ..zeroed()
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                cls,
                w!("Dark Unity REC"),
                WS_POPUP,
                hx,
                hy,
                hud_w,
                hud_h,
                state.tray_hwnd,
                HMENU::default(),
                hinstance,
                None,
            )
            .unwrap_or_default();

            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);

            let _ = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("Пауза"),
                WS_CHILD | WS_VISIBLE,
                112,
                8,
                72,
                28,
                hwnd,
                HMENU(HUD_BTN_PAUSE as *mut _),
                hinstance,
                None,
            );
            let _ = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("Завершить"),
                WS_CHILD | WS_VISIBLE,
                188,
                8,
                74,
                28,
                hwnd,
                HMENU(HUD_BTN_STOP as *mut _),
                hinstance,
                None,
            );

            state.hud_hwnd = hwnd;
        } else {
            let _ = SetWindowPos(
                state.hud_hwnd,
                HWND_TOPMOST,
                hx,
                hy,
                hud_w,
                hud_h,
                SET_WINDOW_POS_FLAGS(0),
            );
            if let Ok(btn) = GetDlgItem(state.hud_hwnd, HUD_BTN_PAUSE as i32) {
                let _ = SetWindowTextW(btn, w!("Пауза"));
            }
        }

        let _ = SetTimer(state.hud_hwnd, HUD_TIMER_ID, 100, None);
        let _ = ShowWindow(state.hud_hwnd, SW_SHOW);
        let _ = InvalidateRect(state.hud_hwnd, None, true);
    }
}

unsafe extern "system" fn hud_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = STATE_PTR.load(Ordering::SeqCst);
    match msg {
        WM_TIMER => {
            if wparam.0 == HUD_TIMER_ID {
                let _ = InvalidateRect(hwnd, None, true);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let bg = CreateSolidBrush(rgb(24, 26, 30));
            let r = RECT {
                left: 0,
                top: 0,
                right: 270,
                bottom: 44,
            };
            FillRect(hdc, &r, bg);
            let _ = DeleteObject(bg);

            let (label, paused) = if !state_ptr.is_null() {
                if let Some(rec) = (*state_ptr).recording.as_ref() {
                    let is_paused = rec.paused.load(Ordering::Relaxed);
                    let ms = rec.elapsed_ms.load(Ordering::Relaxed);
                    let prefix = if is_paused { "PAU" } else { "REC" };
                    (format!("{} {}", prefix, format_elapsed(ms)), is_paused)
                } else {
                    ("REC 00:00".to_string(), false)
                }
            } else {
                ("REC 00:00".to_string(), false)
            };

            let dot_color = if paused {
                rgb(250, 204, 21)
            } else {
                rgb(239, 68, 68)
            };
            let dot_br = CreateSolidBrush(dot_color);
            let dot_pen = CreatePen(PS_SOLID, 1, dot_color);
            let old_br = SelectObject(hdc, dot_br);
            let old_pen = SelectObject(hdc, dot_pen);
            let _ = Ellipse(hdc, 10, 16, 22, 28);
            SelectObject(hdc, old_br);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(dot_br);
            let _ = DeleteObject(dot_pen);

            let font = CreateFontW(
                -18,
                0,
                0,
                0,
                700,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                0,
                0,
                0,
                w!("Segoe UI"),
            );
            let old_font = SelectObject(hdc, font);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, rgb(243, 244, 246));
            let mut tr = RECT {
                left: 28,
                top: 0,
                right: 110,
                bottom: 44,
            };
            let mut wide: Vec<u16> = label.encode_utf16().collect();
            let _ = DrawTextW(hdc, &mut wide, &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            SelectObject(hdc, old_font);
            let _ = DeleteObject(font);

            let border = CreatePen(PS_SOLID, 1, rgb(75, 80, 90));
            let old_p = SelectObject(hdc, border);
            let old_b = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
            let _ = Rectangle(hdc, 0, 0, 270, 44);
            SelectObject(hdc, old_b);
            SelectObject(hdc, old_p);
            let _ = DeleteObject(border);

            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_COMMAND => {
            if state_ptr.is_null() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let id = (wparam.0 & 0xFFFF) as isize;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if code == BN_CLICKED {
                let state = &mut *state_ptr;
                if id == HUD_BTN_PAUSE {
                    if let Some(rec) = state.recording.as_ref() {
                        let next = !rec.paused.load(Ordering::Relaxed);
                        rec.paused.store(next, Ordering::Relaxed);
                        if let Ok(btn) = GetDlgItem(hwnd, HUD_BTN_PAUSE as i32) {
                            let _ = SetWindowTextW(
                                btn,
                                if next { w!("Пуск") } else { w!("Пауза") },
                            );
                        }
                        let _ = InvalidateRect(hwnd, None, true);
                    }
                    return LRESULT(0);
                }
                if id == HUD_BTN_STOP {
                    stop_recording(state, true);
                    return LRESULT(0);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            if !state_ptr.is_null() {
                stop_recording(&mut *state_ptr, true);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------- Запись экрана (область / окно / экран) ----------

// ---------- Рамка области записи (исключена из захвата) ----------

fn show_recording_border(state: &mut AppState, rect: RECT) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        if state.border_hwnd == HWND::default() {
            let cls = w!("DarkUnityRecBorderWnd");
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(border_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: cls,
                ..zeroed()
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                cls,
                w!("Dark Unity REC Border"),
                WS_POPUP,
                state.virt_x,
                state.virt_y,
                state.virt_w,
                state.virt_h,
                state.tray_hwnd,
                HMENU::default(),
                hinstance,
                None,
            )
            .unwrap_or_default();
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            state.border_hwnd = hwnd;
        }

        let thick = 4;
        let x = rect.left - thick;
        let y = rect.top - thick;
        let w = (rect.right - rect.left + thick * 2).max(thick * 2 + 2);
        let h = (rect.bottom - rect.top + thick * 2).max(thick * 2 + 2);

        let _ = SetWindowPos(
            state.border_hwnd,
            HWND_TOPMOST,
            x,
            y,
            w,
            h,
            SET_WINDOW_POS_FLAGS(0),
        );

        let outer = CreateRectRgn(0, 0, w, h);
        let inner = CreateRectRgn(thick, thick, (w - thick).max(thick), (h - thick).max(thick));
        let _ = CombineRgn(outer, outer, inner, RGN_DIFF);
        let _ = SetWindowRgn(state.border_hwnd, outer, true);
        let _ = DeleteObject(inner);

        let _ = ShowWindow(state.border_hwnd, SW_SHOW);
        let _ = InvalidateRect(state.border_hwnd, None, true);
    }
}

fn hide_recording_border(state: &mut AppState) {
    unsafe {
        if state.border_hwnd != HWND::default() {
            let _ = ShowWindow(state.border_hwnd, SW_HIDE);
        }
    }
}

unsafe extern "system" fn border_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            let w = (r.right - r.left).max(1);
            let h = (r.bottom - r.top).max(1);
            let br = CreateSolidBrush(rgb(239, 68, 68));
            let rc = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            FillRect(hdc, &rc, br);
            let _ = DeleteObject(br);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------- Отсчёт перед началом записи ----------

fn show_countdown_overlay(state: &mut AppState, rect: RECT, remaining: u32) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        if state.countdown_hwnd == HWND::default() {
            let cls = w!("DarkUnityCountdownWnd");
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(countdown_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: cls,
                ..zeroed()
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                cls,
                w!("Dark Unity Countdown"),
                WS_POPUP,
                0,
                0,
                160,
                160,
                state.tray_hwnd,
                HMENU::default(),
                hinstance,
                None,
            )
            .unwrap_or_default();
            let _ = SetLayeredWindowAttributes(hwnd, rgb(1, 2, 3), 235, LWA_ALPHA);
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            state.countdown_hwnd = hwnd;
        }

        let sz = 160;
        let cx = (rect.left + rect.right) / 2 - sz / 2;
        let cy = (rect.top + rect.bottom) / 2 - sz / 2;
        let _ = SetWindowPos(
            state.countdown_hwnd,
            HWND_TOPMOST,
            cx,
            cy,
            sz,
            sz,
            SET_WINDOW_POS_FLAGS(0),
        );
        let _ = ShowWindow(state.countdown_hwnd, SW_SHOW);
        let _ = InvalidateRect(state.countdown_hwnd, None, true);
        let _ = remaining;
    }
}

fn hide_countdown_overlay(state: &mut AppState) {
    unsafe {
        if state.countdown_hwnd != HWND::default() {
            let _ = KillTimer(state.tray_hwnd, COUNTDOWN_TIMER_ID);
            let _ = ShowWindow(state.countdown_hwnd, SW_HIDE);
        }
    }
}

unsafe extern "system" fn countdown_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = STATE_PTR.load(Ordering::SeqCst);
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let key_br = CreateSolidBrush(rgb(1, 2, 3));
            let rc = RECT {
                left: 0,
                top: 0,
                right: 160,
                bottom: 160,
            };
            FillRect(hdc, &rc, key_br);
            let _ = DeleteObject(key_br);

            let card_br = CreateSolidBrush(rgb(24, 26, 30));
            let pen = CreatePen(PS_SOLID, 3, rgb(239, 68, 68));
            let old_br = SelectObject(hdc, card_br);
            let old_pen = SelectObject(hdc, pen);
            let _ = Ellipse(hdc, 14, 14, 146, 146);
            SelectObject(hdc, old_br);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(pen);
            let _ = DeleteObject(card_br);

            let num = if !state_ptr.is_null() {
                (*state_ptr)
                    .pending_recording
                    .as_ref()
                    .map(|p| p.remaining_sec)
                    .unwrap_or(0)
            } else {
                0
            };

            let font = CreateFontW(
                -74,
                0,
                0,
                0,
                800,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                0,
                0,
                0,
                w!("Segoe UI"),
            );
            let old_f = SelectObject(hdc, font);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, rgb(255, 255, 255));
            let txt = format!("{}", num);
            let mut wide: Vec<u16> = txt.encode_utf16().collect();
            let mut tr = RECT {
                left: 0,
                top: 0,
                right: 160,
                bottom: 160,
            };
            let _ = DrawTextW(
                hdc,
                &mut wide,
                &mut tr,
                windows::Win32::Graphics::Gdi::DT_CENTER
                    | DT_VCENTER
                    | DT_SINGLELINE,
            );
            SelectObject(hdc, old_f);
            let _ = DeleteObject(font);

            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn request_recording(state: &mut AppState, rect: RECT) {
    stop_recording(state, false);
    end_snip(state);
    show_recording_border(state, rect);

    let sec = state.video_cfg.countdown_sec;
    if sec == 0 {
        start_recording_now(state, rect);
        return;
    }

    state.pending_recording = Some(PendingRecording {
        rect,
        remaining_sec: sec,
    });
    show_countdown_overlay(state, rect, sec);
    unsafe {
        let _ = SetTimer(state.tray_hwnd, COUNTDOWN_TIMER_ID, 1000, None);
    }
}

fn detect_refresh_rate(rect: RECT) -> u32 {
    unsafe {
        let hmon = MonitorFromRect(&rect, MONITOR_DEFAULTTOPRIMARY);
        let mut info: windows::Win32::Graphics::Gdi::MONITORINFOEXW = zeroed();
        info.monitorInfo.cbSize = size_of::<windows::Win32::Graphics::Gdi::MONITORINFOEXW>() as u32;
        if windows::Win32::Graphics::Gdi::GetMonitorInfoW(hmon, &mut info.monitorInfo).as_bool() {
            let mut dm: DEVMODEW = zeroed();
            dm.dmSize = size_of::<DEVMODEW>() as u16;
            if EnumDisplaySettingsW(
                PCWSTR(info.szDevice.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut dm,
            )
            .as_bool()
            {
                let hz = dm.dmDisplayFrequency;
                if (24..=360).contains(&hz) {
                    return hz;
                }
            }
        }
        60
    }
}

fn spawn_ffmpeg_encoder(
    out_path: &PathBuf,
    log_path: &PathBuf,
    w: i32,
    h: i32,
    fps: u32,
    bitrate_mbps: u32,
    quality: VideoQuality,
) -> Option<(std::process::Child, &'static str)> {
    let crf = match quality {
        VideoQuality::Max => "12",
        VideoQuality::High => "18",
        VideoQuality::Balanced => "23",
    };
    let size_arg = format!("{}x{}", w, h);
    let fps_arg = fps.to_string();
    let bitrate_arg = format!("{}M", bitrate_mbps);
    let out_arg = out_path.to_string_lossy().into_owned();

    let encoders: [(&str, Vec<&str>); 4] = [
        (
            "h264_nvenc",
            vec!["-c:v", "h264_nvenc", "-preset", "p1", "-rc", "vbr", "-cq", crf, "-b:v", &bitrate_arg],
        ),
        (
            "h264_amf",
            vec!["-c:v", "h264_amf", "-usage", "ultralowlatency", "-quality", "speed", "-b:v", &bitrate_arg],
        ),
        (
            "h264_qsv",
            vec!["-c:v", "h264_qsv", "-preset", "veryfast", "-b:v", &bitrate_arg],
        ),
        (
            "libx264",
            vec!["-c:v", "libx264", "-preset", "ultrafast", "-crf", crf, "-b:v", &bitrate_arg],
        ),
    ];

    let mut log_file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
        .ok();

    for (name, enc_args) in encoders {
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-y",
            "-f",
            "rawvideo",
            "-pixel_format",
            "bgra",
            "-video_size",
            &size_arg,
            "-framerate",
            &fps_arg,
            "-i",
            "-",
        ]);
        cmd.args(&enc_args);
        cmd.args(["-fps_mode", "cfr", "-pix_fmt", "yuv420p", &out_arg]);
        cmd.stdin(Stdio::piped()).stdout(Stdio::null());

        let stderr_cfg = if let Some(ref f) = log_file {
            match f.try_clone() {
                Ok(cloned) => Stdio::from(cloned),
                Err(_) => Stdio::null(),
            }
        } else {
            Stdio::null()
        };
        cmd.stderr(stderr_cfg);

        if let Ok(mut child) = cmd.spawn() {
            thread::sleep(Duration::from_millis(120));
            let exited = child.try_wait().ok().flatten().is_some();
            if !exited {
                if let Some(ref mut f) = log_file {
                    let _ = writeln!(f, "[dark-unity] using encoder: {}", name);
                }
                return Some((child, name));
            }
            if let Some(ref mut f) = log_file {
                let _ = writeln!(f, "[dark-unity] encoder {} exited early, trying fallback", name);
            }
        }
    }
    None
}

fn start_recording_now(state: &mut AppState, rect: RECT) {
    hide_countdown_overlay(state);
    state.pending_recording = None;
    show_recording_border(state, rect);

    let w = ((rect.right - rect.left) & !1).max(2);
    let h = ((rect.bottom - rect.top) & !1).max(2);

    let dir = if state.output_dir.as_os_str().is_empty() {
        default_videos_dir()
    } else {
        state.output_dir.clone()
    };
    let _ = fs::create_dir_all(&dir);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let out_path = dir.join(format!("dark_unity_rec_{}.mp4", ts));
    let log_path = dir.join("dark_unity_ffmpeg.log");

    let paused = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let elapsed_ms = Arc::new(AtomicU64::new(0));
    let ffmpeg_ok = Arc::new(AtomicBool::new(true));

    let paused_cap = paused.clone();
    let stop_cap = stop.clone();
    let paused_enc = paused.clone();
    let stop_enc = stop.clone();
    let elapsed_enc = elapsed_ms.clone();
    let ffmpeg_ok_enc = ffmpeg_ok.clone();

    let out_enc = out_path.clone();
    let log_enc = log_path.clone();

    let mut cfg = state.video_cfg;
    let detected_hz = detect_refresh_rate(rect);
    if detected_hz > cfg.fps {
        cfg.fps = detected_hz;
    }
    let hud_hwnd_raw = state.hud_hwnd.0 as isize;

    let latest_frame: Arc<(Mutex<Option<Arc<Vec<u8>>>>, Condvar)> =
        Arc::new((Mutex::new(None), Condvar::new()));
    let latest_cap = latest_frame.clone();
    let latest_enc = latest_frame.clone();

    // Поток 1: захват экрана (не блокирует кодировщик)
    let capture_join = thread::spawn(move || {
        let min_interval = Duration::from_secs_f64(1.0 / (cfg.fps.max(1) as f64));
        while !stop_cap.load(Ordering::Relaxed) {
            let t0 = Instant::now();
            if paused_cap.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(25));
                continue;
            }

            let hud_hwnd = HWND(hud_hwnd_raw as *mut _);
            let mut hud_rect = RECT::default();
            let has_hud = unsafe {
                !hud_hwnd.is_invalid()
                    && IsWindowVisible(hud_hwnd).as_bool()
                    && GetWindowRect(hud_hwnd, &mut hud_rect).is_ok()
            };

            if let Ok(frame) = capture_virtual_screen(rect.left, rect.top, w, h) {
                let mut buf = frame.bgra;
                if has_hud {
                    let hx0 = (hud_rect.left - rect.left).clamp(0, w) as usize;
                    let hy0 = (hud_rect.top - rect.top).clamp(0, h) as usize;
                    let hx1 = (hud_rect.right - rect.left).clamp(0, w) as usize;
                    let hy1 = (hud_rect.bottom - rect.top).clamp(0, h) as usize;
                    for y in hy0..hy1 {
                        let row = y * (w as usize) * 4;
                        for x in hx0..hx1 {
                            let i = row + x * 4;
                            buf[i] = 0;
                            buf[i + 1] = 0;
                            buf[i + 2] = 0;
                        }
                    }
                }
                let arc_buf = Arc::new(buf);
                let (lock, cvar) = &*latest_cap;
                if let Ok(mut guard) = lock.lock() {
    *guard = Some(arc_buf);
    cvar.notify_one();
}

            }

            let spent = t0.elapsed();
            if spent < min_interval {
                thread::sleep(min_interval - spent);
            }
        }
    });

    // Поток 2: синхронизация по реальному времени + запись в ffmpeg stdin
    let encoder_join = thread::spawn(move || {
        let Some((mut child, _encoder_name)) = spawn_ffmpeg_encoder(
            &out_enc,
            &log_enc,
            w,
            h,
            cfg.fps,
            cfg.bitrate_mbps,
            cfg.quality,
        ) else {
            ffmpeg_ok_enc.store(false, Ordering::SeqCst);
            return;
        };

        let Some(mut stdin) = child.stdin.take() else {
            ffmpeg_ok_enc.store(false, Ordering::SeqCst);
            let _ = child.wait();
            return;
        };

        let fps_f = cfg.fps.max(1) as f64;
        let start_time = Instant::now();
        let mut paused_accum = Duration::ZERO;
        let mut pause_started: Option<Instant> = None;
        let mut written_frames: u64 = 0;
        let mut last_buf: Option<Arc<Vec<u8>>> = None;

        while !stop_enc.load(Ordering::Relaxed) {
            let now = Instant::now();
            if paused_enc.load(Ordering::Relaxed) {
                if pause_started.is_none() {
                    pause_started = Some(now);
                }
                thread::sleep(Duration::from_millis(25));
                continue;
            } else if let Some(ps) = pause_started.take() {
                paused_accum += now.saturating_duration_since(ps);
            }

            let active_elapsed = now
                .saturating_duration_since(start_time)
                .saturating_sub(paused_accum);
            elapsed_enc.store(active_elapsed.as_millis() as u64, Ordering::Relaxed);

            let target_frames = (active_elapsed.as_secs_f64() * fps_f).floor() as u64;
            if written_frames >= target_frames {
                thread::sleep(Duration::from_millis(2));
                continue;
            }

            let (lock, cvar) = &*latest_enc;
            if let Ok(guard) = lock.lock() {
                if guard.is_none() && last_buf.is_none() {
                    let _ = cvar.wait_timeout(guard, Duration::from_millis(50));
                } else if let Some(ref b) = *guard {
                    last_buf = Some(b.clone());
                }
            }

            let Some(ref buf) = last_buf else {
                continue;
            };

            // Пишем строго по одному кадру на тик реального времени, чтобы таймлайн не ускорялся.
            if stdin.write_all(buf.as_slice()).is_err() {
                break;
            }
            written_frames += 1;
        }

        drop(stdin);
        let _ = child.wait();
    });

    let join = thread::spawn(move || {
        let _ = capture_join.join();
        let _ = encoder_join.join();
    });

    state.recording_region = true;
    state.recording = Some(RecordingSession {
        paused,
        stop,
        elapsed_ms,
        output_path: out_path,
        ffmpeg_ok,
        join: Some(join),
    });
    end_snip(state);
    show_record_hud(state, rect);
    update_tray_tooltip(state);
}

fn stop_recording(state: &mut AppState, open_folder: bool) {
    unsafe {
        if state.hud_hwnd != HWND::default() {
            let _ = KillTimer(state.hud_hwnd, HUD_TIMER_ID);
            let _ = ShowWindow(state.hud_hwnd, SW_HIDE);
        }
    }
    hide_countdown_overlay(state);
    state.pending_recording = None;
    hide_recording_border(state);

    if let Some(mut rec) = state.recording.take() {
        rec.stop.store(true, Ordering::SeqCst);
        if let Some(j) = rec.join.take() {
            let _ = j.join();
        }
        if !rec.ffmpeg_ok.load(Ordering::SeqCst) {
            unsafe {
                let _ = MessageBoxW(
                    state.tray_hwnd,
                    w!("Не найден ffmpeg.exe в PATH.\nУстановите ffmpeg (или положите рядом с exe), чтобы записывать видео в MP4 с выбранным битрейтом и FPS."),
                    w!("Dark Unity Screen Recorder"),
                    MB_OK | MB_ICONERROR,
                );
            }
        } else if open_folder && rec.output_path.exists() {
            reveal_in_explorer(&rec.output_path);
        }
    }

    state.recording_region = false;
    update_tray_tooltip(state);
}

fn show_record_source_menu(state: &mut AppState) {
    unsafe {
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };
        let _ = InsertMenuW(
            hmenu,
            0,
            MF_BYPOSITION | MF_STRING,
            CMD_REC_REGION,
            w!("Выделенная область"),
        );
        let _ = InsertMenuW(
            hmenu,
            1,
            MF_BYPOSITION | MF_STRING,
            CMD_REC_WINDOW,
            w!("Окно под курсором"),
        );
        let _ = InsertMenuW(
            hmenu,
            2,
            MF_BYPOSITION | MF_STRING,
            CMD_REC_SCREEN,
            w!("Весь экран"),
        );

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(state.overlay_hwnd);
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            state.overlay_hwnd,
            None,
        );
        let _ = DestroyMenu(hmenu);

        match cmd.0 as usize {
            CMD_REC_REGION => {
                if let Some(sel) = state.selection {
                    let rect = RECT {
                        left: state.virt_x + sel.left,
                        top: state.virt_y + sel.top,
                        right: state.virt_x + sel.right,
                        bottom: state.virt_y + sel.bottom,
                    };
                    request_recording(state, rect);
                } else {
                    begin_snip(state);
                }
            }
            CMD_REC_WINDOW => {
                let mut rect = RECT {
                    left: state.virt_x,
                    top: state.virt_y,
                    right: state.virt_x + state.virt_w,
                    bottom: state.virt_y + state.virt_h,
                };
                let _ = ShowWindow(state.overlay_hwnd, SW_HIDE);
                let mut cur = POINT::default();
                let _ = GetCursorPos(&mut cur);
                let target = WindowFromPoint(cur);
                if !target.is_invalid() {
                    let root = GetAncestor(target, GA_ROOT);
                    let hwnd_use = if root.is_invalid() { target } else { root };
                    let mut r = RECT::default();
                    if GetWindowRect(hwnd_use, &mut r).is_ok()
                        && (r.right - r.left) > 20
                        && (r.bottom - r.top) > 20
                    {
                        rect = r;
                    }
                }
                request_recording(state, rect);
            }
            CMD_REC_SCREEN => {
                let rect = RECT {
                    left: state.virt_x,
                    top: state.virt_y,
                    right: state.virt_x + state.virt_w,
                    bottom: state.virt_y + state.virt_h,
                };
                request_recording(state, rect);
            }
            _ => {}
        }
    }
}

fn handle_button_click(state: &mut AppState, kind: UiButtonKind) {
    match kind {
        UiButtonKind::Tool(t) => {
            commit_typing(state);
            state.tool = if state.tool == t { Tool::None } else { t };
        }
        UiButtonKind::Color(idx) => {
            state.color_idx = idx.min(PALETTE.len() - 1);
        }
        UiButtonKind::Undo => {
            if state.typing_pos.is_some() {
                state.typing_pos = None;
                state.typing_buf.clear();
            } else {
                state.annotations.pop();
            }
        }
        UiButtonKind::RecordRegion => {
            commit_typing(state);
            if state.recording_region {
                stop_recording(state, true);
                end_snip(state);
            } else {
                show_record_source_menu(state);
            }
        }
        UiButtonKind::SavePng => {
            commit_typing(state);
            if let Some(sel) = state.selection {
                if let Err(e) = save_composite_png(state, sel) {
                    LAST_ERR.store(2, Ordering::Relaxed);
                    let _ = e;
                }
                end_snip(state);
            }
        }
        UiButtonKind::CopyClipboard => {
            commit_typing(state);
            if let Some(sel) = state.selection {
                if let Err(e) = copy_composite_to_clipboard(state, sel) {
                    LAST_ERR.store(1, Ordering::Relaxed);
                    let _ = e;
                }
                end_snip(state);
            }
        }
        UiButtonKind::Close => {
            end_snip(state);
        }
    }
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = STATE_PTR.load(Ordering::SeqCst);
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *state_ptr;

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint_overlay(hwnd, state);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let local = POINT {
                x: pt.x - state.virt_x,
                y: pt.y - state.virt_y,
            };

            if !state.dragging_sel && state.selection.is_some() {
                if let Some(btn) = state.buttons.iter().find(|b| point_in_rect(local, b.rect)) {
                    let kind = btn.kind;
                    handle_button_click(state, kind);
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
            }

            if let Some(sel) = state.selection {
                if state.tool != Tool::None && point_in_rect(local, sel) {
                    commit_typing(state);
                    let color = PALETTE[state.color_idx];
                    match state.tool {
                        Tool::Text => {
                            state.typing_pos = Some(local);
                            state.typing_buf.clear();
                        }
                        Tool::Pen => {
                            state.drawing_ann = true;
                            state.draft_ann = Some(Annotation::Stroke {
                                points: vec![local],
                                color,
                                width: 3,
                                marker: false,
                            });
                            let _ = SetCapture(hwnd);
                        }
                        Tool::Marker => {
                            state.drawing_ann = true;
                            state.draft_ann = Some(Annotation::Stroke {
                                points: vec![local],
                                color,
                                width: 16,
                                marker: true,
                            });
                            let _ = SetCapture(hwnd);
                        }
                        Tool::Line => {
                            state.drawing_ann = true;
                            state.start_pt = local;
                            state.draft_ann = Some(Annotation::Line {
                                a: local,
                                b: local,
                                color,
                                width: 3,
                            });
                            let _ = SetCapture(hwnd);
                        }
                        Tool::Arrow => {
                            state.drawing_ann = true;
                            state.start_pt = local;
                            state.draft_ann = Some(Annotation::Arrow {
                                a: local,
                                b: local,
                                color,
                                width: 3,
                            });
                            let _ = SetCapture(hwnd);
                        }
                        Tool::Rect => {
                            state.drawing_ann = true;
                            state.start_pt = local;
                            state.draft_ann = Some(Annotation::Rect {
                                rect: RECT {
                                    left: local.x,
                                    top: local.y,
                                    right: local.x,
                                    bottom: local.y,
                                },
                                color,
                                width: 3,
                            });
                            let _ = SetCapture(hwnd);
                        }
                        Tool::Ellipse => {
                            state.drawing_ann = true;
                            state.start_pt = local;
                            state.draft_ann = Some(Annotation::Ellipse {
                                rect: RECT {
                                    left: local.x,
                                    top: local.y,
                                    right: local.x,
                                    bottom: local.y,
                                },
                                color,
                                width: 3,
                            });
                            let _ = SetCapture(hwnd);
                        }
                        Tool::None => {}
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }

                commit_typing(state);
                state.pending_new_sel = true;
                state.start_pt = local;
                state.curr_pt = local;
                let _ = SetCapture(hwnd);
                return LRESULT(0);
            }

            commit_typing(state);
            state.annotations.clear();
            state.draft_ann = None;
            state.buttons.clear();
            state.tools_rect = None;
            state.actions_rect = None;
            state.start_pt = local;
            state.curr_pt = local;
            state.dragging_sel = true;
            let _ = SetCapture(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let local = POINT {
                x: pt.x - state.virt_x,
                y: pt.y - state.virt_y,
            };

            if state.pending_new_sel {
                let dx = (local.x - state.start_pt.x).abs();
                let dy = (local.y - state.start_pt.y).abs();
                if dx > 6 || dy > 6 {
                    state.pending_new_sel = false;
                    state.dragging_sel = true;
                    state.annotations.clear();
                    state.draft_ann = None;
                    state.buttons.clear();
                    state.tools_rect = None;
                    state.actions_rect = None;
                    state.curr_pt = local;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            } else if state.dragging_sel {
                state.curr_pt = local;
                let _ = InvalidateRect(hwnd, None, false);
            } else if state.drawing_ann {
                if let Some(draft) = state.draft_ann.as_mut() {
                    match draft {
                        Annotation::Stroke { points, .. } => points.push(local),
                        Annotation::Line { b, .. } => *b = local,
                        Annotation::Arrow { b, .. } => *b = local,
                        Annotation::Rect { rect, .. } => *rect = normalize_rect(state.start_pt, local),
                        Annotation::Ellipse { rect, .. } => {
                            *rect = normalize_rect(state.start_pt, local)
                        }
                        Annotation::Text { .. } => {}
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if state.pending_new_sel {
                state.pending_new_sel = false;
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            if state.dragging_sel {
                state.dragging_sel = false;
                let _ = ReleaseCapture();
                let rect = normalize_rect(state.start_pt, state.curr_pt);
                if (rect.right - rect.left) > 3 && (rect.bottom - rect.top) > 3 {
                    state.selection = Some(rect);
                    let (btns, tr, ar) = build_lightshot_bars(rect, state.virt_w, state.virt_h);
                    state.buttons = btns;
                    state.tools_rect = Some(tr);
                    state.actions_rect = Some(ar);
                } else {
                    state.selection = None;
                    state.buttons.clear();
                    state.tools_rect = None;
                    state.actions_rect = None;
                }
                let _ = InvalidateRect(hwnd, None, false);
            } else if state.drawing_ann {
                state.drawing_ann = false;
                let _ = ReleaseCapture();
                if let Some(ann) = state.draft_ann.take() {
                    state.annotations.push(ann);
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if state.typing_pos.is_some() {
                let ch = char::from_u32(wparam.0 as u32);
                if let Some(c) = ch {
                    if c == '\r' || c == '\n' {
                        commit_typing(state);
                    } else if c == '\u{8}' {
                        state.typing_buf.pop();
                    } else if !c.is_control() {
                        state.typing_buf.push(c);
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) & 0x8000u16 as i16) != 0;

            if vk == VK_ESCAPE.0 {
                if state.typing_pos.is_some() {
                    state.typing_pos = None;
                    state.typing_buf.clear();
                    let _ = InvalidateRect(hwnd, None, false);
                } else {
                    end_snip(state);
                }
            } else if ctrl && vk == VK_Z.0 {
                handle_button_click(state, UiButtonKind::Undo);
                let _ = InvalidateRect(hwnd, None, false);
            } else if ctrl && vk == VK_S.0 {
                handle_button_click(state, UiButtonKind::SavePng);
            } else if vk == VK_RETURN.0 || (ctrl && vk == VK_C.0) {
                handle_button_click(state, UiButtonKind::CopyClipboard);
            } else if vk == VK_BACK.0 && state.typing_pos.is_some() {
                state.typing_buf.pop();
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------- Окно настроек (современный тёмный UI, owner-draw) ----------

fn apply_font_recursive(hwnd: HWND, font: windows::Win32::Graphics::Gdi::HFONT) {
    unsafe {
        let _ = SendMessageW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::WM_SETFONT,
            WPARAM(font.0 as usize),
            LPARAM(1),
        );
        let mut child = windows::Win32::UI::WindowsAndMessaging::GetWindow(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GW_CHILD,
        )
        .unwrap_or_default();
        while !child.is_invalid() {
            let _ = SendMessageW(
                child,
                windows::Win32::UI::WindowsAndMessaging::WM_SETFONT,
                WPARAM(font.0 as usize),
                LPARAM(1),
            );
            child = windows::Win32::UI::WindowsAndMessaging::GetWindow(
                child,
                windows::Win32::UI::WindowsAndMessaging::GW_HWNDNEXT,
            )
            .unwrap_or_default();
        }
    }
}

fn sync_settings_controls(hwnd: HWND, state: &AppState) {
    unsafe {
        if let Ok(btn) = GetDlgItem(hwnd, IDC_BTN_CAPTURE_SNIP_HK as i32) {
            let label = if state.capture_target == Some(CaptureTarget::Snip) {
                "Нажмите комбинацию...".to_string()
            } else {
                state.draft_hotkey.format_human()
            };
            let wide = to_wide_null(&label);
            let _ = SetWindowTextW(btn, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(btn, None, true);
        }

        if let Ok(btn) = GetDlgItem(hwnd, IDC_BTN_CAPTURE_REC_HK as i32) {
            let label = if state.capture_target == Some(CaptureTarget::Record) {
                "Нажмите комбинацию...".to_string()
            } else {
                state.draft_record_hotkey.format_human()
            };
            let wide = to_wide_null(&label);
            let _ = SetWindowTextW(btn, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(btn, None, true);
        }

        if let Ok(cmb_fps) = GetDlgItem(hwnd, IDC_CMB_FPS as i32) {
            let idx = FPS_OPTIONS
                .iter()
                .position(|&x| x == state.video_cfg.fps)
                .unwrap_or(1);
            SendMessageW(cmb_fps, CB_SETCURSEL, WPARAM(idx), LPARAM(0));
        }

        if let Ok(cmb_br) = GetDlgItem(hwnd, IDC_CMB_BITRATE as i32) {
            let idx = BITRATE_OPTIONS
                .iter()
                .position(|&x| x == state.video_cfg.bitrate_mbps)
                .unwrap_or(2);
            SendMessageW(cmb_br, CB_SETCURSEL, WPARAM(idx), LPARAM(0));
        }

        if let Ok(cmb_q) = GetDlgItem(hwnd, IDC_CMB_QUALITY as i32) {
            SendMessageW(
                cmb_q,
                CB_SETCURSEL,
                WPARAM(state.video_cfg.quality.to_index()),
                LPARAM(0),
            );
        }

        if let Ok(cmb_cd) = GetDlgItem(hwnd, IDC_CMB_COUNTDOWN as i32) {
            let idx = COUNTDOWN_OPTIONS
                .iter()
                .position(|&x| x == state.video_cfg.countdown_sec)
                .unwrap_or(1);
            SendMessageW(cmb_cd, CB_SETCURSEL, WPARAM(idx), LPARAM(0));
        }

        if let Ok(edt) = GetDlgItem(hwnd, IDC_EDT_OUTPUT_DIR as i32) {
            let wide = to_wide_null(&state.draft_output_dir.display().to_string());
            let _ = SetWindowTextW(edt, PCWSTR(wide.as_ptr()));
        }

        if let Ok(chk) = GetDlgItem(hwnd, IDC_CHK_AUTOSTART as i32) {
            let checked = if is_autostart_enabled() { 1usize } else { 0usize };
            SendMessageW(chk, windows::Win32::UI::WindowsAndMessaging::BM_SETCHECK, WPARAM(checked), LPARAM(0));
        }
    }
}

fn open_settings_window(state: &mut AppState) {
    state.draft_hotkey = state.hotkey;
    state.draft_record_hotkey = state.record_hotkey;
    state.draft_output_dir = state.output_dir.clone();
    state.capture_target = None;

    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        if state.settings_font.is_invalid() {
            state.settings_font = CreateFontW(
                -15,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                0,
                0,
                0,
                w!("Segoe UI"),
            );
        }
        if state.settings_font_bold.is_invalid() {
            state.settings_font_bold = CreateFontW(
                -15,
                0,
                0,
                0,
                600,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                0,
                0,
                0,
                w!("Segoe UI"),
            );
        }
        if state.settings_bg_brush.is_invalid() {
            state.settings_bg_brush = CreateSolidBrush(rgb(18, 20, 24));
        }
        if state.settings_card_brush.is_invalid() {
            state.settings_card_brush = CreateSolidBrush(rgb(27, 30, 36));
        }
        if state.settings_input_brush.is_invalid() {
            state.settings_input_brush = CreateSolidBrush(rgb(36, 40, 48));
        }

        if state.settings_hwnd == HWND::default() {
            let cls = w!("DarkUnitySettingsWnd");
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(settings_wndproc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: state.settings_bg_brush,
                lpszClassName: cls,
                ..zeroed()
            };
            RegisterClassExW(&wc);

            let win_w = 480;
            let win_h = 496;
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                cls,
                w!("Настройки"),
                WS_CAPTION | WS_SYSMENU,
                state.virt_x + state.virt_w / 2 - win_w / 2,
                state.virt_y + state.virt_h / 2 - win_h / 2,
                win_w,
                win_h,
                state.tray_hwnd,
                HMENU::default(),
                hinstance,
                None,
            )
            .unwrap_or_default();

            let corner: windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const core::ffi::c_void,
                size_of_val(&corner) as u32,
            );
            let cap_color = rgb(18, 20, 24).0;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR,
                &cap_color as *const _ as *const core::ffi::c_void,
                size_of_val(&cap_color) as u32,
            );
            let txt_color = rgb(235, 238, 244).0;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TEXT_COLOR,
                &txt_color as *const _ as *const core::ffi::c_void,
                size_of_val(&txt_color) as u32,
            );

            // Секция 1: Горячие клавиши
            let _ = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("Скриншот"),
                WS_CHILD | WS_VISIBLE,
                32,
                46,
                120,
                22,
                hwnd,
                HMENU::default(),
                hinstance,
                None,
            );
            let _ = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("Ctrl+Alt+Shift+A"),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_OWNERDRAW as u32),
                172,
                40,
                260,
                34,
                hwnd,
                HMENU(IDC_BTN_CAPTURE_SNIP_HK as *mut _),
                hinstance,
                None,
            );

            let _ = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("Запись экрана"),
                WS_CHILD | WS_VISIBLE,
                32,
                90,
                120,
                22,
                hwnd,
                HMENU::default(),
                hinstance,
                None,
            );
            let _ = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("Ctrl+Alt+Shift+R"),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_OWNERDRAW as u32),
                172,
                84,
                260,
                34,
                hwnd,
                HMENU(IDC_BTN_CAPTURE_REC_HK as *mut _),
                hinstance,
                None,
            );

            // Секция 2: Видео
            let label_w = 120;
            let ctrl_x = 172;
            let ctrl_w = 260;

            let rows = [
                (176, "FPS", IDC_CMB_FPS),
                (216, "Битрейт", IDC_CMB_BITRATE),
                (256, "Качество", IDC_CMB_QUALITY),
                (296, "Отсчёт", IDC_CMB_COUNTDOWN),
            ];
            for (y, title, id) in rows {
                let title_w = to_wide_null(title);
                let _ = CreateWindowExW(
                    Default::default(),
                    w!("STATIC"),
                    PCWSTR(title_w.as_ptr()),
                    WS_CHILD | WS_VISIBLE,
                    32,
                    y + 5,
                    label_w,
                    22,
                    hwnd,
                    HMENU::default(),
                    hinstance,
                    None,
                );
                let cmb = CreateWindowExW(
                    Default::default(),
                    w!("COMBOBOX"),
                    w!(""),
                    WS_CHILD | WS_VISIBLE | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
                    ctrl_x,
                    y,
                    ctrl_w,
                    180,
                    hwnd,
                    HMENU(id as *mut _),
                    hinstance,
                    None,
                )
                .unwrap_or_default();

                if id == IDC_CMB_FPS {
                    for &fps in FPS_OPTIONS {
                        let txt = to_wide_null(&format!("{} FPS", fps));
                        SendMessageW(cmb, CB_ADDSTRING, WPARAM(0), LPARAM(txt.as_ptr() as isize));
                    }
                } else if id == IDC_CMB_BITRATE {
                    for &br in BITRATE_OPTIONS {
                        let txt = to_wide_null(&format!("{} Mbps", br));
                        SendMessageW(cmb, CB_ADDSTRING, WPARAM(0), LPARAM(txt.as_ptr() as isize));
                    }
                } else if id == IDC_CMB_QUALITY {
                    for q in ["Максимум (CRF 12)", "Высокое (CRF 18)", "Баланс (CRF 23)"] {
                        let txt = to_wide_null(q);
                        SendMessageW(cmb, CB_ADDSTRING, WPARAM(0), LPARAM(txt.as_ptr() as isize));
                    }
                } else if id == IDC_CMB_COUNTDOWN {
                    for &sec in COUNTDOWN_OPTIONS {
                        let label = if sec == 0 {
                            "Без отсчёта".to_string()
                        } else {
                            format!("{} сек", sec)
                        };
                        let txt = to_wide_null(&label);
                        SendMessageW(cmb, CB_ADDSTRING, WPARAM(0), LPARAM(txt.as_ptr() as isize));
                    }
                }
            }

            // Папка сохранения
            let _ = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("Папка"),
                WS_CHILD | WS_VISIBLE,
                32,
                341,
                120,
                22,
                hwnd,
                HMENU::default(),
                hinstance,
                None,
            );
            let edt_path = CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(0x0800), // ES_READONLY
                172,
                337,
                176,
                28,
                hwnd,
                HMENU(IDC_EDT_OUTPUT_DIR as *mut _),
                hinstance,
                None,
            )
            .unwrap_or_default();
            let dir_wide = to_wide_null(&state.output_dir.display().to_string());
            let _ = SetWindowTextW(edt_path, PCWSTR(dir_wide.as_ptr()));

            let _ = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("Обзор"),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_OWNERDRAW as u32),
                356,
                336,
                76,
                30,
                hwnd,
                HMENU(IDC_BTN_BROWSE_DIR as *mut _),
                hinstance,
                None,
            );

            let _ = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("Добавить в автозапуск"),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(0x0003), // BS_AUTOCHECKBOX
                32,
                372,
                260,
                22,
                hwnd,
                HMENU(IDC_CHK_AUTOSTART as *mut _),
                hinstance,
                None,
            );

            // Кнопки Сохранить / Отмена
            let _ = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("Сохранить"),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_OWNERDRAW as u32),
                232,
                412,
                110,
                34,
                hwnd,
                HMENU(IDC_BTN_SAVE as *mut _),
                hinstance,
                None,
            );
            let _ = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("Отмена"),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_OWNERDRAW as u32),
                350,
                412,
                98,
                34,
                hwnd,
                HMENU(IDC_BTN_CANCEL as *mut _),
                hinstance,
                None,
            );

            apply_font_recursive(hwnd, state.settings_font);
            state.settings_hwnd = hwnd;
        }

        sync_settings_controls(state.settings_hwnd, state);
        let _ = ShowWindow(state.settings_hwnd, SW_SHOW);
        let _ = SetForegroundWindow(state.settings_hwnd);
    }
}

unsafe fn draw_modern_button(dis: &DRAWITEMSTRUCT, state: &AppState) {
    let hdc = dis.hDC;
    let r = dis.rcItem;
    let w = (r.right - r.left).max(1);
    let h = (r.bottom - r.top).max(1);
    let id = dis.CtlID as isize;
    let pressed = (dis.itemState.0 & ODS_SELECTED.0) != 0;

    let is_primary = id == IDC_BTN_SAVE;
    let is_capturing = (id == IDC_BTN_CAPTURE_SNIP_HK
        && state.capture_target == Some(CaptureTarget::Snip))
        || (id == IDC_BTN_CAPTURE_REC_HK
            && state.capture_target == Some(CaptureTarget::Record));

    let bg_color = if is_primary {
        if pressed {
            rgb(29, 78, 216)
        } else {
            rgb(59, 130, 246)
        }
    } else if is_capturing {
        rgb(30, 58, 95)
    } else if pressed {
        rgb(52, 58, 68)
    } else {
        rgb(38, 42, 50)
    };

    let border_color = if is_primary {
        rgb(96, 165, 250)
    } else if is_capturing {
        rgb(56, 189, 248)
    } else {
        rgb(63, 70, 82)
    };

    let br = CreateSolidBrush(bg_color);
    let pen = CreatePen(PS_SOLID, 1, border_color);
    let old_br = SelectObject(hdc, br);
    let old_pen = SelectObject(hdc, pen);
    let _ = windows::Win32::Graphics::Gdi::RoundRect(hdc, 0, 0, w, h, 8, 8);
    SelectObject(hdc, old_br);
    SelectObject(hdc, old_pen);
    let _ = DeleteObject(br);
    let _ = DeleteObject(pen);

    let mut text_buf = [0u16; 128];
    let len = windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(dis.hwndItem, &mut text_buf)
        .max(0) as usize;
    let text = String::from_utf16_lossy(&text_buf[..len.min(text_buf.len())]);

    let font = if is_primary || is_capturing {
        state.settings_font_bold
    } else {
        state.settings_font
    };
    let old_font = SelectObject(hdc, font);
    SetBkMode(hdc, TRANSPARENT);
    SetTextColor(
        hdc,
        if is_primary || is_capturing {
            rgb(255, 255, 255)
        } else {
            rgb(226, 230, 238)
        },
    );
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut tr = RECT {
        left: 10,
        top: 0,
        right: w - 10,
        bottom: h,
    };
    let _ = DrawTextW(
        hdc,
        &mut wide,
        &mut tr,
        windows::Win32::Graphics::Gdi::DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    SelectObject(hdc, old_font);
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = STATE_PTR.load(Ordering::SeqCst);

    match msg {
        WM_ERASEBKGND => {
            let hdc = HDC(wparam.0 as *mut _);
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            let w = (r.right - r.left).max(1);
            let h = (r.bottom - r.top).max(1);
            let bg = CreateSolidBrush(rgb(18, 20, 24));
            let rc = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            FillRect(hdc, &rc, bg);
            let _ = DeleteObject(bg);

            let card_br = CreateSolidBrush(rgb(27, 30, 36));
            let border = CreatePen(PS_SOLID, 1, rgb(45, 50, 60));
            let old_br = SelectObject(hdc, card_br);
            let old_pen = SelectObject(hdc, border);
            let _ = windows::Win32::Graphics::Gdi::RoundRect(hdc, 18, 16, w - 18, 134, 12, 12);
            let _ = windows::Win32::Graphics::Gdi::RoundRect(hdc, 18, 150, w - 18, 382, 12, 12);
            SelectObject(hdc, old_br);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(border);
            let _ = DeleteObject(card_br);

            let font = CreateFontW(
                -12,
                0,
                0,
                0,
                700,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                0,
                0,
                0,
                w!("Segoe UI"),
            );
            let old_f = SelectObject(hdc, font);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, rgb(148, 163, 184));
            let mut s1: Vec<u16> = "ГОРЯЧИЕ КЛАВИШИ".encode_utf16().collect();
            let mut r1 = RECT {
                left: 32,
                top: 22,
                right: 260,
                bottom: 38,
            };
            let _ = DrawTextW(hdc, &mut s1, &mut r1, DT_LEFT | DT_SINGLELINE);

            let mut s2: Vec<u16> = "ВИДЕО И СОХРАНЕНИЕ".encode_utf16().collect();
            let mut r2 = RECT {
                left: 32,
                top: 156,
                right: 260,
                bottom: 172,
            };
            let _ = DrawTextW(hdc, &mut s2, &mut r2, DT_LEFT | DT_SINGLELINE);
            SelectObject(hdc, old_f);
            let _ = DeleteObject(font);
            LRESULT(1)
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut _);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, rgb(203, 213, 225));
            if !state_ptr.is_null() && !(*state_ptr).settings_card_brush.is_invalid() {
                LRESULT((*state_ptr).settings_card_brush.0 as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            SetBkColor(hdc, rgb(36, 40, 48));
            SetTextColor(hdc, rgb(226, 232, 240));
            if !state_ptr.is_null() && !(*state_ptr).settings_input_brush.is_invalid() {
                LRESULT((*state_ptr).settings_input_brush.0 as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_CTLCOLORBTN => {
            if !state_ptr.is_null() && !(*state_ptr).settings_card_brush.is_invalid() {
                LRESULT((*state_ptr).settings_card_brush.0 as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_DRAWITEM => {
            if !state_ptr.is_null() && lparam.0 != 0 {
                let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
                draw_modern_button(dis, &*state_ptr);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if state_ptr.is_null() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let state = &mut *state_ptr;

            if let Some(target) = state.capture_target {
                let vk = wparam.0 as u32;
                if vk == VK_ESCAPE.0 as u32 {
                    state.capture_target = None;
                    sync_settings_controls(hwnd, state);
                    return LRESULT(0);
                }
                if is_modifier_vk(vk) {
                    return LRESULT(0);
                }

                let (ctrl, alt, shift, win) = read_current_modifiers();
                let hk = HotkeyConfig {
                    ctrl,
                    alt,
                    shift,
                    win,
                    vk,
                };
                match target {
                    CaptureTarget::Snip => state.draft_hotkey = hk,
                    CaptureTarget::Record => state.draft_record_hotkey = hk,
                }
                state.capture_target = None;
                sync_settings_controls(hwnd, state);
                return LRESULT(0);
            }

            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            if state_ptr.is_null() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }

            let id = (wparam.0 & 0xFFFF) as isize;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;

            if code == BN_CLICKED {
                let state = &mut *state_ptr;

                if id == IDC_BTN_CAPTURE_SNIP_HK {
                    state.capture_target = Some(CaptureTarget::Snip);
                    sync_settings_controls(hwnd, state);
                    let _ = SetForegroundWindow(hwnd);
                    let _ = SetFocus(hwnd);
                    return LRESULT(0);
                }

                if id == IDC_BTN_CAPTURE_REC_HK {
                    state.capture_target = Some(CaptureTarget::Record);
                    sync_settings_controls(hwnd, state);
                    let _ = SetForegroundWindow(hwnd);
                    let _ = SetFocus(hwnd);
                    return LRESULT(0);
                }

                if id == IDC_BTN_BROWSE_DIR {
                    if let Some(picked) = browse_for_folder(hwnd, &state.draft_output_dir) {
                        state.draft_output_dir = picked;
                        sync_settings_controls(hwnd, state);
                    }
                    return LRESULT(0);
                }

                if id == IDC_BTN_CANCEL {
                    state.capture_target = None;
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    return LRESULT(0);
                }

                if id == IDC_BTN_SAVE {
                    state.capture_target = None;

                    let new_snip = state.draft_hotkey;
                    let new_rec = state.draft_record_hotkey;

                    let has_mod = |hk: HotkeyConfig| hk.ctrl || hk.alt || hk.shift || hk.win;
                    if !has_mod(new_snip) || !has_mod(new_rec) {
                        let msg_txt = to_wide_null(
                            "Для обоих хоткеев нужна комбинация хотя бы с одним модификатором (Ctrl, Alt, Shift или Win).",
                        );
                        let _ = MessageBoxW(
                            hwnd,
                            PCWSTR(msg_txt.as_ptr()),
                            w!("Dark Unity Screen Recorder"),
                            MB_OK | MB_ICONERROR,
                        );
                        return LRESULT(0);
                    }

                    if new_snip == new_rec {
                        let _ = MessageBoxW(
                            hwnd,
                            w!("Хоткеи скриншота и записи экрана должны различаться."),
                            w!("Dark Unity Screen Recorder"),
                            MB_OK | MB_ICONERROR,
                        );
                        return LRESULT(0);
                    }

                    let fps_idx = GetDlgItem(hwnd, IDC_CMB_FPS as i32)
                        .map(|h| SendMessageW(h, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize)
                        .unwrap_or(1)
                        .min(FPS_OPTIONS.len() - 1);
                    let br_idx = GetDlgItem(hwnd, IDC_CMB_BITRATE as i32)
                        .map(|h| SendMessageW(h, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize)
                        .unwrap_or(2)
                        .min(BITRATE_OPTIONS.len() - 1);
                    let q_idx = GetDlgItem(hwnd, IDC_CMB_QUALITY as i32)
                        .map(|h| SendMessageW(h, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as i32)
                        .unwrap_or(0);

                    let cd_idx = GetDlgItem(hwnd, IDC_CMB_COUNTDOWN as i32)
                        .map(|h| SendMessageW(h, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize)
                        .unwrap_or(1)
                        .min(COUNTDOWN_OPTIONS.len() - 1);

                    let new_video = VideoConfig {
                        fps: FPS_OPTIONS[fps_idx],
                        bitrate_mbps: BITRATE_OPTIONS[br_idx],
                        quality: VideoQuality::from_index(q_idx),
                        countdown_sec: COUNTDOWN_OPTIONS[cd_idx],
                    };
                    let new_dir = state.draft_output_dir.clone();
                    let autostart_checked = GetDlgItem(hwnd, IDC_CHK_AUTOSTART as i32)
                        .map(|h| {
                            SendMessageW(h, windows::Win32::UI::WindowsAndMessaging::BM_GETCHECK, WPARAM(0), LPARAM(0)).0 != 0
                        })
                        .unwrap_or(false);

                    match apply_hotkeys(state, new_snip, new_rec) {
                        Ok(()) => match save_app_config(new_snip, new_rec, new_video, &new_dir) {
                            Ok(()) => {
                                let _ = set_autostart_enabled(autostart_checked);
                                state.video_cfg = new_video;
                                state.output_dir = new_dir;
                                let msg_txt = to_wide_null(&format!(
                                    "Настройки сохранены!\nСкриншот: {}\nЗапись: {}\nОтсчёт: {} сек\nПапка: {}",
                                    new_snip.format_human(),
                                    new_rec.format_human(),
                                    new_video.countdown_sec,
                                    state.output_dir.display()
                                ));
                                let _ = MessageBoxW(
                                    hwnd,
                                    PCWSTR(msg_txt.as_ptr()),
                                    w!("Dark Unity Screen Recorder"),
                                    MB_OK | MB_ICONINFORMATION,
                                );
                                let _ = ShowWindow(hwnd, SW_HIDE);
                            }
                            Err(e) => {
                                let msg_txt =
                                    to_wide_null(&format!("Ошибка сохранения настроек:\n{}", e));
                                let _ = MessageBoxW(
                                    hwnd,
                                    PCWSTR(msg_txt.as_ptr()),
                                    w!("Dark Unity Screen Recorder"),
                                    MB_OK | MB_ICONERROR,
                                );
                            }
                        },
                        Err(e) => {
                            let msg_txt = to_wide_null(&format!(
                                "Не удалось зарегистрировать хоткеи:\n{}\n\nВозможно, комбинация уже занята.",
                                e
                            ));
                            let _ = MessageBoxW(
                                hwnd,
                                PCWSTR(msg_txt.as_ptr()),
                                w!("Dark Unity Screen Recorder"),
                                MB_OK | MB_ICONERROR,
                            );
                        }
                    }

                    return LRESULT(0);
                }
            }

            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            if !state_ptr.is_null() {
                (*state_ptr).capture_target = None;
            }
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn show_tray_menu(hwnd: HWND, state: &AppState) {
    unsafe {
        let hmenu: HMENU = CreatePopupMenu().unwrap();
        let snip_label = to_wide_null(&format!("Снимок ({})", state.hotkey.format_human()));
        let mut idx = 0;
        let _ = InsertMenuW(
            hmenu,
            idx,
            MF_BYPOSITION | MF_STRING,
            CMD_SNIP,
            PCWSTR(snip_label.as_ptr()),
        );
        idx += 1;
        if state.recording_region {
            let _ = InsertMenuW(
                hmenu,
                idx,
                MF_BYPOSITION | MF_STRING,
                CMD_STOP_REC,
                w!("Завершить запись"),
            );
            idx += 1;
        }
        let _ = InsertMenuW(
            hmenu,
            idx,
            MF_BYPOSITION | MF_STRING,
            CMD_SETTINGS,
            w!("Настройки..."),
        );
        idx += 1;
        let _ = InsertMenuW(hmenu, idx, MF_BYPOSITION | MF_SEPARATOR, 0, None);
        idx += 1;
        let _ = InsertMenuW(hmenu, idx, MF_BYPOSITION | MF_STRING, CMD_EXIT, w!("Выход"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = DestroyMenu(hmenu);
    }
}

unsafe extern "system" fn tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = STATE_PTR.load(Ordering::SeqCst);
    match msg {
        WM_HOTKEY => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                let hk_id = wparam.0 as i32;
                if hk_id == HOTKEY_PRTSCN || hk_id == HOTKEY_CUSTOM_SNIP {
                    if !state.active.load(Ordering::SeqCst) {
                        begin_snip(state);
                    }
                } else if hk_id == HOTKEY_RECORD {
                    if state.recording_region {
                        stop_recording(state, true);
                    } else if !state.active.load(Ordering::SeqCst) {
                        begin_snip(state);
                        show_record_source_menu(state);
                    } else {
                        show_record_source_menu(state);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TOAST_TIMER_ID && !state_ptr.is_null() {
                hide_tray_toast(&mut *state_ptr);
                return LRESULT(0);
            }
            if wparam.0 == COUNTDOWN_TIMER_ID && !state_ptr.is_null() {
                let state = &mut *state_ptr;
                if let Some(mut pending) = state.pending_recording.take() {
                    if pending.remaining_sec > 1 {
                        pending.remaining_sec -= 1;
                        let rect = pending.rect;
                        let rem = pending.remaining_sec;
                        state.pending_recording = Some(pending);
                        show_countdown_overlay(state, rect, rem);
                    } else {
                        let rect = pending.rect;
                        start_recording_now(state, rect);
                    }
                } else {
                    hide_countdown_overlay(state);
                }
            }
            LRESULT(0)
        }
        WM_TRAYICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP && !state_ptr.is_null() {
                show_tray_menu(hwnd, &*state_ptr);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = (wparam.0 & 0xFFFF) as usize;
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                match cmd {
                    CMD_SNIP => {
                        thread::sleep(Duration::from_millis(120));
                        begin_snip(state);
                    }
                    CMD_STOP_REC => {
                        stop_recording(state, true);
                    }
                    CMD_SETTINGS => {
                        open_settings_window(state);
                    }
                    CMD_EXIT => {
                        stop_recording(state, false);
                        let _ = PostQuitMessage(0);
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let hinstance = GetModuleHandleW(None)?;
        let cross_cursor = LoadCursorW(None, IDC_CROSS)?;

        let tray_cls = w!("DarkUnityTrayWnd");
        let wc_tray = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(tray_wndproc),
            hInstance: hinstance.into(),
            lpszClassName: tray_cls,
            ..zeroed()
        };
        RegisterClassExW(&wc_tray);

        let overlay_cls = w!("DarkUnityOverlayWnd");
        let wc_overlay = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinstance.into(),
            hCursor: cross_cursor,
            lpszClassName: overlay_cls,
            ..zeroed()
        };
        RegisterClassExW(&wc_overlay);

        let tray_hwnd = CreateWindowExW(
            Default::default(),
            tray_cls,
            w!("DarkUnityTray"),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        )?;

        let virt_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let virt_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let virt_w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let virt_h = GetSystemMetrics(SM_CYVIRTUALSCREEN);

        let overlay_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            overlay_cls,
            w!("DarkUnityOverlay"),
            WS_POPUP,
            virt_x,
            virt_y,
            virt_w,
            virt_h,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        )?;
        let _ = SetLayeredWindowAttributes(overlay_hwnd, COLORREF(0), 255, LWA_ALPHA);

        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = tray_hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAYICON;
        let hicon = LoadIconW(hinstance, w!("IDR_MAINFRAME"))
            .or_else(|_| LoadIconW(hinstance, PCWSTR(1 as *const u16)))
            .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());
        nid.hIcon = hicon;

        let initial_cfg = load_app_config();
        let tip = format!(
            "Dark Unity Screen Recorder — снимок: {} | запись: {}",
            initial_cfg.snip_hotkey.format_human(),
            initial_cfg.record_hotkey.format_human()
        );
        for (i, ch) in tip.encode_utf16().take(127).enumerate() {
            nid.szTip[i] = ch;
        }
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);

        let state = Box::new(AppState {
            tray_hwnd,
            overlay_hwnd,
            settings_hwnd: HWND::default(),
            hud_hwnd: HWND::default(),
            border_hwnd: HWND::default(),
            countdown_hwnd: HWND::default(),
            toast_hwnd: HWND::default(),
            toast_text: String::new(),
            pending_recording: None,
            output_dir: initial_cfg.output_dir.clone(),
            draft_output_dir: initial_cfg.output_dir,
            virt_x,
            virt_y,
            virt_w,
            virt_h,
            frame: None,
            pending_new_sel: false,
            dragging_sel: false,
            drawing_ann: false,
            start_pt: POINT::default(),
            curr_pt: POINT::default(),
            selection: None,
            recording_region: false,
            recording: None,
            tool: Tool::None,
            color_idx: 0,
            annotations: Vec::new(),
            draft_ann: None,
            typing_pos: None,
            typing_buf: String::new(),
            buttons: Vec::new(),
            tools_rect: None,
            actions_rect: None,
            active: AtomicBool::new(false),
            hotkey: initial_cfg.snip_hotkey,
            draft_hotkey: initial_cfg.snip_hotkey,
            record_hotkey: initial_cfg.record_hotkey,
            draft_record_hotkey: initial_cfg.record_hotkey,
            video_cfg: initial_cfg.video,
            capture_target: None,
            settings_font: zeroed(),
            settings_font_bold: zeroed(),
            settings_bg_brush: zeroed(),
            settings_card_brush: zeroed(),
            settings_input_brush: zeroed(),
            custom_hotkey_registered: false,
            record_hotkey_registered: false,
            nid,
        });
        let state_ptr = Box::into_raw(state);
        STATE_PTR.store(state_ptr, Ordering::SeqCst);

        let _ = RegisterHotKey(
            tray_hwnd,
            HOTKEY_PRTSCN,
            HOT_KEY_MODIFIERS(0),
            VK_SNAPSHOT.0 as u32,
        );
        let _ = apply_hotkeys(
            &mut *state_ptr,
            initial_cfg.snip_hotkey,
            initial_cfg.record_hotkey,
        );
        show_tray_toast(&mut *state_ptr, pick_startup_toast(), 1800);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let state_ref = &mut *state_ptr;
        stop_recording(state_ref, false);
        if state_ref.record_hotkey_registered {
            let _ = UnregisterHotKey(tray_hwnd, HOTKEY_RECORD);
        }
        if state_ref.custom_hotkey_registered {
            let _ = UnregisterHotKey(tray_hwnd, HOTKEY_CUSTOM_SNIP);
        }
        let _ = UnregisterHotKey(tray_hwnd, HOTKEY_PRTSCN);
        hide_tray_toast(state_ref);
        hide_countdown_overlay(state_ref);
        hide_recording_border(state_ref);
        if state_ref.toast_hwnd != HWND::default() {
            let _ = DestroyWindow(state_ref.toast_hwnd);
        }
        if state_ref.countdown_hwnd != HWND::default() {
            let _ = DestroyWindow(state_ref.countdown_hwnd);
        }
        if state_ref.border_hwnd != HWND::default() {
            let _ = DestroyWindow(state_ref.border_hwnd);
        }
        if state_ref.hud_hwnd != HWND::default() {
            let _ = DestroyWindow(state_ref.hud_hwnd);
        }
        if state_ref.settings_hwnd != HWND::default() {
            let _ = DestroyWindow(state_ref.settings_hwnd);
        }
        if !state_ref.settings_font.is_invalid() {
            let _ = DeleteObject(state_ref.settings_font);
        }
        if !state_ref.settings_font_bold.is_invalid() {
            let _ = DeleteObject(state_ref.settings_font_bold);
        }
        if !state_ref.settings_bg_brush.is_invalid() {
            let _ = DeleteObject(state_ref.settings_bg_brush);
        }
        if !state_ref.settings_card_brush.is_invalid() {
            let _ = DeleteObject(state_ref.settings_card_brush);
        }
        if !state_ref.settings_input_brush.is_invalid() {
            let _ = DeleteObject(state_ref.settings_input_brush);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &state_ref.nid);

        drop(Box::from_raw(state_ptr));
        STATE_PTR.store(null_mut(), Ordering::SeqCst);
    }
    Ok(())
}
