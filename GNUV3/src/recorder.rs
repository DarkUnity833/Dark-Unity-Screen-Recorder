// SPDX-License-Identifier: GPL-3.0-only
//! Запись через ffmpeg: ddagrab (Desktop Duplication, видит полноэкранные игры),
//! с откатом на gdigrab. Пауза и потеря захвата делят запись на части, которые потом склеиваются.
use super::*;
use std::collections::VecDeque;
use std::os::windows::process::CommandExt;
use std::sync::atomic::AtomicUsize;
use std::sync::{mpsc, OnceLock};
use std::path::Path;
use std::process::Child;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ABOVE_NORMAL: u32 = 0x0000_8000;

pub fn monitor_rect(mon: HMONITOR) -> Option<RECT> {
    unsafe {
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi).as_bool().then_some(mi.rcMonitor)
    }
}

fn dxgi_output_index(mon: HMONITOR) -> Option<u32> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let adapter = factory.EnumAdapters1(0).ok()?;
        let mut i = 0;
        while let Ok(out) = adapter.EnumOutputs(i) {
            if out.GetDesc().ok()?.Monitor == mon {
                return Some(i);
            }
            i += 1;
        }
        None
    }
}

#[derive(Clone, Copy)]
struct Target {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    /// (номер выхода DXGI, x и y внутри монитора)
    dda: Option<(u32, i32, i32)>,
}

fn target_for(rect: RECT) -> Target {
    let mon = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTOPRIMARY) };
    let mut r = rect;
    let mut dda = None;
    if let Some(m) = monitor_rect(mon) {
        let c = render::intersect(rect, m);
        let area = |r: RECT| (r.right - r.left).max(0) as i64 * (r.bottom - r.top).max(0) as i64;
        // Окна чуть выступают за монитор из-за невидимых рамок.
        if area(c) * 10 >= area(rect) * 9 {
            r = c;
            dda = dxgi_output_index(mon).map(|i| (i, c.left - m.left, c.top - m.top));
        }
    }
    Target {
        x: r.left,
        y: r.top,
        w: ((r.right - r.left) & !1).max(2),
        h: ((r.bottom - r.top) & !1).max(2),
        dda,
    }
}

fn ffmpeg_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("ffmpeg.exe")))
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("ffmpeg"))
}

fn ffmpeg(log: &Path) -> Command {
    let mut c = Command::new(ffmpeg_path());
    c.args(["-y", "-hide_banner", "-loglevel", "warning", "-nostats"])
        .creation_flags(CREATE_NO_WINDOW | ABOVE_NORMAL)
        .stdout(Stdio::null())
        .stderr(
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log)
                .map(Stdio::from)
                .unwrap_or_else(|_| Stdio::null()),
        );
    c
}

/// Способы захвата по убыванию скорости: (ddagrab, кадры в памяти GPU, кодировщик).
const METHODS: &[(bool, bool, &str)] = &[
    (true, true, "h264_nvenc"),
    (true, true, "h264_amf"),
    (true, false, "h264_nvenc"),
    (true, false, "h264_amf"),
    (true, false, "h264_qsv"),
    (true, false, "libx264"),
    (false, false, "h264_nvenc"),
    (false, false, "h264_amf"),
    (false, false, "h264_qsv"),
    (false, false, "libx264"),
];

fn spawn_segment(method: usize, t: Target, cfg: VideoConfig, extra: &[&str], out: &Path, log: &Path) -> Option<Child> {
    let (dda, gpu, enc) = METHODS[method];
    let mut c = ffmpeg(log);
    let size = format!("{}x{}", t.w, t.h);
    let fps = cfg.fps.to_string();
    if dda {
        let (idx, ox, oy) = t.dda?;
        let mut filter = format!(
            "ddagrab=output_idx={idx}:framerate={fps}:video_size={size}:offset_x={ox}:offset_y={oy}"
        );
        if !gpu {
            filter.push_str(",hwdownload,format=bgra");
        }
        c.args(["-filter_complex", &filter]);
    } else {
        c.args(["-thread_queue_size", "512", "-f", "gdigrab", "-framerate", &fps])
            .args(["-offset_x", &t.x.to_string(), "-offset_y", &t.y.to_string()])
            .args(["-video_size", &size, "-i", "desktop"]);
    }
    let q = match cfg.quality {
        VideoQuality::Max => "14",
        VideoQuality::High => "19",
        VideoQuality::Balanced => "23",
    };
    let br = format!("{}M", cfg.bitrate_mbps);
    let buf = format!("{}M", cfg.bitrate_mbps * 2);
    c.args(["-c:v", enc]);
    match enc {
        "h264_nvenc" => c.args(["-preset", "p4", "-rc", "vbr", "-cq", q, "-b:v", &br, "-maxrate", &br, "-bufsize", &buf]),
        "h264_amf" => c.args(["-quality", "speed", "-b:v", &br]),
        "h264_qsv" => c.args(["-preset", "veryfast", "-b:v", &br]),
        _ => c.args(["-preset", "ultrafast", "-crf", q, "-maxrate", &br, "-bufsize", &buf]),
    };
    if !gpu {
        c.args(["-pix_fmt", if enc == "h264_qsv" { "nv12" } else { "yuv420p" }]);
    }
    c.args(extra).arg(out).stdin(Stdio::piped());
    c.spawn().ok()
}

