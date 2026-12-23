// SPDX-License-Identifier: GPL-3.0-only
//! Счётчик FPS активного приложения по событиям ETW (без внедрения в игру).
//! Оверлей исключён из захвата и не попадает на запись.
use super::*;
use std::collections::HashMap;
use std::sync::atomic::AtomicIsize;
use windows::core::{GUID, PWSTR};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, HMONITOR};
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, SWP_NOACTIVATE, SW_SHOWNA, WS_EX_TRANSPARENT,
};

const DXGI: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
const D3D9: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);
/// Ловит и OpenGL/Vulkan (например, Minecraft Java).
const DXGKRNL: GUID = GUID::from_u128(0x802EC45A_1E99_4B83_9920_87C98277BA9D);
const SESSION: PCWSTR = w!("DarkUnityFpsSession");

#[derive(Clone, Copy, Default)]
struct Stat {
    n: u32,
    first: i64,
    last: i64,
}

static STATS: Mutex<Option<HashMap<u32, [Stat; 3]>>> = Mutex::new(None);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static TRACE: AtomicU64 = AtomicU64::new(0);
static TEXT: Mutex<String> = Mutex::new(String::new());
/// (запрос PDH, счётчик GPU)
static GPU: Mutex<(isize, isize)> = Mutex::new((0, 0));
const WIDTH: i32 = 410;
/// Масштаб окна в процентах.
static SCALE: AtomicU64 = AtomicU64::new(100);
static CPU_PREV: Mutex<(u64, u64)> = Mutex::new((0, 0));

unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
    let h = &(*rec).EventHeader;
    let src = match (h.ProviderId, h.EventDescriptor.Id) {
        (DXGI, 42) => 0,
        (D3D9, 1) => 1,
        (DXGKRNL, 184) => 2,
        _ => return,
    };
    if let Ok(mut g) = STATS.lock() {
        let s = &mut g.get_or_insert_with(HashMap::new).entry(h.ProcessId).or_default()[src];
        if s.n == 0 {
            s.first = h.TimeStamp;
        }
        s.n += 1;
        s.last = h.TimeStamp;
    }
}

#[repr(C)]
struct Props {
    p: EVENT_TRACE_PROPERTIES,
    name: [u16; 128],
}

fn props() -> Props {
    let mut x: Props = unsafe { zeroed() };
    x.p.Wnode.BufferSize = size_of::<Props>() as u32;
    x.p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    x.p.Wnode.ClientContext = 1;
    x.p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    x.p.FlushTimer = 1;
    x.p.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    x
}

unsafe fn stop_session() {
    let mut x = props();
    let _ = ControlTraceW(CONTROLTRACE_HANDLE::default(), SESSION, &mut x.p, EVENT_TRACE_CONTROL_STOP);
}

/// Ошибка содержит код Win32 (5 = нужны права администратора).
unsafe fn start_trace() -> std::result::Result<(), u32> {
    stop_session();
    let mut x = props();
    let mut session = CONTROLTRACE_HANDLE::default();
    let e = StartTraceW(&mut session, SESSION, &mut x.p);
    if e.0 != 0 {
        return Err(e.0);
    }
    for (guid, keyword) in [(DXGI, 0u64), (D3D9, 0), (DXGKRNL, 0x0800_0001)] {
        let _ = EnableTraceEx2(
            session,
            &guid,
            EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
            TRACE_LEVEL_INFORMATION as u8,
            keyword,
            0,
            0,
            None,
        );
    }
    let mut log: EVENT_TRACE_LOGFILEW = zeroed();
    log.LoggerName = PWSTR(SESSION.0 as *mut u16);
    log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    log.Anonymous2.EventRecordCallback = Some(on_event);
    let trace = OpenTraceW(&mut log);
    if trace.Value == u64::MAX {
        stop_session();
        return Err(1);
    }
    TRACE.store(trace.Value, Ordering::SeqCst);
    let value = trace.Value;
    thread::spawn(move || {
        let _ = ProcessTrace(&[PROCESSTRACE_HANDLE { Value: value }], None, None);
    });
    Ok(())
}

pub fn is_on() -> bool {
    WINDOW.load(Ordering::SeqCst) != 0
}

pub fn stop() {
    let raw = WINDOW.swap(0, Ordering::SeqCst);
    if raw == 0 {
        return;
    }
    unsafe {
        let _ = DestroyWindow(HWND(raw as *mut _));
        gpu_close();
        stop_session();
        let _ = CloseTrace(PROCESSTRACE_HANDLE { Value: TRACE.load(Ordering::SeqCst) });
    }
}

pub fn start() -> std::result::Result<(), u32> {
    if is_on() {
        return Ok(());
    }
    unsafe {
        start_trace()?;
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let cls = w!("DarkUnityFpsWnd");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance.into(),
            lpszClassName: cls,
            ..zeroed()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            cls,
            w!("Dark Unity FPS"),
            WS_POPUP,
            0,
            0,
            WIDTH,
            32,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        )
        .map_err(|_| 1u32)?;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 215, LWA_ALPHA);
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        WINDOW.store(hwnd.0 as isize, Ordering::SeqCst);
        gpu_open();
        let _ = SetTimer(hwnd, 1, 1000, None);
        tick(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNA);
    }
    Ok(())
}

