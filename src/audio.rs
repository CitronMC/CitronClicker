//! click and keyboard sounds. dedicated thread owns the rodio output (!Send, stops on drop); others
//! hold a cloneable AudioHandle that sends play requests over a channel. mixer sums voices so rapid
//! clicks overlap. sounds asked for later (a preview's next click, a tapped key's release) wait in
//! the thread's own queue.

use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, DeviceSinkBuilder, Source};
use std::io::Cursor;
use std::num::NonZero;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

static DEFAULT_WAV: &[u8] = include_bytes!("../assets/sounds/default.wav");
/// citron java's keyboard sounds recordings (cc0, see keyboard_sounds_credits.txt), packed by
/// citron bedrock's tools/sounds/pack_keyboard_sounds.py: seven boards, each with takes of an
/// ordinary key, a long key and the spacebar going down and coming back up
static KEYBOARD_BIN: &[u8] = include_bytes!("../assets/sounds/keyboard_sounds.bin");

/// the keyboards, in the recordings' order
pub const BOARDS: [&str; 7] = ["Clicky", "Creamy", "Thocky", "Clacky", "Marbly", "Tactile", "Silent"];
/// which recording a key gets
pub const KEY: usize = 0;
pub const WIDE: usize = 1;
pub const SPACE: usize = 2;

#[derive(Clone, Copy)]
pub struct PlayParams {
    pub volume: f32, // 0.0..=1.0
    pub speed: f32,  // 1.0 = normal pitch/rate
}

/// one key of a keyboard board
#[derive(Clone, Copy)]
pub struct KeyParams {
    pub board: usize,
    /// KEY, WIDE or SPACE
    pub size: usize,
    pub release: bool,
    pub volume: f32, // 0.0..=2.0
    pub speed: f32,
}

#[derive(Clone, Copy)]
enum Sound {
    Click(PlayParams),
    /// the button coming back up: the same sound, lighter and a touch higher
    Release(PlayParams),
    Key(KeyParams),
}

enum AudioMsg {
    Play(Sound),
    /// play once the delay is up
    Later(Duration, Sound),
    SetBytes(Arc<[u8]>),
    SetDefault,
    /// a few clicks the way the clicker plays them
    Preview { volume: f32, pitch_var: bool, separate: bool },
    /// a key, then the spacebar, on one board
    BoardPreview { board: usize, volume: f32, release: bool },
}

#[derive(Clone)]
pub struct AudioHandle {
    tx: Sender<AudioMsg>,
}

impl AudioHandle {
    /// spawn the audio thread. none if there's no output device.
    pub fn spawn() -> Option<AudioHandle> {
        let (tx, rx) = channel::<AudioMsg>();
        let (ready_tx, ready_rx) = channel::<bool>();
        thread::Builder::new()
            .name("citron-audio".into())
            .spawn(move || audio_thread(rx, ready_tx))
            .ok()?;
        match ready_rx.recv() {
            Ok(true) => Some(AudioHandle { tx }),
            _ => None,
        }
    }

    pub fn play(&self, params: PlayParams) {
        let _ = self.tx.send(AudioMsg::Play(Sound::Click(params)));
    }
    pub fn play_release(&self, params: PlayParams) {
        let _ = self.tx.send(AudioMsg::Play(Sound::Release(params)));
    }
    pub fn play_key(&self, key: KeyParams, delay: Duration) {
        let msg = if delay.is_zero() {
            AudioMsg::Play(Sound::Key(key))
        } else {
            AudioMsg::Later(delay, Sound::Key(key))
        };
        let _ = self.tx.send(msg);
    }
    pub fn set_default(&self) {
        let _ = self.tx.send(AudioMsg::SetDefault);
    }
    pub fn set_custom(&self, bytes: Vec<u8>) {
        let _ = self.tx.send(AudioMsg::SetBytes(bytes.into()));
    }
    pub fn preview(&self, volume: f32, pitch_var: bool, separate: bool) {
        let _ = self.tx.send(AudioMsg::Preview { volume, pitch_var, separate });
    }
    pub fn preview_board(&self, board: usize, volume: f32, release: bool) {
        let _ = self.tx.send(AudioMsg::BoardPreview { board, volume, release });
    }
}

