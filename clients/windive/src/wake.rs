//! The wake word: "Hey Jarvis" or the user's own code word, then speak, no
//! key needed.
//!
//! An `Ear` keeps the microphone open and streams it to `py/wake.py` (local
//! openWakeWord models in the brain's Python). On "wake" it records what
//! follows until the speaker pauses; that recording then goes the same way
//! as push to talk. Before the wake word nothing leaves the PC.
//!
//! The Python side needs numpy, onnxruntime and three model files (about
//! 115 MB) in `%APPDATA%\Windive\wake`, set up once when the wake word is
//! switched on.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use crate::{audio, settings};

const SCRIPT: &str = include_str!("py/wake.py");

/// Louder than this (percent of full scale) in a 50 ms poll counts as
/// speech after the wake word.
const SPEECH_PEAK: u32 = 6;
/// The request is over after this much quiet following speech. 1.3 s cut
/// a thinking pause: "Erinnere mich in zehn Minuten … an den Tee" became a
/// reminder without the tea (18.12.2026, headset test). People pause for
/// about two seconds mid-sentence; past that they are done.
const PAUSE: Duration = Duration::from_millis(2400);
/// Conversation mode: this loud (percent) in two polls in a row starts a
/// request without the wake word. A little above SPEECH_PEAK: a single
/// click or a far-away voice should not.
const FOLLOW_PEAK: u32 = 8;
/// Audio kept from before the speech began, so the first word is whole.
const PRE_ROLL_BYTES: usize = audio::RATE as usize * 2 * 2 / 5; // 0.4 s
/// Nothing said after the wake word: give up.
/// The same after a question: "Ja" needs no thinking pause.
const ANSWER_PAUSE: Duration = Duration::from_millis(800);
/// Dictating: every sentence goes in at once, a thinking pause does no harm
/// (desk.rs hears it again together with what follows).
const DICTATION_PAUSE: Duration = Duration::from_millis(700);
/// Someone talks on and on: a short breath is enough after this long.
const DICTATION_LONG: Duration = Duration::from_secs(7);
const BREATH: Duration = Duration::from_millis(300);
const NO_SPEECH: Duration = Duration::from_secs(5);
/// The longest request after the wake word. 15 s cut a detailed request
/// in the middle (18.12.2026); push to talk allows 120 s.
const LONGEST: Duration = Duration::from_secs(60);
/// The background sound: the 20th percentile of the last 2 s of 50 ms
/// peaks (the pauses between words, or a video under them). Speech must
/// be this many times louder. With a YouTube video playing, "louder than
/// 6 %" was always true, every capture ran to its limit and took the
/// video's words along (17.12.2026).
const FLOOR_POLLS: usize = 40;
const OVER_FLOOR: u32 = 2;

/// Whether a capture after the wake word is over: a pause after speech,
/// nothing said at all, or the longest request reached.
fn capture_done(spoke: bool, running: Duration, quiet: Duration, pause: Duration) -> bool {
    (if spoke { quiet >= pause } else { running >= NO_SPEECH }) || running >= LONGEST
}

/// The background level in percent from recent poll peaks (see FLOOR_POLLS).
fn floor_of(peaks: &std::collections::VecDeque<u32>) -> u32 {
    if peaks.len() < 10 {
        return 0;
    }
    let mut v: Vec<u32> = peaks.iter().copied().collect();
    v.sort_unstable();
    v[v.len() / 5]
}

pub fn dir() -> Option<PathBuf> {
    Some(settings::dir()?.join("wake"))
}

/// The packages (numpy, onnxruntime, onnx-asr) for the Python Windive runs:
/// one folder per Python version. Compiled packages for 3.12 do not load in
/// 3.13, and when a Windive update brought 3.13 the wake word and the local
/// speech recognition went silent without a word (18.12.2026). A new
/// Python finds its folder missing, and the setup runs again.
pub fn libs() -> Option<PathBuf> {
    Some(dir()?.join(tag().map_or_else(|| "libs".to_string(), |t| format!("libs-{t}"))))
}

/// The version of the Python Windive runs, asked once: the DLLs beside it
/// may be left over from another one, older or newer (22.12.2026).
fn tag() -> Option<String> {
    static TAG: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    TAG.get_or_init(|| {
        let python = crate::ui::python()?;
        asked_tag(&python).or_else(|| python_tag(&python))
    })
    .clone()
}

fn asked_tag(python: &Path) -> Option<String> {
    let mut cmd = Command::new(python);
    cmd.args(["-I", "-c", "import sys; print('cp%d%d' % sys.version_info[:2])"])
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && t.starts_with("cp3")).then_some(t)
}

