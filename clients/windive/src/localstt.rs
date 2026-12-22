//! Speech recognition on this PC: Parakeet v3 through Freefall's
//! local_speech (onnx-asr on the CPU). One Python process keeps the model
//! loaded, so a sentence costs the recognition only, not a model load.
//! Nothing of the voice leaves the PC.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

const SCRIPT: &str = include_str!("py/stt.py");
/// Freefall's folder for the model and the size of its largest file
/// (local_speech.MODELS["parakeet:v3"]).
const MODEL_FOLDER: &str = "parakeet-tdt-0.6b-v3-int8";
const ENCODER: (&str, u64) = ("encoder-model.int8.onnx", 636_386_400);
/// What the download costs, for the menu.
pub const SIZE_MB: u32 = 640;
/// The exact recognition on the graphics card (py/stt.py, EXACT).
const EXACT: (&str, &str, u64) = (
    "whisper-large-v3-turbo-windive",
    "encoder_model_quantized.onnx",
    369_974_078,
);
pub const EXACT_MB: u32 = 890;

/// numpy, onnxruntime and onnx-asr: the wake word's package folder, one per
/// Python version (wake::libs).
fn libs() -> Option<PathBuf> {
    crate::wake::libs()
}

fn models_root() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("FREEFALL_MODELS_DIR") {
        return Some(PathBuf::from(d));
    }
    Some(
        PathBuf::from(std::env::var_os("USERPROFILE")?)
            .join(".freefall")
            .join("models"),
    )
}

/// Packages and model are on this PC.
pub fn ready() -> bool {
    let libs_ok = libs()
        .is_some_and(|l| l.join("onnx_asr").is_dir() && l.join("onnxruntime").is_dir() && crate::wake::libs_fit(&l));
    let model_ok = models_root()
        .map(|r| r.join(MODEL_FOLDER).join(ENCODER.0))
        .and_then(|f| f.metadata().ok())
        .is_some_and(|m| m.len() == ENCODER.1);
    libs_ok && model_ok
}

/// The exact model is on this PC.
pub fn exact_ready() -> bool {
    models_root()
        .and_then(|r| r.join(EXACT.0).join(EXACT.1).metadata().ok())
        .is_some_and(|m| m.len() == EXACT.2)
}

fn command(python: &Path, src: Option<&Path>, what: &str) -> Result<Command, String> {
    let libs = libs().ok_or("kein APPDATA")?;
    let mut cmd = Command::new(python);
    cmd.args(["-I", "-B", "-c", SCRIPT])
        .arg(src.map(|p| p.as_os_str()).unwrap_or_default())
        .arg(libs)
        .arg(what);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    Ok(cmd)
}

/// Install the packages and download the model (checked against SHA-256).
/// Minutes: call it off the UI thread. `progress` gets percent of the
/// download.
pub fn install(python: &Path, src: Option<&Path>, progress: impl Fn(u32)) -> Result<(), String> {
    set_up(python, src, "setup", progress)
}

/// The same for the exact recognition; fails with the reason when the
/// graphics card cannot do it.
pub fn install_exact(python: &Path, src: Option<&Path>, progress: impl Fn(u32)) -> Result<(), String> {
    set_up(python, src, "setup-exact", progress)
}

fn set_up(python: &Path, src: Option<&Path>, what: &str, progress: impl Fn(u32)) -> Result<(), String> {
    let mut child = command(python, src, what)?
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Einrichtung startete nicht: {e}"))?;
    let mut ok = false;
    let mut last = u32::MAX;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(p) = line
                .strip_prefix("progress ")
                .and_then(|p| p.trim().parse::<u32>().ok())
            {
                // Every 10 %, not every chunk.
                if p / 10 != last / 10 {
                    last = p;
                    progress(p);
                }
            }
            ok |= line == "ok";
        }
    }
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut err);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if ok && status.success() {
        Ok(())
    } else {
        let why = err
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("unbekannter Fehler");
        Err(format!("Einrichtung der Spracherkennung fehlgeschlagen: {why}"))
    }
}

struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn start(python: &Path, src: Option<&Path>) -> Result<Server, String> {
    // Spoken once by the Windows voice; without it answers are heard like
    // everything else.
    let carrier = models_root()
        .map(|r| r.join("windive-antwort.wav"))
        .filter(|f| f.is_file() || crate::speak::to_file("Die Antwort ist:", f).is_ok())
        .unwrap_or_default();
    let exact = crate::settings::exact_stt_on() && exact_ready();
    let mut child = command(python, src, "serve")?
        .arg(carrier)
        .args(exact.then_some("exact"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Spracherkennung startete nicht: {e}"))?;
    let stdin = child.stdin.take().ok_or("kein stdin")?;
    let mut stdout = BufReader::new(child.stdout.take().ok_or("kein stdout")?);
    let mut line = String::new();
    stdout.read_line(&mut line).map_err(|e| e.to_string())?;
    if exact && line.trim() == "ready" {
        crate::ui::line("🎙 Die Grafikkarte macht gerade nicht mit, die einfache Spracherkennung hilft aus.".into());
    }
    if !line.starts_with("ready") {
        let _ = child.kill();
        return Err("Die Spracherkennung auf diesem PC ließ sich nicht laden.".into());
    }
    Ok(Server { child, stdin, stdout })
}

/// Load the model now, so the first sentence does not wait for it.
pub fn warm(python: PathBuf, src: Option<PathBuf>) {
    std::thread::spawn(move || {
        let mut s = SERVER.lock().unwrap_or_else(|e| e.into_inner());
        if s.is_none() {
            *s = start(&python, src.as_deref()).ok();
        }
    });
}

/// End the process (the setting was switched off).
pub fn stop() {
    SERVER.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// PCM16 24 kHz mono to text, on this PC.
/// `answer`: a yes or no is expected (py/stt.py).
pub fn transcribe(python: &Path, src: Option<&Path>, pcm: &[u8], answer: bool) -> Result<String, String> {
    let mut guard = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(start(python, src)?);
    }
    let s = guard.as_mut().ok_or("keine Spracherkennung")?;
    let result = (|| -> std::io::Result<String> {
        s.stdin
            .write_all(&(pcm.len() as u32 | (u32::from(answer) << 31)).to_le_bytes())?;
        s.stdin.write_all(pcm)?;
        s.stdin.flush()?;
        let mut line = String::new();
        if s.stdout.read_line(&mut line)? == 0 {
            return Err(std::io::Error::other("beendet"));
        }
        Ok(line.trim().to_string())
    })();
    match result {
        Ok(text) => Ok(text),
        Err(e) => {
            // Gone: the next sentence starts a new one.
            *guard = None;
            Err(format!("Spracherkennung auf diesem PC: {e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    /// Every WAV in the folder, said as an answer:
    /// `WINDIVE_STT_DIR=ordner cargo test -- --ignored answers`.
    #[test]
    #[ignore = "needs the model and recordings"]
    fn short_answers_come_out_in_german() {
        let python = crate::ui::python().expect("python");
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src");
        let dir = std::env::var("WINDIVE_STT_DIR").expect("WINDIVE_STT_DIR");
        let mut n = 0;
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()) {
            let want = match f.file_name().and_then(|n| n.to_str()) {
                Some(n) if n.starts_with("ja") => Some(true),
                Some(n) if n.starts_with("nein") => Some(false),
                _ => continue,
            };
            let wav = std::fs::read(&f).unwrap();
            // The pre-roll before the word and the pause after it.
            let mut pcm = vec![0; 28_800];
            pcm.extend_from_slice(&wav[44..]);
            pcm.extend(std::iter::repeat_n(0, 38_400));
            let text = super::transcribe(&python, Some(&src), &pcm, true).unwrap();
            assert_eq!(crate::task::spoken_answer(&text), want, "{f:?}: {text}");
            n += 1;
        }
        assert!(n > 0);
        super::stop();
    }

    /// Installs the packages (model already on the PC) and recognizes a
    /// German sentence: `WINDIVE_STT_WAV=satz.wav cargo test -- --ignored`.
    #[test]
    #[ignore = "downloads packages and needs the model"]
    fn recognizes_a_german_sentence_on_this_pc() {
        let wav = std::fs::read(std::env::var("WINDIVE_STT_WAV").expect("WINDIVE_STT_WAV")).unwrap();
        let python = crate::ui::python().expect("python");
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src");
        super::install(&python, Some(&src), |_| {}).unwrap();
        assert!(super::ready());
        let t = std::time::Instant::now();
        let text = super::transcribe(&python, Some(&src), &wav[44..], false).unwrap();
        eprintln!("{text:?} in {:?}", t.elapsed());
        assert!(text.contains("Rechner") && text.contains("Tabletten"), "{text}");
        super::stop();
    }
}
