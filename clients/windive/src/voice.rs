//! Live mode: the agent's voice (PCM16 24 kHz mono from the brain) through
//! waveOut, and the microphone streamed to the live session.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveOutClose, waveOutOpen,
    waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
};

use crate::audio::{RATE, Recorder};

/// The microphone stays deaf this long after the voice ends, so the agent
/// does not hear its own last words from the speakers.
const ECHO_TAIL: Duration = Duration::from_millis(350);

struct Player {
    wave: HWAVEOUT,
    // Boxed so header and samples stay put while waveOut reads them.
    queue: VecDeque<Box<(WAVEHDR, Vec<u8>)>>,
}

unsafe impl Send for Player {}

impl Player {
    fn open() -> Result<Player, String> {
        let fmt = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut wave = HWAVEOUT::default();
        // SAFETY: valid out pointer and format; no callback.
        let r = unsafe { waveOutOpen(Some(&mut wave), WAVE_MAPPER, &fmt, None, None, CALLBACK_NULL) };
        if r != 0 {
            return Err(format!("Lautsprecher ließ sich nicht öffnen (Fehler {r})"));
        }
        Ok(Player {
            wave,
            queue: VecDeque::new(),
        })
    }

    fn play(&mut self, pcm: Vec<u8>) {
        let mut b = Box::new((WAVEHDR::default(), pcm));
        b.0.lpData = windows::core::PSTR(b.1.as_mut_ptr());
        b.0.dwBufferLength = b.1.len() as u32;
        // SAFETY: header and samples are boxed and kept until waveOut is done.
        unsafe {
            waveOutPrepareHeader(self.wave, &mut b.0, std::mem::size_of::<WAVEHDR>() as u32);
            waveOutWrite(self.wave, &mut b.0, std::mem::size_of::<WAVEHDR>() as u32);
        }
        self.queue.push_back(b);
    }

    /// Release what has been played; true while something still plays.
    fn reap(&mut self) -> bool {
        while let Some(b) = self.queue.front_mut() {
            if b.0.dwFlags & WHDR_DONE == 0 {
                break;
            }
            // SAFETY: waveOut is done with this header.
            unsafe {
                waveOutUnprepareHeader(self.wave, &mut b.0, std::mem::size_of::<WAVEHDR>() as u32);
            }
            self.queue.pop_front();
        }
        !self.queue.is_empty()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: stop, release every header, close; the boxes outlive this.
        unsafe {
            waveOutReset(self.wave);
            for b in self.queue.iter_mut() {
                waveOutUnprepareHeader(self.wave, &mut b.0, std::mem::size_of::<WAVEHDR>() as u32);
            }
            waveOutClose(self.wave);
        }
    }
}

/// Microphone in, voice out, until `stop`. `play`: whether the voice is
/// heard ("Antworten vorlesen"). Errors go to `say`.
pub fn run(stop: Arc<AtomicBool>, play: bool, say: impl Fn(String)) {
    use freefall_client_core::runner::{live_feed, live_voice};
    let mut player = if play {
        match Player::open() {
            Ok(p) => Some(p),
            Err(e) => {
                say(e);
                None
            }
        }
    } else {
        None
    };
    let mut rec: Option<Recorder> = None;
    let mut deaf_until = Instant::now();
    let mut mic_said = false;
    while !stop.load(Relaxed) {
        let voice = live_voice();
        if let Some(p) = player.as_mut() {
            if !voice.is_empty() {
                p.play(voice);
            }
            if p.reap() {
                deaf_until = Instant::now() + ECHO_TAIL;
            }
        }
        if rec.as_ref().is_none_or(Recorder::stalled) {
            rec = None;
            match Recorder::start() {
                Ok(r) => rec = Some(r),
                Err(e) => {
                    // Once: a missing microphone would fill the window otherwise.
                    if !mic_said {
                        say(format!("Live hört nichts: {e}"));
                        mic_said = true;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
            }
        }
        if let Some(r) = rec.as_mut() {
            r.poll();
            let pcm = r.take();
            // Half duplex: while the agent speaks, the speakers would be
            // heard as the user and interrupt it.
            if Instant::now() >= deaf_until {
                live_feed(&pcm);
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}