/// Whether the packages in `libs` were built for this Python: a folder may
/// carry the right name and hold the wrong ones.
pub fn libs_fit(libs: &Path) -> bool {
    tag().is_none_or(|t| built_for(libs, &t))
}

fn built_for(libs: &Path, tag: &str) -> bool {
    libs.join("numpy")
        .join("_core")
        .join(format!("_multiarray_umath.{tag}-win_amd64.pyd"))
        .is_file()
}

/// Without an answer from Python itself: "cp313" for one whose folder holds python313.dll. The newest counts:
/// an update leaves the DLL of the Python before it in place (19.12.2026).
pub fn python_tag(python: &Path) -> Option<String> {
    let minor = std::fs::read_dir(python.parent()?).ok()?.flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        name.strip_prefix("python3")?.strip_suffix(".dll")?.parse::<u32>().ok()
    });
    minor.max().map(|m| format!("cp3{m}"))
}

/// Whether the one-time setup has run (for the Python Windive runs).
pub fn ready() -> bool {
    dir().is_some_and(|d| d.join("models").join("hey_jarvis_v0.1.onnx").is_file())
        && libs().is_some_and(|l| l.join("onnxruntime").is_dir() && l.join("numpy").is_dir() && libs_fit(&l))
}

fn command(python: &Path, dir: &Path, what: &str) -> Command {
    let mut cmd = Command::new(python);
    cmd.args(["-I", "-B", "-c", SCRIPT]).arg(dir).arg(what);
    if let Some(libs) = libs() {
        cmd.env("WINDIVE_WAKE_LIBS", libs);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Downloads the models (checked against fixed SHA-256 sums) and installs
/// numpy + onnxruntime. Blocks for a minute or so: call it off the UI thread.
pub fn install(python: &Path) -> Result<(), String> {
    let dir = dir().ok_or("kein APPDATA")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = command(python, &dir, "setup")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    if out.status.success() && text.lines().any(|l| l == "ok") {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = text
            .lines()
            .chain(err.lines())
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("");
        Err(format!("Einrichtung fehlgeschlagen: {line}"))
    }
}

/// Where the own code word lives: the takes while it is learned, then
/// only its templates (`head.npz`, numbers, no audio).
pub fn keyword_dir() -> Option<PathBuf> {
    Some(dir()?.join("keyword"))
}

/// Whether an own code word has been learned.
pub fn has_keyword() -> bool {
    keyword_dir().is_some_and(|d| d.join("head.npz").is_file())
}

/// How Windive names the word to the user.
pub fn word_name() -> &'static str {
    if has_keyword() {
        "dein Codewort (oder „Hey Jarvis“)"
    } else {
        "„Hey Jarvis“"
    }
}

/// Learn the own code word from five takes and one ordinary sentence
/// (PCM16 24 kHz). The takes are deleted afterwards, kept or not: only the
/// templates stay. Blocks for a few seconds: call it off the UI thread.
pub fn learn(python: &Path, takes: &[Vec<u8>], other: &[u8]) -> Result<String, String> {
    let dir = dir().ok_or("kein APPDATA")?;
    let kw = dir.join("keyword");
    std::fs::create_dir_all(&kw).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for (i, pcm) in takes.iter().enumerate() {
        files.push((kw.join(format!("word{}.pcm", i + 1)), pcm.as_slice()));
    }
    files.push((kw.join("other1.pcm"), other));
    for (path, pcm) in &files {
        std::fs::write(path, pcm).map_err(|e| e.to_string())?;
    }
    let out = command(python, &dir, "enroll").stdin(Stdio::null()).output();
    for (path, _) in &files {
        let _ = std::fs::remove_file(path);
    }
    let out = out.map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    match text
        .lines()
        .rev()
        .find(|l| l.starts_with("ok ") || l.starts_with("error "))
    {
        Some(l) if l.starts_with("ok ") => Ok(l[3..].to_string()),
        Some(l) => Err(l[6..].to_string()),
        None => Err("das Einlernen lief nicht durch".into()),
    }
}

/// What the listener reports, from its own thread.
pub enum Event {
    Ready,
    Wake,
    Error(String),
}

struct Capture {
    pcm: Vec<u8>,
    since: Instant,
    spoke: Option<Instant>,
    quiet_since: Instant,
    /// The speech level, fixed when the capture began. Measured on, the
    /// background level took in the user's own voice: after a few seconds
    /// of talking their speech counted as quiet and a long request ended
    /// in the middle (18.12.2026).
    speech: u32,
}

/// The always-open microphone (UI thread only, like `audio::Recorder`).
pub struct Ear {
    rec: audio::Recorder,
    child: Child,
    tx: Option<Sender<Vec<u8>>>,
    capture: Option<Capture>,
    /// Conversation mode: until then speech starts a request by itself.
    follow_until: Option<Instant>,
    /// A question is open: what comes is a short answer.
    pub answer: bool,
    /// A dictation runs: short pauses.
    pub dictation: bool,
    /// The sound goes to a headset: Windive's voice does not reach the
    /// microphone, so an answer may fall into its question.
    pub headset: bool,
    pre: Vec<u8>,
    loud: u8,
    /// The microphone's peaks while Windive read its question.
    echo: Vec<u32>,
    /// Peaks of the last polls (percent), for the background level.
    peaks: std::collections::VecDeque<u32>,
}

impl Ear {
    /// Starts the microphone and the listener; `on_event` is called from the
    /// listener's reader thread.
    pub fn start(python: &Path, on_event: impl Fn(Event) + Send + 'static) -> Result<Ear, String> {
        let dir = dir().ok_or("kein APPDATA")?;
        // The microphone first: without it no listener is started (one was
        // left running before and announced "Startwort an" for nothing).
        let rec = audio::Recorder::start()?;
        let mut child = command(python, &dir, "listen")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Startwort-Erkennung startete nicht: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("kein stdin")?;
        let stdout = child.stdout.take().ok_or("kein stdout")?;
        let (tx, rx) = channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for chunk in rx {
                if stdin.write_all(&chunk).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line == "ready" {
                    on_event(Event::Ready);
                } else if line.starts_with("wake ") {
                    on_event(Event::Wake);
                } else if let Some(e) = line.strip_prefix("error ") {
                    on_event(Event::Error(e.to_string()));
                }
            }
        });
        Ok(Ear {
            rec,
            child,
            tx: Some(tx),
            capture: None,
            follow_until: None,
            answer: false,
            dictation: false,
            headset: false,
            pre: Vec::new(),
            loud: 0,
            echo: Vec::new(),
            peaks: std::collections::VecDeque::new(),
        })
    }

    /// The wake word was heard: keep what comes next.
    pub fn begin_capture(&mut self) {
        let now = Instant::now();
        self.capture = Some(Capture {
            pcm: Vec::new(),
            since: now,
            spoke: None,
            quiet_since: now,
            speech: self.speech_level(),
        });
    }

    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    /// Keep listening without the wake word for `d` from now.
    pub fn follow(&mut self, d: Duration) {
        self.follow_until = Some(Instant::now() + d);
    }

    pub fn end_follow(&mut self) {
        self.follow_until = None;
        self.pre.clear();
        self.loud = 0;
    }

    pub fn following(&self) -> bool {
        self.follow_until.is_some_and(|t| Instant::now() < t)
    }

    /// Every 50 ms: hand new audio to the listener, or to the capture.
    /// Returns the request's audio once the speaker paused, or an empty
    /// Vec when nothing was said.
    /// The microphone stopped delivering (see `audio::Recorder::stalled`).
    pub fn stalled(&self) -> bool {
        self.rec.stalled()
    }

    /// Louder than this (percent) counts as speech, over the background now.
    fn speech_level(&self) -> u32 {
        SPEECH_PEAK.max(floor_of(&self.peaks) * OVER_FLOOR)
    }

    pub fn poll(&mut self) -> Option<Vec<u8>> {
        self.rec.poll();
        let fresh = std::mem::take(&mut self.rec.pcm);
        if !fresh.is_empty() && self.capture.is_none() {
            // The background is measured between requests only (Capture::speech).
            if self.peaks.len() >= FLOOR_POLLS {
                self.peaks.pop_front();
            }
            self.peaks.push_back(audio::peak_percent(&fresh));
        }
        let level = self.speech_level();
        let pause = if self.answer { ANSWER_PAUSE } else { PAUSE };
        let Some(c) = self.capture.as_mut() else {
            let started = self.follow_start(&fresh);
            if let Some(tx) = &self.tx
                && !fresh.is_empty()
            {
                let _ = tx.send(fresh);
            }
            if let Some(pcm) = started {
                let now = Instant::now();
                self.capture = Some(Capture {
                    pcm,
                    since: now,
                    spoke: Some(now),
                    quiet_since: now,
                    speech: level,
                });
            }
            return None;
        };
        let now = Instant::now();
        if audio::peak_percent(&fresh) >= c.speech {
            c.spoke.get_or_insert(now);
            c.quiet_since = now;
        }
        c.pcm.extend_from_slice(&fresh);
        let pause = match () {
            () if self.answer || !self.dictation => pause,
            () if now - c.since > DICTATION_LONG => BREATH,
            () => DICTATION_PAUSE,
        };
        let done = capture_done(c.spoke.is_some(), now - c.since, now - c.quiet_since, pause);
        if !done {
            return None;
        }
        let c = self.capture.take()?;
        Some(if c.spoke.is_some() { c.pcm } else { Vec::new() })
    }
}

