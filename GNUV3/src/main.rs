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
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
mod audio;
mod extras;
mod fps;
mod ui;
mod recorder;
mod render;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ,
    RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
};
use windows::Win32::Foundation::{
    COLORREF, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    MonitorFromRect,
    MONITOR_DEFAULTTOPRIMARY,
    AlphaBlend, BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
    CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint,
    CombineRgn, CreateRectRgn, FillRect, GetDC, GetDIBits, GetStockObject,
    HRGN, IntersectClipRect, RGN_DIFF, SetWindowRgn,
    InvalidateRect, LineTo, MoveToEx, Polygon, Rectangle, ReleaseDC, SelectClipRgn, SelectObject,
    SetBkColor, SetBkMode, SetTextColor, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, CAPTUREBLT, DT_CENTER, HALFTONE, SetStretchBltMode, StretchBlt, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_LEFT, DT_NOCLIP, DT_SINGLELINE,
    DT_VCENTER, HBRUSH, HDC, HOLLOW_BRUSH, OUT_DEFAULT_PRECIS, PS_DASH, PS_SOLID, SRCCOPY,
    TRANSPARENT,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey,
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_A,
    VK_C, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_R, VK_RETURN, VK_S, VK_SHIFT, VK_SNAPSHOT, VK_Z,
};
use windows::Win32::UI::Shell::{
    SHBrowseForFolderW, ShellExecuteW, Shell_NotifyIconW, BROWSEINFOW, NOTIFYICONDATAW, NIF_ICON, NIF_MESSAGE,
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
    InsertMenuW, KillTimer, LoadCursorW, LoadIconW, MessageBoxW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer,
    SetWindowDisplayAffinity, SetWindowPos, SetWindowTextW, ShowWindow,
    TrackPopupMenu,
    TranslateMessage, WindowFromPoint, BN_CLICKED, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL,
    CB_SETCURSEL, CS_HREDRAW, CS_VREDRAW, GA_ROOT, HMENU, HWND_TOPMOST, IDC_ARROW, IDC_CROSS,
    IDI_APPLICATION, LWA_ALPHA, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MF_BYPOSITION,
    MF_SEPARATOR, MF_STRING, MF_CHECKED, MB_YESNO, IDYES, WM_MOUSEWHEEL, WM_SETCURSOR, PostMessageW, SetCursor, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, MSG, SET_WINDOW_POS_FLAGS, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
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
const HOTKEY_FPS: i32 = 4;
const CMD_FPS: usize = 1005;
const HOTKEY_REPLAY: i32 = 5;
const HOTKEY_REPLAY_SAVE: i32 = 6;
const CMD_SYSTEM_AUDIO: usize = 1006;
const CMD_MIC: usize = 1007;
const CMD_REPLAY: usize = 1008;
const CMD_REPLAY_SAVE: usize = 1009;
const CMD_REPLAY_LEN: usize = 1010; // 1010..=1012
const WM_SAVED: u32 = WM_APP + 2;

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
const HUD_BTN_MIC: isize = 4003;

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
    BlurBrush,
    BlurRect,
    Pixelate,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Text,
    Fill,
    Number,
    Picker,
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
        size: i32,
    },
    Fill {
        rect: RECT,
        color: COLORREF,
    },
    Number {
        pos: POINT,
        n: usize,
        color: COLORREF,
        radius: i32,
    },
    BlurRect {
        rect: RECT,
        level: i32,
    },
    BlurStroke {
        points: Vec<POINT>,
        width: i32,
        level: i32,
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
    Size(usize),
    Undo,
    Redo,
    Mic,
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
    live: Arc<std::sync::OnceLock<Instant>>,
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

/// Сюда Диспетчер задач пишет, что пользователь отключил программу в «Автозагрузке».
const APPROVED_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

fn read_hkcu(key: &str, flags: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (key, name) = (to_wide_null(key), to_wide_null(APP_RUN_NAME));
    let mut buf = vec![0u8; 2048];
    let mut len = buf.len() as u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            flags,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    res.is_ok().then(|| {
        buf.truncate(len as usize);
        buf
    })
}

fn delete_hkcu(key: &str) -> Result<()> {
    let (key, name) = (to_wide_null(key), to_wide_null(APP_RUN_NAME));
    let res = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr())) };
    // «Не найдено» — значит, удалять и так нечего.
    if res.is_ok() || res == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(anyhow!("ошибка реестра {}", res.0))
    }
}

/// Галочка стоит, только если Windows действительно запустит именно этот файл.
fn is_autostart_enabled() -> bool {
    let Some(raw) = read_hkcu(RUN_KEY_PATH, RRF_RT_REG_SZ) else { return false };
    let wide: Vec<u16> = raw
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    let same_file = current_exe_quoted()
        .is_some_and(|exe| exe.to_lowercase() == String::from_utf16_lossy(&wide).to_lowercase());
    // Нечётный первый байт — отключено в Диспетчере задач.
    let disabled = read_hkcu(APPROVED_KEY_PATH, RRF_RT_REG_BINARY)
        .is_some_and(|v| v.first().is_some_and(|b| b & 1 == 1));
    same_file && !disabled
}

fn set_autostart_enabled(enable: bool) -> Result<()> {
    if !enable {
        return delete_hkcu(RUN_KEY_PATH);
    }
    let exe = current_exe_quoted().ok_or_else(|| anyhow!("не удалось определить путь к программе"))?;
    let (key, name, data) = (to_wide_null(RUN_KEY_PATH), to_wide_null(APP_RUN_NAME), to_wide_null(&exe));
    let res = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
    };
    if !res.is_ok() {
        return Err(anyhow!("ошибка реестра {}", res.0));
    }
    // Снимаем отметку «отключено», если она осталась от Диспетчера задач.
    delete_hkcu(APPROVED_KEY_PATH)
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
    /// Запись, уже запущенная во время отсчёта.
    prepared: Option<RecordingSession>,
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
    size_idx: usize,
    text_size: i32,
    font_popup: Option<RECT>,
    redo: Vec<Annotation>,
    custom_color: Option<COLORREF>,
    prev_tool: Tool,
    hover: Option<usize>,
    /// (какие края тянем, исходное выделение, точка нажатия)
    grab: Option<(u8, RECT, POINT)>,
    ui_scale: f32,
    hud_scale: f32,
    extras: extras::Extras,
    replay: Option<recorder::Replay>,
    /// Повтор нужно вернуть после обычной записи.
    replay_suspended: bool,
    open_after_save: bool,
    canvas: Option<render::Canvas>,
    record_after_select: bool,
    quick_record: bool,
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

        let k = ui::scale_for(work_area);
        let w = ui::sc(260, k);
        let h = ui::sc(46, k);
        let margin = ui::sc(14, k);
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
            let k = ((r.bottom - r.top) as f32 / 46.0).max(1.0);
            let (w, h) = (260, 46);
            ui::begin(hdc, k);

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

            ui::end(hdc);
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

        let rop = windows::Win32::Graphics::Gdi::ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0);
        let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, rop).is_ok();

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
            let head = 9.0 + width as f64 * 1.6;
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

fn render_composite_bgra(state: &mut AppState, sel: RECT) -> Result<(i32, i32, Vec<u8>)> {
    let canvas = state.canvas.as_mut().ok_or_else(|| anyhow!("No frame"))?;
    let r = render::intersect(sel, render::full_rect(canvas.w, canvas.h));
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return Err(anyhow!("Empty selection"));
    }
    let stride = canvas.w as usize * 4;
    let px = canvas.base.pixels();
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for y in r.top..r.bottom {
        let a = y as usize * stride + r.left as usize * 4;
        out.extend_from_slice(&px[a..a + w as usize * 4]);
    }
    Ok((w, h, out))
}