fn cpu_load() -> u32 {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe {
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_err() {
            return 0;
        }
    }
    let v = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let (i, t) = (v(idle), v(kernel) + v(user));
    let Ok(mut prev) = CPU_PREV.lock() else { return 0 };
    let (di, dt) = (i.saturating_sub(prev.0), t.saturating_sub(prev.1));
    *prev = (i, t);
    (100 * dt.saturating_sub(di)).checked_div(dt).unwrap_or(0) as u32
}

unsafe fn gpu_open() {
    let (mut query, mut counter) = (0isize, 0isize);
    if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
        return;
    }
    // Английское имя счётчика работает и в русской Windows.
    if PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut counter) != 0 {
        PdhCloseQuery(query);
        return;
    }
    PdhCollectQueryData(query);
    if let Ok(mut g) = GPU.lock() {
        *g = (query, counter);
    }
}

unsafe fn gpu_close() {
    if let Ok(mut g) = GPU.lock() {
        if g.0 != 0 {
            PdhCloseQuery(g.0);
        }
        *g = (0, 0);
    }
}

/// Как в диспетчере задач: сумма по процессам для каждого блока GPU, затем самый загруженный.
unsafe fn gpu_load() -> Option<u32> {
    let (query, counter) = *GPU.lock().ok()?;
    if query == 0 || PdhCollectQueryData(query) != 0 {
        return None;
    }
    let (mut bytes, mut count) = (0u32, 0u32);
    PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None);
    if bytes == 0 {
        return None;
    }
    let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
    let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(items)) != 0 {
        return None;
    }
    let mut engines: HashMap<String, f64> = HashMap::new();
    for item in std::slice::from_raw_parts(items, count as usize) {
        if item.FmtValue.CStatus > 1 {
            continue;
        }
        let name = item.szName.to_string().unwrap_or_default();
        if let Some(i) = name.find("luid_") {
            *engines.entry(name[i..].to_string()).or_default() += item.FmtValue.Anonymous.doubleValue;
        }
    }
    Some(engines.values().copied().fold(0.0, f64::max).min(100.0).round() as u32)
}

/// Занято и всего оперативной памяти, ГБ.
fn ram_gb() -> Option<(f64, f64)> {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    Some(((m.ullTotalPhys - m.ullAvailPhys) as f64 / GB, m.ullTotalPhys as f64 / GB))
}

unsafe fn tick(hwnd: HWND) {
    let fg = GetForegroundWindow();
    let mut pid = 0;
    GetWindowThreadProcessId(fg, Some(&mut pid));
    let mut fps = None;
    if let Ok(mut g) = STATS.lock() {
        if let Some(map) = g.as_mut() {
            if let Some(stats) = map.get(&pid) {
                fps = stats
                    .iter()
                    .find(|s| s.n > 1 && s.last > s.first)
                    .map(|s| (s.n - 1) as f64 * 1e7 / (s.last - s.first) as f64);
            }
            // Следующее окно измерения начинается с последнего кадра этого.
            for stats in map.values_mut() {
                for s in stats.iter_mut() {
                    s.n = s.n.min(1);
                    s.first = s.last;
                }
            }
            if map.len() > 256 {
                map.clear();
            }
        }
    }
    let fps = fps.map_or("—".to_string(), |f| format!("{f:.0}"));
    let gpu = gpu_load().map_or("—".to_string(), |g| format!("{g}%"));
    let ram = ram_gb().map_or("—".to_string(), |(used, total)| format!("{used:.1}/{total:.1} ГБ"));
    if let Ok(mut t) = TEXT.lock() {
        *t = format!("FPS {fps}   CPU {}%   GPU {gpu}   RAM {ram}", cpu_load());
    }
    // Левый верхний угол монитора с активным приложением.
    let mon: HMONITOR = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
    if let Some(m) = recorder::monitor_rect(mon) {
        let k = ui::scale_for(m);
        SCALE.store((k * 100.0) as u64, Ordering::Relaxed);
        let (w, h) = (ui::sc(WIDTH, k), ui::sc(32, k));
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, m.left + ui::sc(10, k), m.top + ui::sc(10, k), w, h, SWP_NOACTIVATE);
    }
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            tick(hwnd);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            ui::begin(hdc, SCALE.load(Ordering::Relaxed) as f32 / 100.0);
            let bg = CreateSolidBrush(rgb(16, 16, 20));
            FillRect(hdc, &render::full_rect(WIDTH, 32), bg);
            let _ = DeleteObject(bg);
            let text = TEXT.lock().map(|t| t.clone()).unwrap_or_default();
            render::draw_text(hdc, POINT { x: 10, y: 5 }, &text, rgb(134, 239, 172), 18);
            ui::end(hdc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
