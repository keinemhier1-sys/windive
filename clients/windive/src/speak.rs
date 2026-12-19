//! Answers read aloud ("Antworten vorlesen", off by default as on the Mac):
//! the Windows voice for the system language (SAPI), on this PC, no key and
//! no network. One thread owns the voice; a new answer cuts off the last,
//! and talking (push to talk, the wake word) or a new task stops it.

use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use windows::Win32::Media::Speech::{
    ISpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SPRS_DONE, SPVOICESTATUS, SpVoice,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::PCWSTR;

static VOICE: Mutex<Option<Sender<String>>> = Mutex::new(None);
/// Until when the voice is (about) talking: the conversation mode must not
/// take Windive's own words for the user's.
static TALKING_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether Windive's voice may still be audible (an estimate: about 75 ms
/// a character, plus a short tail for the room).
pub fn speaking() -> bool {
    TALKING_UNTIL
        .lock()
        .ok()
        .and_then(|t| *t)
        .is_some_and(|t| Instant::now() < t)
}

fn talking_for(chars: usize) {
    if let Ok(mut t) = TALKING_UNTIL.lock() {
        *t = (chars > 0).then(|| Instant::now() + Duration::from_millis(75 * chars as u64 + 700));
    }
}

/// The voice ended: only the room's tail is left.
fn through() {
    if let Ok(mut t) = TALKING_UNTIL.lock() {
        let tail = Instant::now() + Duration::from_millis(250);
        *t = t.map(|until| until.min(tail));
    }
}

fn sender() -> Option<Sender<String>> {
    let mut v = VOICE.lock().ok()?;
    if v.is_none() {
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            // SAFETY: COM for this thread only; the voice lives on it.
            let voice: Option<ISpVoice> = unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                CoCreateInstance(&SpVoice, None, CLSCTX_ALL).ok()
            };
            let Some(voice) = voice else { return };
            let mut next = rx.recv().ok();
            while let Some(text) = next.take() {
                let w: Vec<u16> = text.encode_utf16().chain([0]).collect();
                let flags = SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0;
                // SAFETY: a NUL-terminated string that outlives the call
                // (SAPI copies it for an async speak).
                unsafe {
                    let _ = voice.Speak(PCWSTR(w.as_ptr()), flags as u32, None);
                }
                // The estimate of talking_for is too long for a fast voice:
                // a quick "Nein" after a question was not heard (19.12.2026).
                // The voice itself says when it is through.
                next = loop {
                    match rx.recv_timeout(Duration::from_millis(50)) {
                        Ok(t) => break Some(t),
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break None,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    let mut st = SPVOICESTATUS::default();
                    // SAFETY: valid out-pointer; no bookmark asked for.
                    let asked = unsafe { voice.GetStatus(&mut st, std::ptr::null_mut()) }.is_ok();
                    if asked && st.dwRunningState == SPRS_DONE.0 as u32 {
                        through();
                        break rx.recv().ok();
                    }
                };
            }
        });
        *v = Some(tx);
    }
    v.clone()
}

/// Read `text` aloud, cutting off whatever is being read.
pub fn say(text: &str) {
    let t = clean(text);
    if t.is_empty() {
        return;
    }
    talking_for(t.chars().count());
    if let Some(tx) = sender() {
        let _ = tx.send(t);
    }
}

/// Stop reading at once.
pub fn stop() {
    let running = VOICE.lock().map(|v| v.is_some()).unwrap_or(false);
    talking_for(0);
    if running && let Some(tx) = sender() {
        // An empty purge-before-speak silences the voice.
        let _ = tx.send(" ".into());
    }
}

/// `text` in a German voice into a WAV file (24 kHz mono PCM16), unheard.
pub fn to_file(text: &str, path: &std::path::Path) -> windows::core::Result<()> {
    use windows::Win32::Media::Audio::{WAVE_FORMAT_PCM, WAVEFORMATEX};
    use windows::Win32::Media::Speech::{ISpStream, SPF_IS_XML, SPFM_CREATE_ALWAYS, SpStream};
    // SPDFID_WaveFormatEx (sapi.h)
    const WAVE: windows::core::GUID = windows::core::GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let file: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    let xml: Vec<u16> = format!("<voice required=\"Language=407\">{text}</voice>")
        .encode_utf16()
        .chain([0])
        .collect();
    let fmt = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: 24_000,
        nAvgBytesPerSec: 48_000,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    // SAFETY: COM on this thread; NUL-terminated strings and a valid format
    // that outlive the calls (the speech is synchronous).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_ALL)?;
        let stream: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_ALL)?;
        stream.BindToFile(PCWSTR(file.as_ptr()), SPFM_CREATE_ALWAYS, Some(&WAVE), Some(&fmt), 0)?;
        voice.SetOutput(&stream, false)?;
        let spoken = voice.Speak(PCWSTR(xml.as_ptr()), SPF_IS_XML.0 as u32, None);
        stream.Close()?;
        if spoken.is_err() {
            let _ = std::fs::remove_file(path);
        }
        spoken
    }
}

/// Markdown and arrows read badly: plain words only.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| {
            if matches!(c, '*' | '#' | '`' | '_' | '»' | '›' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn markdown_is_not_read_out() {
        assert_eq!(
            super::clean("**Fertig** › `Datei` gespeichert"),
            "Fertig Datei gespeichert"
        );
    }
}