/// Запускает первый рабочий способ начиная с `from`.
fn start_segment(from: usize, t: Target, cfg: VideoConfig, extra: &[&str], out: &Path, log: &Path, stop: &AtomicBool) -> Option<(usize, Child)> {
    for m in from..METHODS.len() {
        let Some(mut child) = spawn_segment(m, t, cfg, extra, out, log) else { continue };
        let t0 = Instant::now();
        let mut alive = true;
        while t0.elapsed() < Duration::from_millis(900) && !stop.load(Ordering::Relaxed) {
            if !matches!(child.try_wait(), Ok(None)) {
                alive = false;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if alive {
            if let Ok(mut f) = fs::OpenOptions::new().append(true).open(log) {
                let (dda, gpu, enc) = METHODS[m];
                let _ = writeln!(f, "[dark-unity] ddagrab={dda} gpu={gpu} encoder={enc}");
            }
            return Some((m, child));
        }
    }
    None
}

/// Мягкая остановка: ffmpeg дописывает файл по команде q.
fn finish(mut child: Child) {
    if let Some(mut s) = child.stdin.take() {
        let _ = s.write_all(b"q\n");
    }
    let t0 = Instant::now();
    while matches!(child.try_wait(), Ok(None)) {
        if t0.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.wait();
}

/// Склеивает части в MP4 без перекодирования. При ошибке части остаются на диске.
fn assemble(parts: &[PathBuf], out: &Path, log: &Path) -> bool {
    let parts: Vec<&PathBuf> = parts
        .iter()
        .filter(|p| fs::metadata(p).map(|m| m.len() > 4096).unwrap_or(false))
        .collect();
    if parts.is_empty() {
        return false;
    }
    let list = out.with_extension("parts.txt");
    let text: String = parts
        .iter()
        .filter_map(|p| p.file_name())
        .map(|n| format!("file '{}'\n", n.to_string_lossy()))
        .collect();
    if fs::write(&list, text).is_err() {
        return false;
    }
    let ok = ffmpeg(log)
        .args(["-f", "concat", "-safe", "0", "-i"])
        .arg(&list)
        .args(["-c", "copy"])
        .arg(out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let _ = fs::remove_file(&list);
    if ok {
        for p in parts {
            let _ = fs::remove_file(p);
        }
    }
    ok
}

/// Сколько файлов ещё сохраняется в фоне (выход из программы их дожидается).
pub static PENDING: AtomicI32 = AtomicI32::new(0);

#[derive(Clone, Copy)]
pub struct AudioOpts {
    pub system: bool,
}

/// Последний рабочий способ захвата: с него начинаем, чтобы не тратить время на перебор.
static BEST: AtomicUsize = AtomicUsize::new(0);
static PROBING: AtomicBool = AtomicBool::new(false);

fn remember(method: usize) {
    // gdigrab не запоминаем: он нужен только как временный запасной вариант.
    if METHODS[method].0 {
        BEST.store(method, Ordering::Relaxed);
    }
}

/// Заранее в фоне подбирает способ захвата, записывая один кадр в никуда.
pub fn warm_up(rect: RECT, cfg: VideoConfig, dir: PathBuf) {
    if PROBING.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(move || {
        let target = target_for(rect);
        let log = dir.join("dark_unity_ffmpeg.log");
        let extra = ["-frames:v", "1", "-f", "null"];
        let first = BEST.load(Ordering::Relaxed);
        for m in (first..METHODS.len()).chain(0..first) {
            let Some(mut child) = spawn_segment(m, target, cfg, &extra, Path::new("-"), &log) else { continue };
            let t0 = Instant::now();
            while matches!(child.try_wait(), Ok(None)) && t0.elapsed() < Duration::from_secs(4) {
                thread::sleep(Duration::from_millis(20));
            }
            let ok = matches!(child.try_wait(), Ok(Some(s)) if s.success());
            let _ = child.kill();
            let _ = child.wait();
            if ok {
                remember(m);
                break;
            }
        }
        PROBING.store(false, Ordering::SeqCst);
    });
}

fn duration_of(video: &Path) -> Option<f64> {
    let out = Command::new(ffmpeg_path())
        .args(["-hide_banner", "-i"])
        .arg(video)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let value = text.split("Duration: ").nth(1)?.split(',').next()?;
    value.trim().split(':').try_fold(0.0, |acc, p| Some(acc * 60.0 + p.parse::<f64>().ok()?))
}

fn run_ok(mut c: Command) -> bool {
    c.status().map(|s| s.success()).unwrap_or(false)
}

/// Добавляет звук к видео. Дорожки выравниваются по концу, лишнее начало звука отрезается.
fn mux(video: &Path, pcm: &Path, pcm_secs: f64, out: &Path, log: &Path) -> bool {
    let Some(duration) = duration_of(video) else { return false };
    let skip = format!("{:.3}", (pcm_secs - duration).max(0.0));
    let mut c = ffmpeg(log);
    c.arg("-i")
        .arg(video)
        .args(["-ss", &skip, "-f", "s16le", "-ar", "48000", "-ac", "2", "-i"])
        .arg(pcm)
        .args(["-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-shortest"])
        .arg(out);
    run_ok(c)
}

struct Part {
    child: Child,
    video: PathBuf,
    audio: Option<audio::Capture>,
    /// Часть начата во время отсчёта: в начале есть лишнее.
    prerolled: bool,
}

/// Завершает часть и приклеивает к ней звук.
fn close_part(part: Part, live: &OnceLock<Instant>, log: &Path) {
    // Сколько секунд в конце части нужно оставить.
    let keep = live.get().filter(|_| part.prerolled).map(|t| t.elapsed().as_secs_f64());
    let video = part.video.clone();
    close_streams(part, log);
    if let Some(keep) = keep {
        trim_head(&video, keep, log);
    }
}

/// Отрезает отсчёт без перекодирования (точность — до ключевого кадра, около 0,5 с в запас).
fn trim_head(video: &Path, keep: f64, log: &Path) {
    if !duration_of(video).is_some_and(|d| d > keep + 0.1) {
        return;
    }
    let cut = video.with_extension("cut.mkv");
    let mut c = ffmpeg(log);
    c.args(["-sseof", &format!("-{keep:.3}"), "-i"])
        .arg(video)
        .args(["-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero"])
        .arg(&cut);
    if run_ok(c) && duration_of(&cut).is_some_and(|d| d > 0.1) {
        let _ = fs::remove_file(video);
        let _ = fs::rename(&cut, video);
    } else {
        let _ = fs::remove_file(cut);
    }
}

fn close_streams(part: Part, log: &Path) {
    let secs = part.audio.map(audio::Capture::stop);
    finish(part.child);
    let Some(secs) = secs else { return };
    let pcm = part.video.with_extension("pcm");
    let muxed = part.video.with_extension("av.mkv");
    if mux(&part.video, &pcm, secs, &muxed, log) {
        let _ = fs::remove_file(&part.video);
        let _ = fs::rename(&muxed, &part.video);
    } else {
        let _ = fs::remove_file(&muxed);
    }
    let _ = fs::remove_file(pcm);
}

fn stamp() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
}

pub fn start(rect: RECT, cfg: VideoConfig, dir: PathBuf, sound: AudioOpts, countdown: bool) -> RecordingSession {
    let out_path = dir.join(format!("dark_unity_rec_{}.mp4", stamp()));
    let log = dir.join("dark_unity_ffmpeg.log");
    let paused = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let elapsed_ms = Arc::new(AtomicU64::new(0));
    let ffmpeg_ok = Arc::new(AtomicBool::new(true));
    // Момент, с которого запись «настоящая». При отсчёте его выставит интерфейс.
    let live: Arc<OnceLock<Instant>> = Arc::default();
    if !countdown {
        let _ = live.set(Instant::now());
    }
    let lv = live.clone();
    let (p, s, el, ok, out) = (paused.clone(), stop.clone(), elapsed_ms.clone(), ffmpeg_ok.clone(), out_path.clone());

    let join = thread::spawn(move || {
        let target = target_for(rect);
        let mut parts: Vec<PathBuf> = Vec::new();
        let mut current: Option<Part> = None;
        let mut method = BEST.load(Ordering::Relaxed);
        let mut fails = 0;
        let mut last = Instant::now();
        let mut total = Duration::ZERO;
        while !s.load(Ordering::Relaxed) {
            if p.load(Ordering::Relaxed) {
                if let Some(part) = current.take() {
                    close_part(part, &lv, &log);
                }
                thread::sleep(Duration::from_millis(25));
            } else if let Some(part) = current.as_mut() {
                if matches!(part.child.try_wait(), Ok(None)) {
                    // Время отсчёта в таймер не идёт.
                    if let Some(t) = lv.get() {
                        total += last.elapsed().min(t.elapsed());
                    }
                    last = Instant::now();
                    el.store(total.as_millis() as u64, Ordering::Relaxed);
                    thread::sleep(Duration::from_millis(30));
                } else {
                    // Захват потерян (Alt+Tab, смена режима экрана): начнём новую часть.
                    if let Some(part) = current.take() {
                        if lv.get().is_some() {
                            close_part(part, &lv, &log);
                        } else {
                            // Сбой ещё во время отсчёта: такая часть не нужна.
                            let video = part.video.clone();
                            close_streams(part, &log);
                            let _ = fs::remove_file(video);
                            parts.pop();
                        }
                    }
                    thread::sleep(Duration::from_millis(400));
                }
            } else {
                let video = out.with_extension(format!("part{:03}.mkv", parts.len()));
                // Дорожка есть всегда (пусть и тихая), чтобы микрофон можно было включить на ходу.
                let audio = audio::Capture::to_file(&video.with_extension("pcm"), sound.system);
                // Частые ключевые кадры нужны, чтобы точно отрезать отсчёт.
                let prerolled = lv.get().is_none();
                let gop = (cfg.fps / 2).max(1).to_string();
                let extra: &[&str] = if prerolled { &["-g", &gop] } else { &[] };
                // Сначала прежний способ, затем полный перебор.
                let found = start_segment(method, target, cfg, extra, &video, &log, &s)
                    .or_else(|| start_segment(0, target, cfg, extra, &video, &log, &s));
                if let Some((m, child)) = found {
                    method = m;
                    remember(m);
                    parts.push(video.clone());
                    current = Some(Part { child, video, audio, prerolled });
                    fails = 0;
                    // ffmpeg уже пишет, пока мы 900 мс проверяли, что он не упал.
                    last = Instant::now().checked_sub(Duration::from_millis(900)).unwrap_or_else(Instant::now);
                } else {
                    if let Some(a) = audio {
                        a.stop();
                        let _ = fs::remove_file(video.with_extension("pcm"));
                    }
                    fails += 1;
                    if parts.is_empty() || fails > 20 {
                        break;
                    }
                    thread::sleep(Duration::from_millis(500));
                }
            }
        }
        // Отсчёт отменили: всё снятое выбрасываем.
        if lv.get().is_none() && s.load(Ordering::SeqCst) {
            if let Some(part) = current {
                close_streams(part, &log);
            }
            for part in &parts {
                let _ = fs::remove_file(part);
            }
            return;
        }
        if let Some(part) = current {
            close_part(part, &lv, &log);
        }
        // false = ffmpeg не найден или запись не получилась.
        if !assemble(&parts, &out, &log) {
            ok.store(false, Ordering::SeqCst);
        }
    });

    RecordingSession { paused, stop, elapsed_ms, output_path: out_path, ffmpeg_ok, live, join: Some(join) }
}

// ---------- Мгновенный повтор ----------

const SEGMENT_SECS: u32 = 5;

enum Cmd {
    Save,
    Stop,
}

pub struct Replay {
    tx: mpsc::Sender<Cmd>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl Replay {
    pub fn save(&self) {
        let _ = self.tx.send(Cmd::Save);
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.tx.send(Cmd::Stop);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// Части буфера от старых к новым.
fn segments(tmp: &Path) -> Vec<PathBuf> {
    let mut list: Vec<(SystemTime, PathBuf)> = fs::read_dir(tmp)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("seg_"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    list.sort();
    list.into_iter().map(|(_, p)| p).collect()
}

fn save_replay(tmp: &Path, ring: Option<VecDeque<i16>>, secs: u32, out: &Path, log: &Path) -> bool {
    let joined = tmp.join("joined.mkv");
    let cut = tmp.join("cut.mkv");
    let _ = fs::remove_file(&joined);
    let _ = fs::remove_file(&cut);
    let all = segments(tmp);
    if !assemble(&all, &joined, log) {
        return false;
    }
    let mut c = ffmpeg(log);
    c.args(["-sseof", &format!("-{secs}"), "-i"]).arg(&joined).args(["-c", "copy"]).arg(&cut);
    let video = if run_ok(c) && duration_of(&cut).is_some_and(|d| d > 0.5) { &cut } else { &joined };
    let done = match ring {
        Some(samples) => {
            let pcm = tmp.join("replay.pcm");
            let bytes: Vec<u8> = samples.iter().flat_map(|v| v.to_le_bytes()).collect();
            let len = samples.len() as f64 / 2.0 / audio::RATE as f64;
            let ok = fs::write(&pcm, bytes).is_ok() && mux(video, &pcm, len, out, log);
            let _ = fs::remove_file(pcm);
            ok
        }
        None => {
            let mut c = ffmpeg(log);
            c.arg("-i").arg(video).args(["-c", "copy"]).arg(out);
            run_ok(c)
        }
    };
    let _ = fs::remove_file(joined);
    let _ = fs::remove_file(cut);
    done
}

/// Постоянно держит последние `secs` секунд короткими файлами. `saved` вызывается после сохранения.
pub fn start_replay(
    rect: RECT,
    cfg: VideoConfig,
    dir: PathBuf,
    sound: AudioOpts,
    secs: u32,
    saved: impl Fn(PathBuf, bool) + Send + 'static,
) -> Replay {
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let join = thread::spawn(move || {
        let target = target_for(rect);
        let tmp = dir.join(".dark_unity_replay");
        let _ = fs::remove_dir_all(&tmp);
        let _ = fs::create_dir_all(&tmp);
        let log = dir.join("dark_unity_ffmpeg.log");
        let keep = (secs / SEGMENT_SECS) as usize + 3;
        let segment_time = SEGMENT_SECS.to_string();
        let gop = (cfg.fps * 2).to_string();
        let extra = ["-g", &gop, "-f", "segment", "-segment_time", &segment_time, "-reset_timestamps", "1"];
        let ring: audio::Ring = Arc::default();
        let max = (secs as u64 + 3) as usize * audio::RATE as usize * 2;
        let audio = Some(audio::Capture::start(audio::Sink::Ring(ring.clone(), max), sound.system));
        let mut child: Option<Child> = None;
        let mut run = 0u32;
        let mut method = BEST.load(Ordering::Relaxed);
        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(Cmd::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(Cmd::Save) => {
                    PENDING.fetch_add(1, Ordering::SeqCst);
                    let stopped_at = Instant::now();
                    if let Some(c) = child.take() {
                        finish(c);
                    }
                    // Кольцо отстаёт на LAG: ждём, пока оно дойдёт до конца видео,
                    // и отрезаем всё, что записалось позже.
                    let sound_copy = audio.as_ref().and_then(|_| {
                        thread::sleep(audio::LAG.saturating_sub(stopped_at.elapsed()));
                        let mut copy = ring.lock().ok()?.clone();
                        let late = stopped_at.elapsed().saturating_sub(audio::LAG);
                        let extra = (late.as_secs_f64() * audio::RATE as f64) as usize * 2;
                        copy.truncate(copy.len().saturating_sub(extra));
                        Some(copy)
                    });
                    let out = dir.join(format!("dark_unity_replay_{}.mp4", stamp()));
                    let ok = save_replay(&tmp, sound_copy, secs, &out, &log);
                    for old in segments(&tmp) {
                        let _ = fs::remove_file(old);
                    }
                    saved(out, ok);
                    PENDING.fetch_sub(1, Ordering::SeqCst);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if child.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
                child = None;
            }
            if child.is_none() && !s.load(Ordering::SeqCst) {
                run += 1;
                let pattern = tmp.join(format!("seg_{run:04}_%06d.mkv"));
                if let Some((m, c)) = start_segment(method, target, cfg, &extra, &pattern, &log, &s)
                    .or_else(|| start_segment(0, target, cfg, &extra, &pattern, &log, &s))
                {
                    method = m;
                    remember(m);
                    child = Some(c);
                }
            }
            let list = segments(&tmp);
            for old in list.iter().take(list.len().saturating_sub(keep)) {
                let _ = fs::remove_file(old);
            }
        }
        if let Some(c) = child {
            finish(c);
        }
        if let Some(a) = audio {
            a.stop();
        }
        let _ = fs::remove_dir_all(&tmp);
    });
    Replay { tx, stop, join: Some(join) }
}
