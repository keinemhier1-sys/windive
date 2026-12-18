//! Push to talk: the microphone while the shortcut is held, as PCM16
//! 24 kHz mono (what Freefall's speech-to-text takes), and the transcript
//! from Freefall's own speech code in the brain's Python.
//!
//! Recording is waveIn through the wave mapper, which converts from the
//! device's format; the buffers are polled from the UI thread's timer, no
//! callback thread.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEIN, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveInAddBuffer,
    waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart, waveInUnprepareHeader,
};

pub const RATE: u32 = 24_000;
/// 100 ms per buffer, 20 buffers: two seconds of slack between polls.
const BUF_BYTES: usize = (RATE as usize) * 2 / 10;
const BUFFERS: usize = 20;
/// Freefall transcribes at most 120 s per push to talk.
const MAX_BYTES: usize = RATE as usize * 2 * 120;

pub struct Recorder {
    wave: HWAVEIN,
    // Boxed so their addresses stay put while waveIn writes into them: the
    // Vec grows (and moves its elements) while buffers are already queued.
    #[allow(clippy::vec_box)]
    headers: Vec<Box<WAVEHDR>>,
    data: Vec<Box<[u8; BUF_BYTES]>>,
    pub pcm: Vec<u8>,
    /// Bytes into `pcm` where the first non-zero sample came: a Bluetooth
    /// headset delivers exact silence while it switches to its hands-free
    /// profile, often for one to three seconds.
    pub sound_at: Option<usize>,
    /// When waveIn last handed back a buffer.
    last_data: Instant,
}

// SAFETY: waveIn handles may be used from any thread; a Recorder is only
// ever moved whole (to close it off the UI thread), never shared.
unsafe impl Send for Recorder {}

