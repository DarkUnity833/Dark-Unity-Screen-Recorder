// SPDX-License-Identifier: GPL-3.0-only
//! Системный звук и микрофон через WASAPI, сведённые в s16le 48 кГц стерео.
//! Шкала времени идёт по часам: тишина дополняется нулями, поэтому звук не «съезжает».
use super::*;
use std::collections::VecDeque;
use std::path::Path;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};

pub const RATE: u64 = 48_000;
/// Захват отдаёт звук с этой задержкой, чтобы успели оба источника.
/// Микрофон можно включать и выключать прямо во время захвата.
pub static MIC_ON: AtomicBool = AtomicBool::new(false);
pub const LAG: Duration = Duration::from_millis(300);

pub type Ring = Arc<Mutex<VecDeque<i16>>>;

pub enum Sink {
    File(BufWriter<File>),
    /// Кольцевой буфер для мгновенного повтора.
    Ring(Ring, usize),
}

pub struct Capture {
    stop: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    join: Option<thread::JoinHandle<()>>,
}

impl Capture {
    pub fn to_file(path: &Path, system: bool) -> Option<Self> {
        let file = BufWriter::new(File::create(path).ok()?);
        Some(Self::start(Sink::File(file), system))
    }

    pub fn start(sink: Sink, system: bool) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(AtomicU64::new(0));
        let (s, f) = (stop.clone(), frames.clone());
        let join = thread::spawn(move || unsafe { run(sink, system, &s, &f) });
        Self { stop, frames, join: Some(join) }
    }

    /// Останавливает захват и возвращает длительность записанного в секундах.
    pub fn stop(mut self) -> f64 {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
        self.frames.load(Ordering::SeqCst) as f64 / RATE as f64
    }
}

struct Source {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    pos: u64,
}

unsafe fn open(loopback: bool) -> windows::core::Result<Source> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let flow = if loopback { eRender } else { eCapture };
    let device = devices.GetDefaultAudioEndpoint(flow, eConsole)?;
    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
    let format = WAVEFORMATEX {
        wFormatTag: 1, // PCM
        nChannels: 2,
        nSamplesPerSec: RATE as u32,
        nAvgBytesPerSec: RATE as u32 * 4,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    if loopback {
        flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
    }
    client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 10_000_000, 0, &format, None)?;
    let capture: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    Ok(Source { client, capture, pos: 0 })
}

/// Складывает пришедшие пакеты в общую шкалу `mix`, начинающуюся с кадра `base`.
unsafe fn drain(src: &mut Source, mix: &mut VecDeque<i32>, base: u64, now: u64) {
    loop {
        if !matches!(src.capture.GetNextPacketSize(), Ok(n) if n > 0) {
            break;
        }
        let (mut data, mut n, mut flags) = (null_mut::<u8>(), 0u32, 0u32);
        if src.capture.GetBuffer(&mut data, &mut n, &mut flags, None, None).is_err() {
            break;
        }
        // Большой разрыв (тишина в loopback): догоняем часы.
        src.pos = src.pos.max(base).max(now.saturating_sub(RATE / 10 + n as u64));
        let start = (src.pos - base) as usize * 2;
        let end = start + n as usize * 2;
        if mix.len() < end {
            mix.resize(end, 0);
        }
        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null() {
            let samples = std::slice::from_raw_parts(data as *const i16, n as usize * 2);
            for (i, v) in samples.iter().enumerate() {
                mix[start + i] += *v as i32;
            }
        }
        src.pos += n as u64;
        let _ = src.capture.ReleaseBuffer(n);
    }
}

fn emit(sink: &mut Sink, mix: &mut VecDeque<i32>, frames: usize) {
    let count = frames * 2;
    if mix.len() < count {
        mix.resize(count, 0);
    }
    let samples = mix.drain(..count).map(|v| v.clamp(-32768, 32767) as i16);
    match sink {
        Sink::File(f) => {
            let bytes: Vec<u8> = samples.flat_map(|v| v.to_le_bytes()).collect();
            let _ = f.write_all(&bytes);
        }
        Sink::Ring(ring, max) => {
            if let Ok(mut r) = ring.lock() {
                r.extend(samples);
                let extra = r.len().saturating_sub(*max);
                r.drain(..extra);
            }
        }
    }
}

unsafe fn run(mut sink: Sink, system: bool, stop: &AtomicBool, frames: &AtomicU64) {
    let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
    {
        let mut speakers = if system { open(true).ok() } else { None };
        let mut mic: Option<Source> = None;
        let mut mic_retry = Instant::now();
        let mut mix = VecDeque::new();
        let mut base = 0u64;
        let t0 = Instant::now();
        loop {
            let stopping = stop.load(Ordering::SeqCst);
            let now = (t0.elapsed().as_secs_f64() * RATE as f64) as u64;
            // Микрофон открываем только пока он включён, чтобы Windows не показывала его занятым.
            if !MIC_ON.load(Ordering::Relaxed) {
                if let Some(m) = mic.take() {
                    let _ = m.client.Stop();
                }
                mic_retry = Instant::now();
            } else if mic.is_none() && !stopping && Instant::now() >= mic_retry {
                mic = open(false).ok();
                mic_retry = Instant::now() + Duration::from_secs(1);
            }
            for s in speakers.iter_mut().chain(mic.iter_mut()) {
                drain(s, &mut mix, base, now);
            }
            let lag = (LAG.as_secs_f64() * RATE as f64) as u64;
            let ready = if stopping { now } else { now.saturating_sub(lag) };
            if ready > base {
                emit(&mut sink, &mut mix, (ready - base) as usize);
                base = ready;
                frames.store(base, Ordering::SeqCst);
            }
            if stopping {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        for s in speakers.iter().chain(mic.iter()) {
            let _ = s.client.Stop();
        }
        if let Sink::File(f) = &mut sink {
            let _ = f.flush();
        }
    }
    if com {
        CoUninitialize();
    }
}
