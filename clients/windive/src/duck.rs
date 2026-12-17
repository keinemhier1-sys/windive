//! Other apps' sound gets quieter while Windive listens, like a smart
//! speaker lowers its music. A YouTube video in the background kept every
//! capture open to its 20 s limit and put its words into the task
//! ("Wenn ihr ins Wasser springt, rechnet immer mit allen Gatorn",
//! 17.12.2026); the webcam microphone hears the loudspeakers.
//!
//! Per app (audio session) on the default output device, never Windive's
//! own voice. The volumes Windive lowered are written to `ducked.txt`
//! first, so a crash while lowered is undone at the next start.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Media::Audio::{
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::Interface;

/// Lowered to this share of their volume.
const SHARE: f32 = 0.15;

fn worker() -> &'static Mutex<Sender<bool>> {
    static TX: OnceLock<Mutex<Sender<bool>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = channel::<bool>();
        std::thread::spawn(move || {
            // SAFETY: COM for this thread only.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut lowered: Vec<Lowered> = Vec::new();
            restore_file();
            for on in rx {
                if on && lowered.is_empty() {
                    lowered = lower();
                } else if !on {
                    restore(std::mem::take(&mut lowered));
                }
            }
        });
        Mutex::new(tx)
    })
}

/// Lower (true) or restore (false) the other apps. Cheap, never blocks.
pub fn set(on: bool) {
    if let Ok(tx) = worker().lock() {
        let _ = tx.send(on);
    }
}

/// Undo what a crash left lowered (call once at start).
pub fn recover() {
    worker();
}

struct Lowered {
    volume: ISimpleAudioVolume,
    was: f32,
    set: f32,
}

fn file() -> Option<std::path::PathBuf> {
    Some(
        std::path::PathBuf::from(std::env::var_os("APPDATA")?)
            .join("Windive")
            .join("ducked.txt"),
    )
}

/// Each session's (instance id, volume before) as Windive lowered it.
fn sessions() -> Vec<(String, IAudioSessionControl2)> {
    let mut out = Vec::new();
    // SAFETY: COM calls on this thread's apartment; every result is checked.
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return out;
        };
        let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return out;
        };
        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return out;
        };
        let Ok(list) = mgr.GetSessionEnumerator() else {
            return out;
        };
        let n = list.GetCount().unwrap_or(0);
        let own = std::process::id();
        for i in 0..n {
            let Ok(c) = list.GetSession(i) else { continue };
            let Ok(c2) = c.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let pid = c2.GetProcessId().unwrap_or(0);
            if pid == own || pid == 0 {
                continue; // Windive's voice; 0 = system sounds
            }
            let Ok(id) = c2.GetSessionInstanceIdentifier() else {
                continue;
            };
            let id_text = id.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(id.0 as *const _));
            out.push((id_text, c2));
        }
    }
    out
}

fn lower() -> Vec<Lowered> {
    let mut done = Vec::new();
    let mut lines = String::new();
    for (id, c2) in sessions() {
        let Ok(volume) = c2.cast::<ISimpleAudioVolume>() else {
            continue;
        };
        // SAFETY: COM calls on a live session.
        let was = unsafe { volume.GetMasterVolume() }.unwrap_or(0.0);
        if was <= 0.02 {
            continue;
        }
        let set = was * SHARE;
        lines.push_str(&format!("{was}\t{id}\n"));
        done.push(Lowered { volume, was, set });
    }
    if done.is_empty() {
        return done;
    }
    // Written before lowering: a crash in between leaves at most a restore
    // to the volume the app already had.
    if let Some(f) = file() {
        let _ = std::fs::write(f, lines);
    }
    for l in &done {
        // SAFETY: as above.
        unsafe {
            let _ = l.volume.SetMasterVolume(l.set, std::ptr::null());
        }
    }
    done
}

fn restore(lowered: Vec<Lowered>) {
    for l in lowered {
        // SAFETY: as above. Left alone when the user changed it meanwhile.
        unsafe {
            let now = l.volume.GetMasterVolume().unwrap_or(l.set);
            if (now - l.set).abs() < 0.01 {
                let _ = l.volume.SetMasterVolume(l.was, std::ptr::null());
            }
        }
    }
    if let Some(f) = file() {
        let _ = std::fs::remove_file(f);
    }
}

/// After a crash while lowered: give each session listed in the file its
/// volume back (only if it still has the lowered one).
fn restore_file() {
    let Some(f) = file() else { return };
    let Ok(text) = std::fs::read_to_string(&f) else { return };
    let saved: Vec<(f32, &str)> = text
        .lines()
        .filter_map(|l| {
            let (v, id) = l.split_once('\t')?;
            Some((v.parse().ok()?, id))
        })
        .collect();
    for (id, c2) in sessions() {
        let Some((was, _)) = saved.iter().find(|(_, s)| *s == id) else {
            continue;
        };
        let Ok(volume) = c2.cast::<ISimpleAudioVolume>() else {
            continue;
        };
        // SAFETY: as above.
        unsafe {
            let now = volume.GetMasterVolume().unwrap_or(*was);
            if (now - was * SHARE).abs() < 0.01 {
                let _ = volume.SetMasterVolume(*was, std::ptr::null());
            }
        }
    }
    let _ = std::fs::remove_file(f);
}

#[cfg(test)]
mod tests {
    /// Real sessions: lowers whatever plays for a second, then restores.
    #[test]
    #[ignore]
    fn lowers_and_restores_the_playing_apps() {
        // SAFETY: COM for the test thread.
        unsafe {
            let _ = super::CoInitializeEx(None, super::COINIT_MULTITHREADED);
        }
        let before: Vec<f32> = super::sessions()
            .iter()
            .filter_map(|(_, c)| super::Interface::cast::<super::ISimpleAudioVolume>(c).ok())
            .map(|v| unsafe { v.GetMasterVolume() }.unwrap_or(-1.0))
            .collect();
        let lowered = super::lower();
        println!("sessions {} lowered {}", before.len(), lowered.len());
        for l in &lowered {
            assert!((unsafe { l.volume.GetMasterVolume() }.unwrap() - l.set).abs() < 0.01);
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        super::restore(lowered);
        let after: Vec<f32> = super::sessions()
            .iter()
            .filter_map(|(_, c)| super::Interface::cast::<super::ISimpleAudioVolume>(c).ok())
            .map(|v| unsafe { v.GetMasterVolume() }.unwrap_or(-1.0))
            .collect();
        println!("before {before:?} after {after:?}");
        assert_eq!(before, after);
    }
}