fn copy_composite_to_clipboard(state: &mut AppState, sel: RECT) -> Result<()> {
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

        // Буфер обмена бывает кратко занят другой программой.
        let mut opened = false;
        for _ in 0..20 {
            if OpenClipboard(state.overlay_hwnd).is_ok() {
                opened = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        if !opened {
            let _ = windows::Win32::Foundation::GlobalFree(hmem);
            return Err(anyhow!("Clipboard busy"));
        }
        EmptyClipboard()?;
        let res = SetClipboardData(CF_DIB_ID, HANDLE(hmem.0));
        let _ = CloseClipboard();

        if res.is_err() {
            let _ = windows::Win32::Foundation::GlobalFree(hmem);
            return Err(anyhow!("SetClipboardData failed"));
        }
    }
    Ok(())
}

fn save_composite_png(state: &mut AppState, sel: RECT) -> Result<PathBuf> {
    let (w, h, bgra) = render_composite_bgra(state, sel)?;
    let dir = screenshots_dir();
    fs::create_dir_all(&dir)?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let path = dir.join(format!("snip_{}.png", ts));

    let out = path.clone();
    recorder::PENDING.fetch_add(1, Ordering::SeqCst);
    thread::spawn(move || {
        let write = || -> Result<()> {
            let mut rgba = bgra;
            for px in rgba.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 255;
            }
            let file = File::create(&out)?;
            let mut encoder = png::Encoder::new(BufWriter::new(file), w as u32, h as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(&rgba)?;
            Ok(())
        };
        if write().is_err() {
            LAST_ERR.store(2, Ordering::Relaxed);
        }
        recorder::PENDING.fetch_sub(1, Ordering::SeqCst);
    });
    Ok(path)
}

fn refresh_metrics(state: &mut AppState) {
    unsafe {
        state.virt_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        state.virt_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        state.virt_w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        state.virt_h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    }
}

fn rebuild_canvas(state: &mut AppState) {
    if let (Some(c), Some(f)) = (state.canvas.as_mut(), state.frame.as_ref()) {
        c.rebuild(f, &state.annotations);
    }
}

fn begin_snip(state: &mut AppState) {
    // Разрешение могло измениться после запуска (игры), поэтому читаем заново.
    refresh_metrics(state);
    let frame = match capture_virtual_screen(state.virt_x, state.virt_y, state.virt_w, state.virt_h)
    {
        Ok(f) => f,
        Err(_) => return,
    };
    state.canvas = render::Canvas::new(&frame);
    if state.canvas.is_none() {
        return;
    }
    state.frame = Some(frame);
    state.font_popup = None;
    state.redo.clear();
    state.hover = None;
    state.grab = None;
    state.record_after_select = false;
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
        let _ = SetFocus(state.overlay_hwnd);
        let _ = InvalidateRect(state.overlay_hwnd, None, false);
        let _ = windows::Win32::Graphics::Gdi::UpdateWindow(state.overlay_hwnd);
    }
}