/// a click's pitch with citron clicker's variance: within 6% either way
pub fn pitch_jitter() -> f32 {
    1.0 + (rand_unit() - 0.5) * 0.12
}

/// 0..1, good enough to make sounds differ. xorshift over a shared seed
pub fn rand_unit() -> f32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEED: AtomicU32 = AtomicU32::new(0);
    let mut x = SEED.load(Ordering::Relaxed);
    if x == 0 {
        // first use: start somewhere different each run
        x = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() ^ d.as_secs() as u32)
            .unwrap_or(0)
            | 1;
    }
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    SEED.store(x, Ordering::Relaxed);
    (x % 10_000) as f32 / 10_000.0
}

fn default_bytes() -> Arc<[u8]> {
    Arc::from(DEFAULT_WAV.to_vec().into_boxed_slice())
}

/// the keyboard recordings, by [board][size][release], each a list of takes
struct Keyboard {
    takes: Vec<Vec<Arc<[f32]>>>,
}

impl Keyboard {
    /// "CKS1", u16 boards, u16 entries, then entries of { u8 board, u8 size, u8 release, u8 take,
    /// u32 first sample, u32 samples }, then the samples (mono i16, 44.1 khz)
    fn read(data: &[u8]) -> Option<Keyboard> {
        if data.len() < 8 || &data[..4] != b"CKS1" {
            return None;
        }
        let entries = u16::from_le_bytes([data[6], data[7]]) as usize;
        let pcm_at = 8 + entries * 12;
        if pcm_at > data.len() {
            return None;
        }
        let total = (data.len() - pcm_at) / 2;
        let sample = |i: usize| i16::from_le_bytes([data[pcm_at + 2 * i], data[pcm_at + 2 * i + 1]]) as f32 / 32768.0;
        let mut takes: Vec<Vec<Arc<[f32]>>> = vec![Vec::new(); BOARDS.len() * 6];
        for e in 0..entries {
            let at = 8 + e * 12;
            let (board, size, release) = (data[at] as usize, data[at + 1] as usize, data[at + 2] as usize);
            let first = u32::from_le_bytes([data[at + 4], data[at + 5], data[at + 6], data[at + 7]]) as usize;
            let len = u32::from_le_bytes([data[at + 8], data[at + 9], data[at + 10], data[at + 11]]) as usize;
            if board >= BOARDS.len() || size > 2 || release > 1 || len == 0 || first > total || len > total - first {
                continue;
            }
            let pcm: Arc<[f32]> = (first..first + len).map(sample).collect();
            takes[board * 6 + size * 2 + release].push(pcm);
        }
        takes.iter().any(|t| !t.is_empty()).then_some(Keyboard { takes })
    }

    fn take(&self, k: &KeyParams) -> Option<&Arc<[f32]>> {
        let list = self.takes.get(k.board.min(BOARDS.len() - 1) * 6 + k.size.min(2) * 2 + k.release as usize)?;
        if list.is_empty() {
            return None;
        }
        list.get(((rand_unit() * list.len() as f32) as usize).min(list.len() - 1))
    }
}

