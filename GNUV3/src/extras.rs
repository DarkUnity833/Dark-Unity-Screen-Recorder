// SPDX-License-Identifier: GPL-3.0-only
//! Настройки из меню трея: звук и мгновенный повтор.
use super::*;

pub const REPLAY_LENGTHS: [u32; 3] = [30, 60, 120];

#[derive(Clone, Copy)]
pub struct Extras {
    pub system_audio: bool,
    pub mic: bool,
    pub replay_secs: u32,
}

impl Extras {
    pub fn audio(self) -> recorder::AudioOpts {
        recorder::AudioOpts { system: self.system_audio }
    }
}

fn path() -> PathBuf {
    config_path().with_file_name("extras.cfg")
}

pub fn load() -> Extras {
    let mut e = Extras { system_audio: true, mic: false, replay_secs: 60 };
    for line in fs::read_to_string(path()).unwrap_or_default().lines() {
        match line.split_once('=') {
            Some(("system_audio", v)) => e.system_audio = v == "1",
            Some(("mic", v)) => e.mic = v == "1",
            Some(("replay_secs", v)) => {
                if let Some(n) = v.parse().ok().filter(|n| REPLAY_LENGTHS.contains(n)) {
                    e.replay_secs = n;
                }
            }
            _ => {}
        }
    }
    audio::MIC_ON.store(e.mic, Ordering::Relaxed);
    e
}

pub fn save(e: Extras) {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let text = format!(
        "system_audio={}\nmic={}\nreplay_secs={}\n",
        e.system_audio as u8, e.mic as u8, e.replay_secs
    );
    let _ = fs::write(p, text);
}
