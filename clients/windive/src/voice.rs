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
/// Talking over the agent through speakers: the microphone opens when it is
/// at least this loud (percent of full scale) and BARGE_OVER_ECHO times
/// the echo heard while the agent spoke, two polls in a row. A headset
/// microphone hears the user far louder than the speakers; Windows reports
/// it as a plain microphone, so its loudness is the only sign (18.12.2026).
const BARGE_PEAK: u32 = 20;
const BARGE_OVER_ECHO: u32 = 3;

/// Whether the microphone, while the agent speaks, hears the user and not
/// the echo: `echo` holds its peaks so far in this reply.
fn barging_in(peak: u32, echo: &[u32]) -> bool {
    let mut e = echo.to_vec();
    e.sort_unstable();
    let typical = e.get(e.len() / 2).copied().unwrap_or(0);
    peak >= BARGE_PEAK.max(typical * BARGE_OVER_ECHO)
}

/// An answer said into Windive's own question, through speakers: loud, and
/// well over the echo of the question. With a headset microphone the
/// speakers are hardly there (0-4 %), and a quick "Ja" was lost each time
/// because the microphone waited for the question to end (22.12.2026).
pub fn answers_over(peak: u32, echo: &[u32]) -> bool {
    let mut e = echo.to_vec();
    e.sort_unstable();
    let high = e.get(e.len() * 9 / 10).copied().unwrap_or(0);
    peak >= ANSWER_OVER_VOICE.max(high * BARGE_OVER_ECHO)
}
const ANSWER_OVER_VOICE: u32 = 10;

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

    /// Stop at once and drop everything queued.
    fn hush(&mut self) {
        // SAFETY: our open device; marks every queued header done.
        unsafe {
            let _ = waveOutReset(self.wave);
        }
        self.reap();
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

/// Louder than this (percent) twice in a row: the answer begins.
const ANSWER_PEAK: u32 = 8;
/// Quiet this long after it: the answer is over.
const ANSWER_QUIET: Duration = Duration::from_millis(800);
const ANSWER_MAX: Duration = Duration::from_secs(6);

/// The answer to an open question, taken from the Live microphone.
#[derive(Default)]
struct AnswerEar {
    pcm: Vec<u8>,
    loud: u8,
    /// When it began, and when it was last loud.
    spoke: Option<(Instant, Instant)>,
}

impl AnswerEar {
    fn push(&mut self, pcm: &[u8], now: Instant) -> Option<Vec<u8>> {
        if pcm.is_empty() {
            return None;
        }
        self.pcm.extend_from_slice(pcm);
        let loud = crate::audio::peak_percent(pcm) >= ANSWER_PEAK;
        self.loud = if loud { self.loud.saturating_add(1) } else { 0 };
        match &mut self.spoke {
            None if self.loud >= 2 => self.spoke = Some((now, now)),
            None => {
                // Half a second before the first loud word is kept.
                let cut = self.pcm.len().saturating_sub(RATE as usize) & !1;
                self.pcm.drain(..cut);
            }
            Some((began, last)) => {
                if loud {
                    *last = now;
                }
                if now - *last >= ANSWER_QUIET || now - *began >= ANSWER_MAX {
                    return Some(std::mem::take(self).pcm);
                }
            }
        }
        None
    }
}

/// Microphone in, voice out, until `stop`. `play`: whether the voice is
/// heard ("Antworten vorlesen"). Errors go to `say`. While a question of
/// Windive's is open (`asked`) the model hears nothing and is silent, and
/// what the user says goes to `answer`.
pub fn run(
    stop: Arc<AtomicBool>,
    play: bool,
    say: impl Fn(String),
    asked: impl Fn() -> bool,
    answer: impl Fn(Vec<u8>),
) {
    use freefall_client_core::runner::{live_feed, live_hushed, live_voice};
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
    let mut headset = crate::act::output_is_headset();
    let mut headset_checked = Instant::now();
    // Mic peaks while the agent spoke (BARGE_*), and loud polls in a row.
    let mut echo: Vec<u32> = Vec::new();
    let mut loud = 0u8;
    let mut mic_said = false;
    let mut answer_ear = AnswerEar::default();
    let mut was_asked = false;
    // The question's own echo, and loud polls in a row over it.
    let mut asked_echo: Vec<u32> = Vec::new();
    let mut over = 0u8;
    while !stop.load(Relaxed) {
        let hushed = live_hushed();
        let voice = live_voice();
        let asking = asked();
        if asking != was_asked {
            was_asked = asking;
            answer_ear = AnswerEar::default();
            asked_echo.clear();
            over = 0;
        }
        if let Some(p) = player.as_mut() {
            if hushed || asking {
                p.hush();
            }
            if !voice.is_empty() && !asking {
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
            // heard as the user and interrupt it. Headphones or a headset
            // cannot be heard: then the microphone stays open and the user
            // can talk over the agent ("Stopp, kürzer bitte" went unheard,
            // 18.12.2026). Checked every few seconds: a headset may be
            // plugged in or taken off mid-session.
            if headset_checked.elapsed() > Duration::from_secs(3) {
                headset = crate::act::output_is_headset();
                headset_checked = Instant::now();
            }
            if asking {
                let open = headset || (Instant::now() >= deaf_until && !crate::speak::speaking());
                if !open && !pcm.is_empty() {
                    let peak = crate::audio::peak_percent(&pcm);
                    if answers_over(peak, &asked_echo) {
                        over += 1;
                    } else {
                        over = 0;
                        asked_echo.push(peak);
                    }
                    if over >= 2 {
                        crate::speak::stop();
                        deaf_until = Instant::now();
                    }
                }
                if open || over > 0 {
                    if let Some(pcm) = answer_ear.push(&pcm, Instant::now()) {
                        answer(pcm);
                    }
                } else {
                    answer_ear = AnswerEar::default();
                }
            } else if headset || Instant::now() >= deaf_until {
                echo.clear();
                loud = 0;
                live_feed(&pcm);
            } else if !pcm.is_empty() {
                let peak = crate::audio::peak_percent(&pcm);
                loud = if barging_in(peak, &echo) { loud + 1 } else { 0 };
                if loud >= 2 {
                    // The user talks over the agent: listen again now.
                    deaf_until = Instant::now();
                    live_feed(&pcm);
                } else if echo.len() < 400 {
                    echo.push(peak);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[cfg(test)]
mod barge_tests {
    use super::{AnswerEar, barging_in};
    use std::time::{Duration, Instant};

    #[test]
    fn a_quick_answer_is_heard_over_the_question() {
        // A headset microphone hears the speakers with 0-4 percent.
        let echo = [0, 1, 1, 2, 1, 0, 0, 4, 1, 0, 0, 1];
        assert!(super::answers_over(15, &echo));
        assert!(!super::answers_over(5, &echo));
        // A desk microphone hears Windive itself: only a much louder voice.
        let echo = [20, 25, 30, 22, 28, 31, 24, 26, 29, 27];
        assert!(!super::answers_over(35, &echo));
        assert!(super::answers_over(95, &echo));
    }

    #[test]
    fn an_answer_in_live_is_cut_out_of_the_silence() {
        let poll = |peak: i16| peak.to_le_bytes().repeat(1200); // 50 ms
        let mut ear = AnswerEar::default();
        let t = Instant::now();
        let mut got = None;
        for i in 0..80u32 {
            let p = if (40..45).contains(&i) { 8000 } else { 50 };
            if let Some(pcm) = ear.push(&poll(p), t + Duration::from_millis(50 * u64::from(i))) {
                got = Some((i, pcm));
                break;
            }
        }
        let (i, pcm) = got.expect("heard");
        assert_eq!(i, 60, "0.8 s after the last loud poll");
        assert!(pcm.len() < 24_000 * 2 * 2, "the long silence before it is gone");
        // One click is no answer.
        let mut ear = AnswerEar::default();
        for i in 0..60u32 {
            let p = if i == 20 { 20_000 } else { 50 };
            assert!(
                ear.push(&poll(p), t + Duration::from_millis(50 * u64::from(i)))
                    .is_none()
            );
        }
    }

    #[test]
    fn a_close_voice_breaks_through_and_the_echo_does_not() {
        let echo = [3, 4, 5, 4, 3, 6, 4];
        assert!(barging_in(35, &echo));
        assert!(!barging_in(9, &echo));
        // Loud speakers right at the microphone: their echo sets the bar.
        let loud_echo = [18, 22, 25, 20, 19];
        assert!(!barging_in(30, &loud_echo));
        assert!(barging_in(70, &loud_echo));
        // Nothing heard yet: only clearly loud speech counts.
        assert!(!barging_in(15, &[]));
        assert!(barging_in(25, &[]));
    }
}