fn end_snip(state: &mut AppState) {
    state.pending_new_sel = false;
    state.dragging_sel = false;
    state.drawing_ann = false;
    state.selection = None;
    state.frame = None;
    state.canvas = None;
    state.redo.clear();
    state.grab = None;
    state.hover = None;
    state.font_popup = None;
    state.record_after_select = false;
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

fn current_color(state: &AppState) -> COLORREF {
    state.custom_color.unwrap_or(PALETTE[state.color_idx])
}

fn commit_typing(state: &mut AppState) {
    if let Some(pos) = state.typing_pos.take() {
        let txt = std::mem::take(&mut state.typing_buf);
        if !txt.trim().is_empty() {
            state.annotations.push(Annotation::Text {
                pos,
                text: txt,
                color: current_color(state),
                size: state.text_size,
            });
            state.redo.clear();
            rebuild_canvas(state);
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
        Tool::BlurBrush,
        Tool::BlurRect,
        Tool::Pixelate,
        Tool::Fill,
        Tool::Line,
        Tool::Arrow,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Text,
        Tool::Number,
        Tool::Picker,
    ];
    let colors_w = (PALETTE.len() as i32) * 15 + 6;
    let sizes_w = render::SIZE_COUNT as i32 * 19 + 3;
    let tools_w = pad * 2 + (tools.len() as i32) * (btn_sz + gap) + colors_w + sizes_w + 2 * (btn_sz + gap);
    let bar_h = pad * 2 + btn_sz;

    let actions_count = 5;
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
    for idx in 0..render::SIZE_COUNT {
        btns.push(UiButton {
            rect: RECT { left: x, top: y, right: x + 18, bottom: y + btn_sz },
            kind: UiButtonKind::Size(idx),
        });
        x += 19;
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
    x += btn_sz + gap;
    btns.push(UiButton {
        rect: RECT { left: x, top: y, right: x + btn_sz, bottom: y + btn_sz },
        kind: UiButtonKind::Redo,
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
        UiButtonKind::Mic,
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

/// Значок из системного шрифта Segoe MDL2 Assets (есть в Windows 10 и 11), со сглаживанием.
unsafe fn draw_glyph(hdc: HDC, r: RECT, glyph: u16, color: COLORREF) {
    let font = CreateFontW(
        -16, 0, 0, 0, 400, 0, 0, 0,
        DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, 0,
        4, // ANTIALIASED_QUALITY
        0, w!("Segoe MDL2 Assets"),
    );
    let old = SelectObject(hdc, font);
    SetBkMode(hdc, TRANSPARENT);
    SetTextColor(hdc, color);
    let mut text = [glyph];
    let mut rc = r;
    let _ = DrawTextW(hdc, &mut text, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(hdc, old);
    let _ = DeleteObject(font);
}

/// Линия и стрелка: рисуем в 4 раза крупнее и уменьшаем, чтобы не было «лесенки».
unsafe fn draw_smooth_line(hdc: HDC, r: RECT, arrow: bool, fg: COLORREF, bg: COLORREF) {
    const K: i32 = 4;
    let (w, h) = (r.right - r.left - 2, r.bottom - r.top - 2);
    let tmp = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, w * K, h * K);
    let old = SelectObject(tmp, bmp);
    let br = CreateSolidBrush(bg);
    FillRect(tmp, &render::full_rect(w * K, h * K), br);
    let _ = DeleteObject(br);
    let pen = CreatePen(PS_SOLID, 2 * K, fg);
    let fill = CreateSolidBrush(fg);
    let old_pen = SelectObject(tmp, pen);
    let old_br = SelectObject(tmp, fill);
    let a = POINT { x: 5 * K, y: h * K - 5 * K };
    let b = POINT { x: w * K - 5 * K, y: 5 * K };
    let _ = MoveToEx(tmp, a.x, a.y, None);
    let _ = LineTo(tmp, b.x, b.y);
    if arrow {
        let head = [b, POINT { x: b.x - 9 * K, y: b.y + K }, POINT { x: b.x - K, y: b.y + 9 * K }];
        let _ = Polygon(tmp, &head);
    }
    SetStretchBltMode(hdc, HALFTONE);
    let _ = StretchBlt(hdc, r.left + 1, r.top + 1, w, h, tmp, 0, 0, w * K, h * K, SRCCOPY);
    SelectObject(tmp, old_br);
    SelectObject(tmp, old_pen);
    SelectObject(tmp, old);
    let _ = DeleteObject(fill);
    let _ = DeleteObject(pen);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(tmp);
}

/// Мозаика 4×4 из разных оттенков.
unsafe fn draw_mosaic(hdc: HDC, r: RECT) {
    const SHADES: [u8; 16] = [235, 110, 190, 80, 140, 220, 95, 170, 200, 75, 240, 120, 90, 160, 130, 210];
    for (n, v) in SHADES.iter().enumerate() {
        let x = r.left + 5 + (n as i32 % 4) * 4;
        let y = r.top + 5 + (n as i32 / 4) * 4;
        let br = CreateSolidBrush(rgb(*v, *v, v.saturating_add(10)));
        FillRect(hdc, &RECT { left: x, top: y, right: x + 4, bottom: y + 4 }, br);
        let _ = DeleteObject(br);
    }
}

fn draw_lightshot_icon(hdc: HDC, r: RECT, kind: UiButtonKind, active: bool, recording: bool) {
    let fg = if active { rgb(255, 255, 255) } else { rgb(218, 222, 228) };
    let bg = if active { rgb(0, 122, 204) } else { rgb(28, 30, 34) };
    unsafe {
        let (glyph, color) = match kind {
            UiButtonKind::Tool(Tool::Pen) => (0xE70F, fg),
            UiButtonKind::Tool(Tool::Marker) => (0xE7E6, rgb(250, 204, 21)),
            UiButtonKind::Tool(Tool::BlurBrush) => (0xEB42, fg), // капля
            UiButtonKind::Tool(Tool::BlurRect) => {
                // Пунктирная область с каплей внутри
                let pen = CreatePen(PS_DASH, 1, fg);
                let old_pen = SelectObject(hdc, pen);
                let old_br = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
                SetBkMode(hdc, TRANSPARENT);
                let _ = Rectangle(hdc, r.left + 3, r.top + 3, r.right - 3, r.bottom - 3);
                SelectObject(hdc, old_br);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(pen);
                let font_rect = render::inflate(r, -4);
                draw_glyph(hdc, font_rect, 0xEB42, rgb(125, 211, 252));
                return;
            }
            UiButtonKind::Tool(Tool::Pixelate) => return draw_mosaic(hdc, r),
            UiButtonKind::Tool(Tool::Line) => return draw_smooth_line(hdc, r, false, fg, bg),
            UiButtonKind::Tool(Tool::Arrow) => return draw_smooth_line(hdc, r, true, fg, bg),
            UiButtonKind::Tool(Tool::Rect) => (0xE739, fg),
            UiButtonKind::Tool(Tool::Ellipse) => (0xEA3A, fg),
            UiButtonKind::Tool(Tool::Text) => (0xE8D2, fg),
            UiButtonKind::Undo => (0xE7A7, fg),
            UiButtonKind::Redo => (0xE7A6, fg),
            UiButtonKind::Mic => (0xE720, fg),
            UiButtonKind::Tool(Tool::Picker) => (0xEF3C, fg),
            UiButtonKind::Tool(Tool::Fill) => {
                let br = CreateSolidBrush(fg);
                FillRect(hdc, &render::inflate(r, -7), br);
                let _ = DeleteObject(br);
                return;
            }
            UiButtonKind::Tool(Tool::Number) => {
                let pen = CreatePen(PS_SOLID, 1, fg);
                let old_pen = SelectObject(hdc, pen);
                let old_br = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
                let _ = Ellipse(hdc, r.left + 4, r.top + 4, r.right - 4, r.bottom - 4);
                SelectObject(hdc, old_br);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(pen);
                render::draw_text(hdc, POINT { x: r.left + 10, y: r.top + 5 }, "1", fg, 14);
                return;
            }
            UiButtonKind::RecordRegion if recording => (0xE71A, rgb(255, 255, 255)),
            UiButtonKind::RecordRegion => (0xE7C8, rgb(239, 68, 68)),
            UiButtonKind::SavePng => (0xE74E, rgb(125, 211, 252)),
            UiButtonKind::CopyClipboard => (0xE8C8, rgb(134, 239, 172)),
            UiButtonKind::Close => (0xE711, rgb(248, 113, 113)),
            _ => return,
        };
        draw_glyph(hdc, r, glyph, color);
    }
}

const FONT_SIZES: [i32; 9] = [14, 16, 20, 24, 28, 38, 52, 64, 80];
const FONT_CELL: i32 = 30;

/// Ряд размеров под кнопкой «Текст» (или над ней, если снизу нет места).
fn font_popup_rect(button: RECT, screen_w: i32, screen_h: i32) -> RECT {
    let (w, h) = (FONT_SIZES.len() as i32 * FONT_CELL + 8, 34);
    let y = if button.bottom + 6 + h <= screen_h - 4 { button.bottom + 6 } else { button.top - 6 - h };
    let (x, y) = clamp_box_to_screen((button.left + button.right - w) / 2, y, w, h, screen_w, screen_h);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

fn font_at(popup: RECT, p: POINT) -> Option<i32> {
    let i = (p.x - popup.left - 4).div_euclid(FONT_CELL);
    usize::try_from(i).ok().and_then(|i| FONT_SIZES.get(i).copied())
}

fn draw_font_popup(hdc: HDC, popup: RECT, current: i32) {
    unsafe {
        let bg = CreateSolidBrush(rgb(28, 30, 34));
        let active = CreateSolidBrush(rgb(0, 122, 204));
        let border = CreateSolidBrush(rgb(75, 80, 90));
        FillRect(hdc, &popup, border);
        FillRect(hdc, &render::inflate(popup, -1), bg);
        for (i, size) in FONT_SIZES.iter().enumerate() {
            let x = popup.left + 4 + i as i32 * FONT_CELL;
            if *size == current {
                let cell = RECT { left: x + 1, top: popup.top + 4, right: x + FONT_CELL - 1, bottom: popup.bottom - 4 };
                FillRect(hdc, &cell, active);
            }
            let pos = POINT { x: x + 7, y: popup.top + 7 };
            render::draw_text(hdc, pos, &size.to_string(), rgb(235, 238, 242), 15);
        }
        let _ = DeleteObject(border);
        let _ = DeleteObject(active);
        let _ = DeleteObject(bg);
    }
}

/// Открывает список при наведении на «Текст» и закрывает, когда курсор уходит.
fn hover_font_popup(hwnd: HWND, state: &mut AppState, p: POINT) {
    let k = state.ui_scale;
    let p = ui::unscale(p, k);
    let hover = state.buttons.iter().position(|b| point_in_rect(p, b.rect));
    if hover != state.hover {
        state.hover = hover;
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
    let Some(button) = state
        .buttons
        .iter()
        .find(|b| matches!(b.kind, UiButtonKind::Tool(Tool::Text)))
        .map(|b| b.rect)
    else {
        return;
    };
    let popup = font_popup_rect(button, (state.virt_w as f32 / k) as i32, (state.virt_h as f32 / k) as i32);
    let keep = render::inflate(render::union(button, popup), 4);
    let open = if state.font_popup.is_some() { point_in_rect(p, keep) } else { point_in_rect(p, button) };
    if open != state.font_popup.is_some() {
        state.font_popup = open.then_some(popup);
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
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
                        if idx == state.color_idx && state.custom_color.is_none() {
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
                UiButtonKind::Size(idx) => {
                    let active = idx == state.size_idx;
                    SelectObject(hdc, if active { active_bg } else { panel_bg });
                    SelectObject(hdc, border_pen);
                    let _ = Rectangle(hdc, b.rect.left, b.rect.top, b.rect.right, b.rect.bottom);
                    let dot = CreateSolidBrush(rgb(235, 238, 242));
                    SelectObject(hdc, dot);
                    let (cx, cy, d) = (b.rect.left + 9, (b.rect.top + b.rect.bottom) / 2, 4 + idx as i32 * 2);
                    let _ = Ellipse(hdc, cx - d / 2, cy - d / 2, cx + (d + 1) / 2, cy + (d + 1) / 2);
                    SelectObject(hdc, panel_bg);
                    let _ = DeleteObject(dot);
                }
                UiButtonKind::RecordRegion => {
                    let active = state.recording_region;
                    SelectObject(hdc, if active { rec_bg } else { panel_bg });
                    SelectObject(hdc, border_pen);
                    let _ = Rectangle(hdc, b.rect.left, b.rect.top, b.rect.right, b.rect.bottom);
                    draw_lightshot_icon(hdc, b.rect, b.kind, active, active);
                }
                kind => {
                    let active = matches!(kind, UiButtonKind::Tool(t) if state.tool == t)
                        || (matches!(kind, UiButtonKind::Mic) && state.extras.mic);
                    SelectObject(hdc, if active { active_bg } else { panel_bg });
                    SelectObject(hdc, border_pen);
                    let _ = Rectangle(hdc, b.rect.left, b.rect.top, b.rect.right, b.rect.bottom);
                    draw_lightshot_icon(hdc, b.rect, kind, active, false);
                    // Выключенный микрофон перечёркнут.
                    if matches!(kind, UiButtonKind::Mic) && !state.extras.mic {
                        let pen = CreatePen(PS_SOLID, 2, rgb(239, 68, 68));
                        let old = SelectObject(hdc, pen);
                        let slash = [
                            POINT { x: b.rect.left + 6, y: b.rect.top + 5 },
                            POINT { x: b.rect.right - 6, y: b.rect.bottom - 5 },
                        ];
                        let _ = windows::Win32::Graphics::Gdi::Polyline(hdc, &slash);
                        SelectObject(hdc, old);
                        let _ = DeleteObject(pen);
                    }
                    // Полоска под пипеткой показывает взятый цвет.
                    if let (UiButtonKind::Tool(Tool::Picker), Some(c)) = (kind, state.custom_color) {
                        let br = CreateSolidBrush(c);
                        let bar = RECT { left: b.rect.left + 4, top: b.rect.bottom - 5, right: b.rect.right - 4, bottom: b.rect.bottom - 2 };
                        FillRect(hdc, &bar, br);
                        let _ = DeleteObject(br);
                    }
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

fn tooltip(kind: UiButtonKind) -> Option<&'static str> {
    Some(match kind {
        UiButtonKind::Tool(t) => match t {
            Tool::Pen => "Карандаш",
            Tool::Marker => "Маркер",
            Tool::BlurBrush => "Блюр кистью",
            Tool::BlurRect => "Блюр области",
            Tool::Pixelate => "Пикселизация",
            Tool::Fill => "Сплошная заливка (для паролей)",
            Tool::Line => "Линия",
            Tool::Arrow => "Стрелка",
            Tool::Rect => "Прямоугольник",
            Tool::Ellipse => "Эллипс",
            Tool::Text => "Текст",
            Tool::Number => "Нумерованная метка",
            Tool::Picker => "Пипетка",
            Tool::None => return None,
        },
        UiButtonKind::Color(_) => "Цвет",
        UiButtonKind::Size(_) => "Размер (колесо, [ ])",
        UiButtonKind::Undo => "Отменить (Ctrl+Z)",
        UiButtonKind::Redo => "Повторить (Ctrl+Y)",
        UiButtonKind::Mic => "Микрофон в записи (вкл/выкл)",
        UiButtonKind::RecordRegion => "Запись",
        UiButtonKind::SavePng => "Сохранить PNG (Ctrl+S)",
        UiButtonKind::CopyClipboard => "Копировать (Enter)",
        UiButtonKind::Close => "Закрыть (Esc)",
    })
}

fn draw_tooltip(hdc: HDC, button: RECT, text: &str, screen_w: i32) {
    unsafe {
        let font = render::make_font(14);
        let old = SelectObject(hdc, font);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = windows::Win32::Foundation::SIZE::default();
        let _ = windows::Win32::Graphics::Gdi::GetTextExtentPoint32W(hdc, &wide, &mut size);
        SelectObject(hdc, old);
        let _ = DeleteObject(font);
        let w = size.cx + 14;
        let x = button.left.min(screen_w - w - 4).max(4);
        let y = if button.top >= 32 { button.top - 30 } else { button.bottom + 8 };
        let br = CreateSolidBrush(rgb(12, 13, 16));
        FillRect(hdc, &RECT { left: x, top: y, right: x + w, bottom: y + 23 }, br);
        let _ = DeleteObject(br);
        render::draw_text(hdc, POINT { x: x + 7, y: y + 2 }, text, rgb(235, 238, 242), 14);
    }
}

const GRAB_MOVE: u8 = 16;

/// Биты краёв: 1 левый, 2 верхний, 4 правый, 8 нижний; 16 — перемещение.
fn grab_at(sel: RECT, p: POINT, m: i32) -> u8 {
    if !point_in_rect(p, render::inflate(sel, m)) {
        return 0;
    }
    let mut bits = 0;
    if (p.x - sel.left).abs() <= m {
        bits |= 1;
    } else if (p.x - sel.right).abs() <= m {
        bits |= 4;
    }
    if (p.y - sel.top).abs() <= m {
        bits |= 2;
    } else if (p.y - sel.bottom).abs() <= m {
        bits |= 8;
    }
    if bits == 0 { GRAB_MOVE } else { bits }
}

fn grabbed_rect(bits: u8, r: RECT, from: POINT, to: POINT, w: i32, h: i32) -> RECT {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    if bits == GRAB_MOVE {
        let dx = dx.clamp(-r.left, (w - r.right).max(-r.left));
        let dy = dy.clamp(-r.top, (h - r.bottom).max(-r.top));
        return RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy };
    }
    let mut n = r;
    if bits & 1 != 0 { n.left += dx; }
    if bits & 2 != 0 { n.top += dy; }
    if bits & 4 != 0 { n.right += dx; }
    if bits & 8 != 0 { n.bottom += dy; }
    let n = normalize_rect(POINT { x: n.left, y: n.top }, POINT { x: n.right, y: n.bottom });
    let n = render::intersect(n, render::full_rect(w, h));
    RECT { right: n.right.max(n.left + 4), bottom: n.bottom.max(n.top + 4), ..n }
}

/// Пересчитывает панели под выделение с учётом масштаба монитора.
fn place_bars(state: &mut AppState, sel: RECT) {
    let screen = RECT {
        left: state.virt_x + sel.left,
        top: state.virt_y + sel.top,
        right: state.virt_x + sel.right,
        bottom: state.virt_y + sel.bottom,
    };
    let k = ui::scale_for(screen);
    state.ui_scale = k;
    let logical = RECT {
        left: (sel.left as f32 / k) as i32,
        top: (sel.top as f32 / k) as i32,
        right: (sel.right as f32 / k) as i32,
        bottom: (sel.bottom as f32 / k) as i32,
    };
    let (btns, tr, ar) =
        build_lightshot_bars(logical, (state.virt_w as f32 / k) as i32, (state.virt_h as f32 / k) as i32);
    state.buttons = btns;
    state.tools_rect = Some(tr);
    state.actions_rect = Some(ar);
    state.font_popup = None;
    state.hover = None;
}

fn current_selection(state: &AppState) -> Option<RECT> {
    if state.dragging_sel {
        Some(drag_rect(state.start_pt, state.curr_pt))
    } else {
        state.selection
    }
}

/// Включает пиксель под курсором, иначе терялись крайние строка и столбец экрана.
fn drag_rect(a: POINT, b: POINT) -> RECT {
    let mut r = normalize_rect(a, b);
    r.right += 1;
    r.bottom += 1;
    r
}

/// Выделение вместе с рамкой и подписью размера.
fn selection_dirty(r: RECT) -> RECT {
    RECT { left: r.left - 2, top: r.top - 24, right: r.right.max(r.left + 110) + 2, bottom: r.bottom.max(24) + 2 }
}

fn paint_overlay(hwnd: HWND, state: &mut AppState) {
    unsafe {
        let mut ps: windows::Win32::Graphics::Gdi::PAINTSTRUCT = zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let dirty = ps.rcPaint;
        let sel_opt = current_selection(state);
        let Some(canvas) = state.canvas.as_mut() else {
            let _ = EndPaint(hwnd, &ps);
            return;
        };
        let back = canvas.back.dc;
        let blit = |dst: HDC, src: HDC, r: RECT| {
            if r.right > r.left && r.bottom > r.top {
                let _ = BitBlt(dst, r.left, r.top, r.right - r.left, r.bottom - r.top, src, r.left, r.top, SRCCOPY);
            }
        };
        let _ = IntersectClipRect(back, dirty.left, dirty.top, dirty.right, dirty.bottom);
        blit(back, canvas.dim.dc, dirty);

        if let Some(sel) = sel_opt {
            let sel = render::intersect(sel, render::full_rect(canvas.w, canvas.h));
            let (x0, y0, w, h) = (sel.left, sel.top, sel.right - sel.left, sel.bottom - sel.top);
            if w > 0 && h > 0 {
                let inner = render::intersect(sel, dirty);
                blit(back, canvas.base.dc, inner);
                let _ = IntersectClipRect(back, x0, y0, sel.right, sel.bottom);
                if let (Some(d), Some(f)) = (state.draft_ann.as_ref(), state.frame.as_ref()) {
                    canvas.draw_draft(f, d, inner);
                }
                if let Some(pos) = state.typing_pos {
                    let preview = format!("{}|", state.typing_buf);
                    render::draw_text(back, pos, &preview, current_color(state), state.text_size);
                }
                let _ = SelectClipRgn(back, HRGN(null_mut()));
                let _ = IntersectClipRect(back, dirty.left, dirty.top, dirty.right, dirty.bottom);

                let pen = CreatePen(PS_DASH, 1, rgb(255, 255, 255));
                let old_pen = SelectObject(back, pen);
                let old_brush = SelectObject(back, GetStockObject(HOLLOW_BRUSH));
                SetBkMode(back, TRANSPARENT);
                let _ = Rectangle(back, x0, y0, sel.right, sel.bottom);
                SelectObject(back, old_brush);
                SelectObject(back, old_pen);
                let _ = DeleteObject(pen);

                let rec = state.recording_region;
                let k = state.ui_scale;
                let pill = RECT {
                    left: x0,
                    top: (y0 - ui::sc(22, k)).max(2),
                    right: x0 + ui::sc(110, k),
                    bottom: (y0 - 2).max(ui::sc(22, k)),
                };
                let br = CreateSolidBrush(if rec { rgb(127, 29, 29) } else { rgb(24, 26, 30) });
                FillRect(back, &pill, br);
                let _ = DeleteObject(br);
                let label = format!("{}{}x{}", if rec { "REC " } else { "" }, w, h);
                render::draw_text(back, POINT { x: pill.left + ui::sc(5, k), y: pill.top + 1 }, &label, rgb(235, 238, 242), ui::sc(15, k));

                if !state.dragging_sel && state.grab.is_none() {
                    // Маркеры для изменения размера выделения
                    let m = ui::sc(4, k);
                    let white = CreateSolidBrush(rgb(255, 255, 255));
                    let (mx, my) = ((x0 + sel.right) / 2, (y0 + sel.bottom) / 2);
                    for (x, y) in [(x0, y0), (mx, y0), (sel.right, y0), (x0, my), (sel.right, my), (x0, sel.bottom), (mx, sel.bottom), (sel.right, sel.bottom)] {
                        FillRect(back, &RECT { left: x - m, top: y - m, right: x + m, bottom: y + m }, white);
                    }
                    let _ = DeleteObject(white);
                    ui::begin(back, k);
                    draw_bars_gdi(back, state);
                    let screen_w = (state.virt_w as f32 / k) as i32;
                    if let Some(popup) = state.font_popup {
                        draw_font_popup(back, popup, state.text_size);
                    } else if let Some(b) = state.hover.and_then(|i| state.buttons.get(i)) {
                        if let Some(text) = tooltip(b.kind) {
                            draw_tooltip(back, b.rect, text, screen_w);
                        }
                    }
                    ui::end(back);
                }
            }
        }
        let _ = SelectClipRgn(back, HRGN(null_mut()));
        blit(hdc, back, dirty);
        let _ = EndPaint(hwnd, &ps);
    }
}

// ---------- HUD записи (таймер + пауза + стоп, исключён из захвата) ----------

fn show_record_hud(state: &mut AppState, target_rect: RECT) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let k = ui::scale_for(target_rect);
        state.hud_scale = k;
        let hud_w = ui::sc(354, k);
        let hud_h = ui::sc(44, k);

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
            let _ = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("Мик"),
                WS_CHILD | WS_VISIBLE,
                268,
                8,
                78,
                28,
                hwnd,
                HMENU(HUD_BTN_MIC as *mut _),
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

        static HUD_FONT: Mutex<(i32, isize)> = Mutex::new((0, 0));
        if let Ok(mut f) = HUD_FONT.lock() {
            if f.0 != ui::sc(14, k) {
                if f.1 != 0 {
                    let _ = DeleteObject(windows::Win32::Graphics::Gdi::HFONT(f.1 as *mut _));
                }
                *f = (ui::sc(14, k), render::make_font(ui::sc(14, k)).0 as isize);
            }
            for (id, x, w) in [(HUD_BTN_PAUSE, 112, 72), (HUD_BTN_STOP, 188, 76), (HUD_BTN_MIC, 268, 78)] {
                if let Ok(btn) = GetDlgItem(state.hud_hwnd, id as i32) {
                    let _ = SetWindowPos(btn, HWND::default(), ui::sc(x, k), ui::sc(8, k), ui::sc(w, k), ui::sc(28, k), SET_WINDOW_POS_FLAGS(0x0004));
                    SendMessageW(btn, windows::Win32::UI::WindowsAndMessaging::WM_SETFONT, WPARAM(f.1 as usize), LPARAM(1));
                }
            }
        }
        sync_hud_mic(state);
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
                let _ = InvalidateRect(hwnd, None, false);
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    if state.recording.as_ref().is_some_and(|r| !r.ffmpeg_ok.load(Ordering::SeqCst)) {
                        stop_recording(state, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            ui::begin(hdc, if state_ptr.is_null() { 1.0 } else { (*state_ptr).hud_scale });
            let bg = CreateSolidBrush(rgb(24, 26, 30));
            let r = RECT {
                left: 0,
                top: 0,
                right: 354,
                bottom: 44,
            };
            FillRect(hdc, &r, bg);
            let _ = DeleteObject(bg);

            let (label, paused) = if !state_ptr.is_null() {
                if let Some(rec) = (*state_ptr).recording.as_ref() {
                    let is_paused = rec.paused.load(Ordering::Relaxed);
                    let ms = rec.elapsed_ms.load(Ordering::Relaxed);
                    let prefix = if is_paused { "PAU" } else { "REC" };
                    // Пока ffmpeg не начал писать, честно показываем «СТАРТ».
                    let text = if ms == 0 && !is_paused { "СТАРТ…".to_string() } else { format!("{} {}", prefix, format_elapsed(ms)) };
                    (text, is_paused)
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
            let _ = Rectangle(hdc, 0, 0, 354, 44);
            SelectObject(hdc, old_b);
            SelectObject(hdc, old_p);
            let _ = DeleteObject(border);

            ui::end(hdc);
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
                if id == HUD_BTN_MIC {
                    toggle_mic(state);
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

        let sz = ui::sc(160, ui::scale_for(rect));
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
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            ui::begin(hdc, ((wr.right - wr.left) as f32 / 160.0).max(1.0));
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
                DT_CENTER
                    | DT_VCENTER
                    | DT_SINGLELINE,
            );
            SelectObject(hdc, old_f);
            let _ = DeleteObject(font);

            ui::end(hdc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn request_recording(state: &mut AppState, rect: RECT) {
    stop_recording(state, false);
    end_snip(state);
    let sec = if state.quick_record { 0 } else { state.video_cfg.countdown_sec };
    if !state.quick_record {
        show_recording_border(state, rect);
    }

    if sec == 0 {
        start_recording_now(state, rect);
        return;
    }

    state.pending_recording = Some(PendingRecording {
        rect,
        remaining_sec: sec,
    });
    show_countdown_overlay(state, rect, sec);
    // ffmpeg стартует сразу, лишнее начало потом отрежется.
    if state.replay.take().is_some() {
        state.replay_suspended = true;
    }
    state.prepared = Some(recorder::start(rect, state.video_cfg, videos_dir(state), state.extras.audio(), true));
    unsafe {
        let _ = SetTimer(state.tray_hwnd, COUNTDOWN_TIMER_ID, 1000, None);
    }
}

fn start_recording_now(state: &mut AppState, rect: RECT) {
    hide_countdown_overlay(state);
    state.pending_recording = None;
    let quick = std::mem::take(&mut state.quick_record);
    if !quick {
        show_recording_border(state, rect);
    }
    let dir = videos_dir(state);
    state.recording_region = true;
    // Два захвата сразу мешают друг другу: на время записи повтор выключаем.
    if state.replay.take().is_some() {
        state.replay_suspended = true;
    }
    state.recording = Some(match state.prepared.take() {
        Some(session) => {
            let _ = session.live.set(Instant::now());
            session
        }
        None => recorder::start(rect, state.video_cfg, dir, state.extras.audio(), false),
    });
    end_snip(state);
    show_record_hud(state, rect);
    if quick {
        // Поверх полноэкранной игры панель не показываем: стоп — тем же хоткеем.
        unsafe {
            let _ = ShowWindow(state.hud_hwnd, SW_HIDE);
        }
        show_tray_toast(state, "Запись пошла", 1500);
    }
    update_tray_tooltip(state);
}

/// Монитор, если активное окно занимает его целиком (полноэкранная игра).
fn fullscreen_foreground() -> Option<RECT> {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut cls = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut cls).max(0) as usize;
        let cls = String::from_utf16_lossy(&cls[..n]);
        if cls == "Progman" || cls == "WorkerW" || cls.starts_with("DarkUnity") {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        let m = recorder::monitor_rect(MonitorFromRect(&r, MONITOR_DEFAULTTOPRIMARY))?;
        (r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom).then_some(m)
    }
}

/// «Весь экран» — монитор под курсором: так работает быстрый захват.
fn monitor_under_cursor(state: &AppState) -> RECT {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let r = RECT { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 1 };
        recorder::monitor_rect(MonitorFromRect(&r, MONITOR_DEFAULTTOPRIMARY)).unwrap_or(RECT {
            left: state.virt_x,
            top: state.virt_y,
            right: state.virt_x + state.virt_w,
            bottom: state.virt_y + state.virt_h,
        })
    }
}

fn toggle_fps(state: &mut AppState) {
    if fps::is_on() {
        fps::stop();
        return;
    }
    let Err(code) = fps::start() else { return };
    unsafe {
        if code == 5 {
            let answer = MessageBoxW(
                state.tray_hwnd,
                w!("Счётчику FPS нужны права администратора.\nПерезапустить программу от администратора?"),
                w!("Dark Unity Screen Recorder"),
                MB_YESNO | MB_ICONINFORMATION,
            );
            if answer == IDYES {
                if let Ok(exe) = std::env::current_exe() {
                    stop_recording(state, false);
                    let exe = to_wide_null(&exe.to_string_lossy());
                    let res = ShellExecuteW(
                        HWND::default(), w!("runas"), PCWSTR(exe.as_ptr()), w!("--fps"), PCWSTR::null(), SW_SHOW,
                    );
                    if res.0 as isize > 32 {
                        PostQuitMessage(0);
                    }
                }
            }
        } else {
            show_tray_toast(state, "FPS недоступен", 2000);
        }
    }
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

    // Отмена во время отсчёта: дожидаемся, чтобы не оставить ffmpeg работать.
    if let Some(mut session) = state.prepared.take() {
        session.stop.store(true, Ordering::SeqCst);
        if let Some(join) = session.join.take() {
            let _ = join.join();
        }
        if std::mem::take(&mut state.replay_suspended) {
            start_replay(state);
        }
    }

    if let Some(mut rec) = state.recording.take() {
        rec.stop.store(true, Ordering::SeqCst);
        state.open_after_save = open_folder;
        // Склейка идёт в фоне, интерфейс не ждёт.
        if let Some(join) = rec.join.take() {
            recorder::PENDING.fetch_add(1, Ordering::SeqCst);
            let tray = state.tray_hwnd.0 as isize;
            let (path, ok) = (rec.output_path.clone(), rec.ffmpeg_ok.clone());
            thread::spawn(move || {
                let _ = join.join();
                notify_saved(tray, path, ok.load(Ordering::SeqCst));
                recorder::PENDING.fetch_sub(1, Ordering::SeqCst);
            });
            show_tray_toast(state, "Сохраняю видео…", 1500);
        }
        if std::mem::take(&mut state.replay_suspended) {
            start_replay(state);
        }
    }

    state.recording_region = false;
    update_tray_tooltip(state);
}

static SAVED: Mutex<Option<PathBuf>> = Mutex::new(None);

fn notify_saved(tray: isize, path: PathBuf, ok: bool) {
    if let Ok(mut s) = SAVED.lock() {
        *s = Some(path);
    }
    unsafe {
        let _ = PostMessageW(HWND(tray as *mut _), WM_SAVED, WPARAM(ok as usize), LPARAM(0));
    }
}

fn on_saved(state: &mut AppState, ok: bool) {
    let path = SAVED.lock().ok().and_then(|mut s| s.take());
    if !ok {
        unsafe {
            let _ = MessageBoxW(
                state.tray_hwnd,
                w!("Видео не сохранено.\nПроверьте, что ffmpeg.exe (версия 6.0 или новее) лежит рядом с программой или есть в PATH.\nПодробности: dark_unity_ffmpeg.log в папке видео."),
                w!("Dark Unity Screen Recorder"),
                MB_OK | MB_ICONERROR,
            );
        }
        return;
    }
    show_tray_toast(state, "Видео сохранено", 2000);
    if std::mem::take(&mut state.open_after_save) {
        if let Some(p) = path {
            reveal_in_explorer(&p);
        }
    }
}

fn videos_dir(state: &AppState) -> PathBuf {
    let dir = if state.output_dir.as_os_str().is_empty() {
        default_videos_dir()
    } else {
        state.output_dir.clone()
    };
    let _ = fs::create_dir_all(&dir);
    dir
}

fn start_replay(state: &mut AppState) {
    let rect = fullscreen_foreground().unwrap_or_else(|| monitor_under_cursor(state));
    let tray = state.tray_hwnd.0 as isize;
    state.replay = Some(recorder::start_replay(
        rect,
        state.video_cfg,
        videos_dir(state),
        state.extras.audio(),
        state.extras.replay_secs,
        move |path, ok| notify_saved(tray, path, ok),
    ));
}

fn toggle_replay(state: &mut AppState) {
    if state.replay.take().is_some() || std::mem::take(&mut state.replay_suspended) {
        show_tray_toast(state, "Повтор выключен", 1500);
    } else if state.recording_region || state.prepared.is_some() {
        show_tray_toast(state, "Сначала остановите запись", 2000);
    } else {
        start_replay(state);
        show_tray_toast(state, "Повтор включён", 1500);
    }
}

fn save_replay(state: &mut AppState) {
    if let Some(r) = state.replay.as_ref() {
        r.save();
        show_tray_toast(state, "Сохраняю повтор…", 1500);
    } else {
        show_tray_toast(state, "Повтор не включён", 1500);
    }
}

/// Действует сразу, даже во время записи и повтора: захват не перезапускается.
fn toggle_mic(state: &mut AppState) {
    state.extras.mic = !state.extras.mic;
    audio::MIC_ON.store(state.extras.mic, Ordering::Relaxed);
    extras::save(state.extras);
    sync_hud_mic(state);
}

fn sync_hud_mic(state: &AppState) {
    unsafe {
        if let Ok(btn) = GetDlgItem(state.hud_hwnd, HUD_BTN_MIC as i32) {
            let _ = SetWindowTextW(btn, if state.extras.mic { w!("Мик: вкл") } else { w!("Мик: выкл") });
        }
    }
}

/// Изменение настроек звука и длины перезапускает повтор.
fn change_extras(state: &mut AppState, change: impl FnOnce(&mut extras::Extras)) {
    change(&mut state.extras);
    extras::save(state.extras);
    if state.replay.take().is_some() {
        start_replay(state);
    }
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
                    if !state.active.load(Ordering::SeqCst) {
                        begin_snip(state);
                    }
                    state.record_after_select = true;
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
                let rect = monitor_under_cursor(state);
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
            if t == Tool::Picker && state.tool != Tool::Picker {
                state.prev_tool = state.tool;
            }
            state.tool = if state.tool == t { Tool::None } else { t };
        }
        UiButtonKind::Color(idx) => {
            state.color_idx = idx.min(PALETTE.len() - 1);
            state.custom_color = None;
        }
        UiButtonKind::Size(idx) => {
            state.size_idx = idx.min(render::SIZE_COUNT - 1);
            state.text_size = render::TEXT_H[state.size_idx];
        }
        UiButtonKind::Undo => {
            if state.typing_pos.is_some() {
                state.typing_pos = None;
                state.typing_buf.clear();
            } else {
                if let Some(a) = state.annotations.pop() {
                    state.redo.push(a);
                }
                rebuild_canvas(state);
            }
        }
        UiButtonKind::Mic => toggle_mic(state),
        UiButtonKind::Redo => {
            if let Some(a) = state.redo.pop() {
                state.annotations.push(a);
                rebuild_canvas(state);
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

fn mouse_point(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam.0 & 0xFFFF) as u16 as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32,
    }
}

fn change_size(state: &mut AppState, d: i32) {
    if state.tool == Tool::Text {
        let i = FONT_SIZES.iter().position(|s| *s >= state.text_size).unwrap_or(0) as i32;
        state.text_size = FONT_SIZES[(i + d).clamp(0, FONT_SIZES.len() as i32 - 1) as usize];
        return;
    }
    state.size_idx = (state.size_idx as i32 + d).clamp(0, render::SIZE_COUNT as i32 - 1) as usize;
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
            let local = mouse_point(lparam);

            if !state.dragging_sel && state.selection.is_some() {
                let logical = ui::unscale(local, state.ui_scale);
                if let Some(popup) = state.font_popup.filter(|r| point_in_rect(logical, *r)) {
                    // Набранный текст не фиксируем: новый размер применяется и к нему.
                    if let Some(size) = font_at(popup, logical) {
                        state.text_size = size;
                        state.tool = Tool::Text;
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
                if let Some(btn) = state.buttons.iter().find(|b| point_in_rect(logical, b.rect)) {
                    let kind = btn.kind;
                    handle_button_click(state, kind);
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
                // Клик по самой панели мимо кнопок не должен начинать новое выделение.
                if [state.tools_rect, state.actions_rect].iter().flatten().any(|r| point_in_rect(logical, *r)) {
                    return LRESULT(0);
                }
                if let Some(sel) = state.selection {
                    let bits = grab_at(sel, local, ui::sc(7, state.ui_scale));
                    if bits != 0 && (bits != GRAB_MOVE || state.tool == Tool::None) {
                        commit_typing(state);
                        state.grab = Some((bits, sel, local));
                        let _ = SetCapture(hwnd);
                        let _ = InvalidateRect(hwnd, None, false);
                        return LRESULT(0);
                    }
                }
            }

            if let Some(sel) = state.selection {
                if state.tool != Tool::None && point_in_rect(local, sel) {
                    commit_typing(state);
                    let color = current_color(state);
                    let i = state.size_idx;
                    let width = render::PEN_W[i];
                    let level = render::BLUR_LEVEL[i];
                    let empty = RECT { left: local.x, top: local.y, right: local.x, bottom: local.y };
                    state.start_pt = local;
                    state.draft_ann = match state.tool {
                        Tool::Pen => Some(Annotation::Stroke { points: vec![local], color, width, marker: false }),
                        Tool::Marker => Some(Annotation::Stroke {
                            points: vec![local],
                            color,
                            width: render::MARKER_W[i],
                            marker: true,
                        }),
                        Tool::BlurBrush => Some(Annotation::BlurStroke {
                            points: vec![local],
                            width: render::BLUR_BRUSH_W[i],
                            level: render::BLUR_LEVEL[2],
                        }),
                        Tool::BlurRect => Some(Annotation::BlurRect { rect: empty, level }),
                        // Отрицательный уровень означает пикселизацию.
                        Tool::Pixelate => Some(Annotation::BlurRect { rect: empty, level: -render::PIXEL_BLOCK[i] }),
                        Tool::Line => Some(Annotation::Line { a: local, b: local, color, width }),
                        Tool::Arrow => Some(Annotation::Arrow { a: local, b: local, color, width }),
                        Tool::Rect => Some(Annotation::Rect { rect: empty, color, width }),
                        Tool::Ellipse => Some(Annotation::Ellipse { rect: empty, color, width }),
                        Tool::Text => {
                            state.typing_pos = Some(local);
                            state.typing_buf.clear();
                            None
                        }
                        Tool::Fill => Some(Annotation::Fill { rect: empty, color }),
                        Tool::Number => {
                            let n = 1 + state.annotations.iter().filter(|a| matches!(a, Annotation::Number { .. })).count();
                            Some(Annotation::Number { pos: local, n, color, radius: render::NUMBER_R[i] })
                        }
                        Tool::Picker => {
                            if let Some(f) = state.frame.as_ref() {
                                let x = local.x.clamp(0, f.width - 1) as usize;
                                let y = local.y.clamp(0, f.height - 1) as usize;
                                let o = (y * f.width as usize + x) * 4;
                                state.custom_color = Some(rgb(f.bgra[o + 2], f.bgra[o + 1], f.bgra[o]));
                                state.tool = state.prev_tool;
                            }
                            None
                        }
                        Tool::None => None,
                    };
                    if state.draft_ann.is_some() {
                        state.drawing_ann = true;
                        let _ = SetCapture(hwnd);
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
            state.redo.clear();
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
        WM_SETCURSOR => {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let local = POINT { x: p.x - state.virt_x, y: p.y - state.virt_y };
            let logical = ui::unscale(local, state.ui_scale);
            let on_bar = [state.tools_rect, state.actions_rect, state.font_popup]
                .iter()
                .flatten()
                .any(|r| point_in_rect(logical, *r));
            let bits = state.grab.map(|g| g.0).or_else(|| {
                let sel = state.selection?;
                let b = grab_at(sel, local, ui::sc(7, state.ui_scale));
                (b != GRAB_MOVE || state.tool == Tool::None).then_some(b)
            });
            let cursor = if on_bar && state.grab.is_none() {
                IDC_ARROW
            } else {
                match bits.unwrap_or(0) {
                    1 | 4 => IDC_SIZEWE,
                    2 | 8 => IDC_SIZENS,
                    3 | 12 => IDC_SIZENWSE,
                    6 | 9 => IDC_SIZENESW,
                    GRAB_MOVE => IDC_SIZEALL,
                    _ => IDC_CROSS,
                }
            };
            SetCursor(LoadCursorW(None, cursor).unwrap_or_default());
            LRESULT(1)
        }
        WM_MOUSEWHEEL => {
            let up = (wparam.0 >> 16) as u16 as i16 > 0;
            change_size(state, if up { 1 } else { -1 });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let local = mouse_point(lparam);

            if let Some((bits, original, from)) = state.grab {
                if let Some(old) = state.selection {
                    let new = grabbed_rect(bits, original, from, local, state.virt_w, state.virt_h);
                    state.selection = Some(new);
                    let dirty = render::inflate(selection_dirty(render::union(old, new)), ui::sc(16, state.ui_scale));
                    let _ = InvalidateRect(hwnd, Some(&dirty), false);
                }
            } else if state.pending_new_sel {
                let dx = (local.x - state.start_pt.x).abs();
                let dy = (local.y - state.start_pt.y).abs();
                if dx > 6 || dy > 6 {
                    state.pending_new_sel = false;
                    state.dragging_sel = true;
                    state.annotations.clear();
                    state.redo.clear();
                    state.draft_ann = None;
                    state.buttons.clear();
                    state.tools_rect = None;
                    state.actions_rect = None;
                    state.curr_pt = local;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            } else if state.dragging_sel {
                let old = drag_rect(state.start_pt, state.curr_pt);
                state.curr_pt = local;
                let dirty = selection_dirty(render::union(old, drag_rect(state.start_pt, local)));
                let _ = InvalidateRect(hwnd, Some(&dirty), false);
            } else if state.drawing_ann {
                if let Some(draft) = state.draft_ann.as_mut() {
                    let before = render::draft_bounds(draft);
                    match draft {
                        Annotation::Stroke { points, .. } | Annotation::BlurStroke { points, .. } => {
                            points.push(local)
                        }
                        Annotation::Line { b, .. } | Annotation::Arrow { b, .. } => *b = local,
                        Annotation::Rect { rect, .. }
                        | Annotation::Ellipse { rect, .. }
                        | Annotation::Fill { rect, .. }
                        | Annotation::BlurRect { rect, .. } => *rect = normalize_rect(state.start_pt, local),
                        Annotation::Number { pos, .. } => *pos = local,
                        Annotation::Text { .. } => {}
                    }
                    let after = render::draft_bounds(draft);
                    // Штрихам нужен только новый отрезок, фигурам — старое и новое положение.
                    let dirty = match draft {
                        Annotation::Stroke { .. } | Annotation::BlurStroke { .. } => after,
                        _ => render::union(before, after),
                    };
                    let _ = InvalidateRect(hwnd, Some(&dirty), false);
                }
            } else if state.selection.is_some() {
                hover_font_popup(hwnd, state, local);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if state.grab.take().is_some() {
                let _ = ReleaseCapture();
                if let Some(sel) = state.selection {
                    place_bars(state, sel);
                }
                let _ = InvalidateRect(hwnd, None, false);
            } else if state.pending_new_sel {
                state.pending_new_sel = false;
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            if state.dragging_sel {
                state.dragging_sel = false;
                let _ = ReleaseCapture();
                state.curr_pt = mouse_point(lparam);
                let rect = drag_rect(state.start_pt, state.curr_pt);
                if (rect.right - rect.left) > 3 && (rect.bottom - rect.top) > 3 {
                    state.selection = Some(rect);
                    state.font_popup = None;
                    place_bars(state, rect);
                    if state.record_after_select {
                        let screen = RECT {
                            left: state.virt_x + rect.left,
                            top: state.virt_y + rect.top,
                            right: state.virt_x + rect.right,
                            bottom: state.virt_y + rect.bottom,
                        };
                        request_recording(state, screen);
                        return LRESULT(0);
                    }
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
                    state.redo.clear();
                    rebuild_canvas(state);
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
            } else if state.typing_pos.is_some() && vk == VK_RETURN.0 {
                commit_typing(state);
                let _ = InvalidateRect(hwnd, None, false);
            } else if state.typing_pos.is_none() && (vk == 0xDB || vk == 0xDD) {
                change_size(state, if vk == 0xDD { 1 } else { -1 });
                let _ = InvalidateRect(hwnd, None, false);
            } else if ctrl && vk == 'Y' as u16 {
                commit_typing(state);
                handle_button_click(state, UiButtonKind::Redo);
                let _ = InvalidateRect(hwnd, None, false);
            } else if ctrl && vk == VK_Z.0 {
                handle_button_click(state, UiButtonKind::Undo);
                let _ = InvalidateRect(hwnd, None, false);
            } else if ctrl && vk == VK_S.0 {
                handle_button_click(state, UiButtonKind::SavePng);
            } else if vk == VK_RETURN.0 || (ctrl && vk == VK_C.0) {
                handle_button_click(state, UiButtonKind::CopyClipboard);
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
            let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED);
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
            SetThreadDpiAwarenessContext(previous);
        }

        sync_settings_controls(state.settings_hwnd, state);
        // Центрируем уже в физических координатах.
        let mut wr = RECT::default();
        if GetWindowRect(state.settings_hwnd, &mut wr).is_ok() {
            let x = (GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CXSCREEN) - (wr.right - wr.left)) / 2;
            let y = (GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CYSCREEN) - (wr.bottom - wr.top)) / 2;
            let _ = SetWindowPos(state.settings_hwnd, HWND_TOPMOST, x.max(0), y.max(0), 0, 0, SET_WINDOW_POS_FLAGS(0x0001));
        }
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
                                if let Err(e) = set_autostart_enabled(autostart_checked) {
                                    let text = to_wide_null(&format!("Не удалось изменить автозапуск: {e}"));
                                    let _ = MessageBoxW(
                                        hwnd,
                                        PCWSTR(text.as_ptr()),
                                        w!("Dark Unity Screen Recorder"),
                                        MB_OK | MB_ICONERROR,
                                    );
                                }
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
        let check = if fps::is_on() { MF_CHECKED } else { MF_STRING };
        let _ = InsertMenuW(
            hmenu,
            idx,
            MF_BYPOSITION | MF_STRING | check,
            CMD_FPS,
            w!("FPS в играх\tCtrl+Alt+Shift+F"),
        );
        idx += 1;
        let _ = InsertMenuW(hmenu, idx, MF_BYPOSITION | MF_SEPARATOR, 0, None);
        idx += 1;
        let mut item = |on: bool, id: usize, label: &str| {
            let text = to_wide_null(label);
            let check = if on { MF_CHECKED } else { MF_STRING };
            let _ = InsertMenuW(hmenu, idx, MF_BYPOSITION | MF_STRING | check, id, PCWSTR(text.as_ptr()));
            idx += 1;
        };
        item(state.extras.system_audio, CMD_SYSTEM_AUDIO, "Звук системы в записи");
        item(state.extras.mic, CMD_MIC, "Микрофон в записи");
        item(state.replay.is_some(), CMD_REPLAY, "Мгновенный повтор\tCtrl+Alt+Shift+B");
        item(false, CMD_REPLAY_SAVE, "Сохранить повтор\tCtrl+Alt+Shift+S");
        for (i, secs) in extras::REPLAY_LENGTHS.iter().enumerate() {
            let on = *secs == state.extras.replay_secs;
            item(on, CMD_REPLAY_LEN + i, &format!("Длина повтора: {secs} с"));
        }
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
                } else if hk_id == HOTKEY_REPLAY {
                    toggle_replay(state);
                } else if hk_id == HOTKEY_REPLAY_SAVE {
                    save_replay(state);
                } else if hk_id == HOTKEY_FPS {
                    toggle_fps(state);
                } else if hk_id == HOTKEY_RECORD {
                    if state.recording_region {
                        stop_recording(state, true);
                    } else if state.pending_recording.is_some() {
                        stop_recording(state, false);
                    } else if !state.active.load(Ordering::SeqCst) {
                        if let Some(rect) = fullscreen_foreground() {
                            // Меню свернуло бы игру, поэтому пишем сразу.
                            state.quick_record = true;
                            request_recording(state, rect);
                        } else {
                            begin_snip(state);
                            show_record_source_menu(state);
                        }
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
        WM_SAVED => {
            if !state_ptr.is_null() {
                on_saved(&mut *state_ptr, wparam.0 != 0);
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
                    CMD_FPS => toggle_fps(state),
                    CMD_SYSTEM_AUDIO => change_extras(state, |e| e.system_audio = !e.system_audio),
                    CMD_MIC => toggle_mic(state),
                    CMD_REPLAY => toggle_replay(state),
                    CMD_REPLAY_SAVE => save_replay(state),
                    c if (CMD_REPLAY_LEN..CMD_REPLAY_LEN + 3).contains(&c) => {
                        change_extras(state, |e| e.replay_secs = extras::REPLAY_LENGTHS[c - CMD_REPLAY_LEN])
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
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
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
            prepared: None,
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
            size_idx: 1,
            text_size: render::TEXT_H[1],
            font_popup: None,
            redo: Vec::new(),
            custom_color: None,
            prev_tool: Tool::Pen,
            hover: None,
            grab: None,
            ui_scale: 1.0,
            hud_scale: 1.0,
            extras: extras::load(),
            replay: None,
            replay_suspended: false,
            open_after_save: false,
            canvas: None,
            record_after_select: false,
            quick_record: false,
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
        let _ = RegisterHotKey(
            tray_hwnd,
            HOTKEY_FPS,
            MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            'F' as u32,
        );
        for (id, key) in [(HOTKEY_REPLAY, 'B'), (HOTKEY_REPLAY_SAVE, 'S')] {
            let _ = RegisterHotKey(tray_hwnd, id, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, key as u32);
        }
        {
            let state = &*STATE_PTR.load(Ordering::SeqCst);
            recorder::warm_up(monitor_under_cursor(state), state.video_cfg, videos_dir(state));
        }
        if std::env::args().any(|a| a == "--fps") {
            toggle_fps(&mut *state_ptr);
        }

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let state_ref = &mut *state_ptr;
        state_ref.replay_suspended = false;
        stop_recording(state_ref, false);
        state_ref.replay = None;
        // Дожидаемся фоновой склейки, чтобы не оборвать файл.
        let t0 = Instant::now();
        while recorder::PENDING.load(Ordering::SeqCst) > 0 && t0.elapsed() < Duration::from_secs(120) {
            thread::sleep(Duration::from_millis(50));
        }
        let _ = UnregisterHotKey(tray_hwnd, HOTKEY_REPLAY);
        let _ = UnregisterHotKey(tray_hwnd, HOTKEY_REPLAY_SAVE);
        if state_ref.record_hotkey_registered {
            let _ = UnregisterHotKey(tray_hwnd, HOTKEY_RECORD);
        }
        if state_ref.custom_hotkey_registered {
            let _ = UnregisterHotKey(tray_hwnd, HOTKEY_CUSTOM_SNIP);
        }
        let _ = UnregisterHotKey(tray_hwnd, HOTKEY_PRTSCN);
        let _ = UnregisterHotKey(tray_hwnd, HOTKEY_FPS);
        fps::stop();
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