impl Ear {
    /// Conversation mode: the audio so far when speech just began, else None.
    fn follow_start(&mut self, fresh: &[u8]) -> Option<Vec<u8>> {
        let over_voice = crate::speak::speaking() && !(self.answer && self.headset);
        if !over_voice {
            self.echo.clear();
        }
        if !self.following() || over_voice && !self.answer {
            self.pre.clear();
            self.loud = 0;
            return None;
        }
        self.pre.extend_from_slice(fresh);
        if self.pre.len() > PRE_ROLL_BYTES {
            let cut = (self.pre.len() - PRE_ROLL_BYTES) & !1; // whole samples
            self.pre.drain(..cut);
        }
        let follow = FOLLOW_PEAK.max(floor_of(&self.peaks) * (OVER_FLOOR + 1));
        let peak = audio::peak_percent(fresh);
        let speech = if over_voice {
            crate::voice::answers_over(peak, &self.echo)
        } else {
            peak >= follow
        };
        if over_voice && !speech && !fresh.is_empty() {
            self.echo.push(peak);
        }
        self.loud = if speech { self.loud.saturating_add(1) } else { 0 };
        (self.loud >= 2).then(|| {
            self.loud = 0;
            if over_voice {
                crate::speak::stop();
            }
            std::mem::take(&mut self.pre)
        })
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        self.tx.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod floor_tests {
    use super::*;

    #[test]
    fn the_floor_follows_a_video_under_the_words() {
        let quiet: std::collections::VecDeque<u32> = std::iter::repeat_n(1, 40).collect();
        assert!(SPEECH_PEAK.max(floor_of(&quiet) * OVER_FLOOR) == SPEECH_PEAK);
        // A video at 10-14 %, speech on top at 40 %.
        let video: std::collections::VecDeque<u32> =
            (0..40).map(|i| if i % 3 == 0 { 40 } else { 10 + i % 5 }).collect();
        let speech = SPEECH_PEAK.max(floor_of(&video) * OVER_FLOOR);
        assert!(speech > 14 && speech < 40, "{speech}");
        assert_eq!(floor_of(&std::iter::repeat_n(50, 5).collect()), 0, "too few polls");
    }
}

#[cfg(test)]
mod python_tag_tests {
    #[test]
    fn the_python_version_comes_from_its_dll() {
        let dir = std::env::temp_dir().join(format!("windive-pytag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("python3.dll"), b"").unwrap();
        std::fs::write(dir.join("python312.dll"), b"").unwrap(); // left by an update
        std::fs::write(dir.join("python313.dll"), b"").unwrap();
        let tag = super::python_tag(&dir.join("python.exe"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(tag.as_deref(), Some("cp313"));
    }

    #[test]
    fn packages_for_another_python_do_not_count() {
        let dir = std::env::temp_dir().join(format!("windive-libs-{}", std::process::id()));
        let core = dir.join("numpy").join("_core");
        std::fs::create_dir_all(&core).unwrap();
        std::fs::write(core.join("_multiarray_umath.cp313-win_amd64.pyd"), b"").unwrap();
        let (old, new) = (super::built_for(&dir, "cp312"), super::built_for(&dir, "cp313"));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!old && new);
    }
}

#[cfg(test)]
mod capture_tests {
    use super::{ANSWER_PAUSE, PAUSE};
    use std::time::Duration;

    fn capture_done(spoke: bool, running: Duration, quiet: Duration) -> bool {
        super::capture_done(spoke, running, quiet, PAUSE)
    }

    #[test]
    fn an_answer_is_taken_without_a_thinking_pause() {
        assert!(super::capture_done(true, S(1_400), S(800), ANSWER_PAUSE));
        assert!(!capture_done(true, S(1_400), S(800)));
    }

    const S: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn a_thinking_pause_and_a_long_request_do_not_end_it() {
        // "Erinnere mich in zehn Minuten … (2 s) … an den Tee": still listening.
        assert!(!capture_done(true, S(4_000), S(2_000)));
        // A detailed 20 s request, quiet only between words.
        assert!(!capture_done(true, S(20_000), S(400)));
        // Done once the speaker stops, or at the limit.
        assert!(capture_done(true, S(6_000), S(2_500)));
        assert!(capture_done(true, S(60_000), S(0)));
        // Nothing said after the wake word.
        assert!(!capture_done(false, S(3_000), S(3_000)));
        assert!(capture_done(false, S(5_000), S(5_000)));
    }
}