fn audio_thread(rx: Receiver<AudioMsg>, ready_tx: Sender<bool>) {
    // owns the cpal stream, !Send so it must live on this thread
    let handle = match DeviceSinkBuilder::open_default_sink() {
        Ok(mut h) => {
            h.log_on_drop(false);
            let _ = ready_tx.send(true);
            h
        }
        Err(_) => {
            let _ = ready_tx.send(false);
            return;
        }
    };
    let mixer = handle.mixer().clone();
    let mut bytes: Arc<[u8]> = default_bytes();
    // read the first time a key is asked for, so nobody pays for it who never uses it
    let mut keyboard: Option<Option<Keyboard>> = None;
    let mut later: Vec<(Instant, Sound)> = Vec::new();
    loop {
        let wait = later
            .iter()
            .map(|(at, _)| at.saturating_duration_since(Instant::now()))
            .min()
            .unwrap_or(Duration::from_secs(3600));
        let msg = match rx.recv_timeout(wait) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let mut now_due: Vec<Sound> = Vec::new();
        match msg {
            Some(AudioMsg::SetDefault) => bytes = default_bytes(),
            Some(AudioMsg::SetBytes(b)) => bytes = b,
            Some(AudioMsg::Play(s)) => now_due.push(s),
            Some(AudioMsg::Later(d, s)) => later.push((Instant::now() + d, s)),
            Some(AudioMsg::Preview { volume, pitch_var, separate }) => {
                // three clicks at about 8 cps, each button held ~50 ms, as the clicker plays them
                let t0 = Instant::now();
                let speed = || if pitch_var { pitch_jitter() } else { 1.0 };
                for i in 0..3u64 {
                    let at = t0 + Duration::from_millis(i * 125);
                    later.push((at, Sound::Click(PlayParams { volume, speed: speed() })));
                    if separate {
                        later.push((at + Duration::from_millis(50), Sound::Release(PlayParams { volume, speed: speed() })));
                    }
                }
            }
            Some(AudioMsg::BoardPreview { board, volume, release }) => {
                let t0 = Instant::now();
                let key = |size, rel| Sound::Key(KeyParams { board, size, release: rel, volume, speed: 1.0 });
                later.push((t0, key(KEY, false)));
                later.push((t0 + Duration::from_millis(260), key(SPACE, false)));
                if release {
                    later.push((t0 + Duration::from_millis(85), key(KEY, true)));
                    later.push((t0 + Duration::from_millis(360), key(SPACE, true)));
                }
            }
            None => {}
        }
        let now = Instant::now();
        later.retain(|(at, s)| {
            if *at <= now {
                now_due.push(*s);
                false
            } else {
                true
            }
        });
        for s in now_due {
            match s {
                Sound::Click(p) => play_once(&mixer, &bytes, p),
                Sound::Release(p) => play_once(&mixer, &bytes, PlayParams { volume: p.volume * 0.6, speed: p.speed * 1.12 }),
                Sound::Key(k) => {
                    let kb = keyboard.get_or_insert_with(|| Keyboard::read(KEYBOARD_BIN));
                    if let Some(take) = kb.as_ref().and_then(|kb| kb.take(&k)) {
                        let (one, rate) = (NonZero::new(1).unwrap(), NonZero::new(44_100).unwrap());
                        let src = SamplesBuffer::new(one, rate, take.to_vec());
                        mixer.add(src.speed(k.speed.clamp(0.25, 4.0)).amplify(k.volume.clamp(0.0, 2.0)));
                    }
                }
            }
        }
    }
}

fn play_once(mixer: &rodio::mixer::Mixer, bytes: &Arc<[u8]>, p: PlayParams) {
    let cursor = Cursor::new(Arc::clone(bytes));
    let src = match Decoder::try_from(cursor) {
        Ok(d) => d,
        Err(_) => return,
    };
    mixer.add(src.speed(p.speed.max(0.1)).amplify(p.volume.clamp(0.0, 1.0)));
}

/// decode check before accepting a custom wav (off the hot path)
pub fn validate_wav(bytes: &[u8]) -> Result<(), ()> {
    Decoder::try_from(Cursor::new(bytes.to_vec()))
        .map(|_| ())
        .map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_board_has_presses_and_releases_of_every_size() {
        let kb = Keyboard::read(KEYBOARD_BIN).expect("the recordings read");
        for b in 0..BOARDS.len() {
            for size in [KEY, WIDE, SPACE] {
                for release in [false, true] {
                    let k = KeyParams { board: b, size, release, volume: 1.0, speed: 1.0 };
                    let take = kb.take(&k).unwrap_or_else(|| panic!("{} size {size} release {release}", BOARDS[b]));
                    assert!(take.len() > 100 && take.iter().all(|s| s.abs() <= 1.0));
                }
            }
        }
    }
}