impl Recorder {
    /// Open the default microphone and start recording.
    pub fn start() -> Result<Recorder, String> {
        let fmt = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut wave = HWAVEIN::default();
        // SAFETY: valid out pointer and format; no callback.
        let r = unsafe { waveInOpen(Some(&mut wave), WAVE_MAPPER, &fmt, None, None, CALLBACK_NULL) };
        if r != 0 {
            return Err(open_error(r));
        }
        let mut rec = Recorder {
            wave,
            headers: Vec::new(),
            data: Vec::new(),
            pcm: Vec::new(),
            sound_at: None,
            last_data: Instant::now(),
        };
        for _ in 0..BUFFERS {
            let mut data = Box::new([0u8; BUF_BYTES]);
            let mut hdr = Box::new(WAVEHDR {
                lpData: windows::core::PSTR(data.as_mut_ptr()),
                dwBufferLength: BUF_BYTES as u32,
                ..Default::default()
            });
            // SAFETY: header and data are boxed and live as long as rec.
            unsafe {
                waveInPrepareHeader(wave, hdr.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
                waveInAddBuffer(wave, hdr.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
            }
            rec.headers.push(hdr);
            rec.data.push(data);
        }
        // SAFETY: an open device with buffers queued.
        let r = unsafe { waveInStart(wave) };
        if r != 0 {
            return Err(format!("Aufnahme startete nicht (Fehler {r})"));
        }
        Ok(rec)
    }

    /// Take the buffers waveIn has filled and queue them again.
    pub fn poll(&mut self) {
        for h in self.headers.iter_mut() {
            if h.dwFlags & WHDR_DONE != 0 {
                let n = h.dwBytesRecorded as usize;
                // SAFETY: waveIn wrote n bytes into lpData, which points into
                // a live boxed buffer of BUF_BYTES.
                let bytes = unsafe { std::slice::from_raw_parts(h.lpData.0, n.min(BUF_BYTES)) };
                self.last_data = Instant::now();
                if self.sound_at.is_none()
                    && let Some(i) = first_sound(bytes)
                {
                    self.sound_at = Some(self.pcm.len() + i);
                }
                if self.pcm.len() + bytes.len() <= MAX_BYTES {
                    self.pcm.extend_from_slice(bytes);
                }
                h.dwFlags &= !WHDR_DONE;
                h.dwBytesRecorded = 0;
                // SAFETY: the header is prepared and owned by this recorder.
                unsafe {
                    waveInAddBuffer(self.wave, h.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
                }
            }
        }
    }

    /// The device is gone: no buffer back for 3 s. waveIn stays bound to
    /// the device it opened: when a Bluetooth headset's battery ran out, the
    /// always-open microphone heard nothing from then on, although a webcam
    /// microphone had become the default (17.12.2026). Opening anew takes
    /// the default. Exact zeros are no sign: a webcam microphone (Logi
    /// C525) gates silence to zeros, and "15 s of zeros" reopened it in
    /// every quiet room.
    pub fn stalled(&self) -> bool {
        self.last_data.elapsed() > Duration::from_secs(3)
    }

    /// Everything recorded since the last call (Live mode streams it).
    pub fn take(&mut self) -> Vec<u8> {
        self.sound_at = None;
        std::mem::take(&mut self.pcm)
    }

    /// Stop and return everything recorded.
    pub fn finish(mut self) -> Vec<u8> {
        // SAFETY: reset marks every queued buffer done (partly filled ones
        // keep their bytes), so the last poll collects them.
        unsafe {
            waveInReset(self.wave);
        }
        self.poll_final();
        std::mem::take(&mut self.pcm)
    }

    fn poll_final(&mut self) {
        for h in self.headers.iter() {
            if h.dwFlags & WHDR_DONE != 0 && h.dwBytesRecorded > 0 {
                let n = (h.dwBytesRecorded as usize).min(BUF_BYTES);
                // SAFETY: as in poll.
                let bytes = unsafe { std::slice::from_raw_parts(h.lpData.0, n) };
                if self.pcm.len() + n <= MAX_BYTES {
                    self.pcm.extend_from_slice(bytes);
                }
            }
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // SAFETY: stop, release every header, close; the boxes outlive this.
        unsafe {
            waveInReset(self.wave);
            for h in self.headers.iter_mut() {
                waveInUnprepareHeader(self.wave, h.as_mut(), std::mem::size_of::<WAVEHDR>() as u32);
            }
            waveInClose(self.wave);
        }
    }
}

/// Byte offset of the first non-zero sample.
fn first_sound(pcm: &[u8]) -> Option<usize> {
    pcm.chunks_exact(2).position(|b| b != [0, 0]).map(|i| i * 2)
}

/// Seconds of PCM16 24 kHz mono in `bytes`.
pub fn seconds(bytes: usize) -> f64 {
    bytes as f64 / (f64::from(RATE) * 2.0)
}

/// The loudest sample, in percent of full scale.
pub fn peak_percent(pcm: &[u8]) -> u32 {
    let peak = pcm
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
        .max()
        .unwrap_or(0);
    (u32::from(peak) * 100 / 32768).min(100)
}

/// Freefall's speech code, run in the brain's Python: silence is never sent
/// anywhere (heard_speech), noise tags are dropped (clean_transcript).
const STT_SCRIPT: &str = r#"
import sys, asyncio
if sys.argv[3]:
    sys.path.insert(0, sys.argv[3])
from freefall.config import Config
from freefall.audio.stt import make_stt
from freefall.audio.utterance import heard_speech, clean_transcript
pcm = sys.stdin.buffer.read()
if not heard_speech(pcm, 24000):
    sys.exit(0)
cfg = Config()
cfg.stt_language = sys.argv[2]
text = asyncio.run(make_stt(sys.argv[1], cfg).transcribe(pcm, 24000))
sys.stdout.buffer.write(clean_transcript(text or "").encode("utf-8"))
"#;

/// The speech service for the keys that are set, as Freefall names it.
pub fn stt_spec(has_key: impl Fn(&str) -> bool) -> Option<&'static str> {
    if has_key("DEEPSEEK_API_KEY") {
        Some("deepseek:asr")
    } else if has_key("OPENAI_API_KEY") {
        Some("openai:gpt-4o-mini-transcribe")
    } else {
        None
    }
}

/// Transcribe `pcm` with `spec` in `language` (ISO 639-1). Empty: nothing
/// was said.
/// Longest wait for the cloud speech recognition.
const STT_LONGEST: std::time::Duration = std::time::Duration::from_secs(40);

pub fn transcribe(
    python: &Path,
    src: Option<&Path>,
    spec: &str,
    language: &str,
    keys: &[(&str, String)],
    pcm: &[u8],
) -> Result<String, String> {
    let mut cmd = Command::new(python);
    cmd.args(["-I", "-B", "-c", STT_SCRIPT, spec, language])
        .arg(src.map(|p| p.as_os_str()).unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in keys {
        cmd.env(k, v);
    }
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Spracherkennung startete nicht: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(pcm).map_err(|e| format!("Spracherkennung: {e}"))?;
    }
    // A cloud service that never answers left the panel on "verstehe …"
    // for minutes, and every later request queued behind it (18.12.2026).
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let pid = child.id();
    let late = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let late = late.clone();
        std::thread::spawn(move || {
            use std::os::windows::process::CommandExt;
            if wait.recv_timeout(STT_LONGEST).is_err() {
                late.store(true, std::sync::atomic::Ordering::Relaxed);
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .creation_flags(0x0800_0000)
                    .status();
            }
        });
    }
    let out = child.wait_with_output().map_err(|e| format!("Spracherkennung: {e}"));
    let _ = done.send(());
    let out = out?;
    if late.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(format!(
            "Die Spracherkennung hat in {} Sekunden nicht geantwortet. Bitte noch einmal sagen oder tippen.",
            STT_LONGEST.as_secs()
        ));
    }
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("unbekannter Fehler");
        return Err(format!("Spracherkennung fehlgeschlagen: {last}"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[allow(clippy::items_after_test_module)]
#[cfg(test)]
mod mic_tests {
    /// Needs a microphone: cargo test -p windive mic -- --ignored
    #[test]
    #[ignore]
    fn mic_opens_twice_at_once() {
        let a = super::Recorder::start();
        let b = super::Recorder::start();
        assert!(a.is_ok(), "erste Öffnung: {:?}", a.err());
        assert!(b.is_ok(), "zweite Öffnung: {:?}", b.err());
    }
}

/// waveInOpen's codes in words: 2 (no device) is the usual one right after
/// start, while a Bluetooth headset is still connecting.
fn open_error(code: u32) -> String {
    match code {
        2 | 6 => "noch kein Mikrofon verbunden (Bluetooth-Kopfhörer noch nicht da?)".into(),
        4 => "das Mikrofon ist gerade von einem anderen Programm belegt".into(),
        _ => format!("Mikrofon ließ sich nicht öffnen (Fehler {code}). Ist eins angeschlossen und erlaubt?"),
    }
}
