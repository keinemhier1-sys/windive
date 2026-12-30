//! Other apps' sound gets quieter while Windive listens, like a smart
//! speaker lowers its music. A YouTube video in the background kept every
//! capture open to its 20 s limit and put its words into the task
//! ("Wenn ihr ins Wasser springt, rechnet immer mit allen Gatorn",
//! 17.12.2026); the webcam microphone hears the loudspeakers.
//!
//! Per app (audio session) on the default output device, never Windive's
//! own voice.
//!
//! Windows remembers the volume per app, not per session. When an app ends
//! its session while lowered (Chrome restarts its audio process), its next
//! session starts at the lowered volume. So what Windive owes an app stays
//! in `ducked.txt` until a living session of that app has its volume back,
//! also across restarts of Windive, and an app that is still lowered is
//! never lowered again (30.12.2026: Chrome sat at 15 % of 15 %).

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Media::Audio::{
    AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::Interface;

/// Lowered to this share of their volume.
const SHARE: f32 = 0.15;

/// How often to look for an app that is still owed its volume.
const LOOK_AGAIN: Duration = Duration::from_secs(3);

enum Msg {
    Set(bool),
    Quit(Sender<()>),
}

fn worker() -> &'static Mutex<Sender<Msg>> {
    static TX: OnceLock<Mutex<Sender<Msg>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = channel::<Msg>();
        std::thread::spawn(move || {
            // SAFETY: COM for this thread only.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut owed = load();
            give_back(&mut owed);
            let mut lowered = false;
            loop {
                let msg = if lowered || owed.is_empty() {
                    rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                } else {
                    rx.recv_timeout(LOOK_AGAIN)
                };
                match msg {
                    Ok(Msg::Set(true)) => {
                        if !lowered {
                            lower(&mut owed);
                        }
                        lowered = true;
                    }
                    Ok(Msg::Set(false)) | Err(RecvTimeoutError::Timeout) => {
                        lowered = false;
                        give_back(&mut owed);
                    }
                    Ok(Msg::Quit(done)) => {
                        lowered = false;
                        give_back(&mut owed);
                        let _ = done.send(());
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        Mutex::new(tx)
    })
}

/// Lower (true) or restore (false) the other apps. Cheap, never blocks.
pub fn set(on: bool) {
    if let Ok(tx) = worker().lock() {
        let _ = tx.send(Msg::Set(on));
    }
}

/// Undo what an earlier run left lowered (call once at start).
pub fn recover() {
    worker();
}

/// Volumes back before Windive ends; waits a second at most.
pub fn quit() {
    let (tx, rx) = channel();
    if let Ok(w) = worker().lock() {
        let _ = w.send(Msg::Quit(tx));
    }
    let _ = rx.recv_timeout(Duration::from_secs(1));
}

/// A session Windive lowered, and its volume before.
#[derive(Clone, Debug, PartialEq)]
struct Owed {
    was: f32,
    id: String,
}

/// The app (and device) of a session: its instance id without the last
/// part, which names the process.
fn app(id: &str) -> &str {
    id.rsplit_once('|').map_or(id, |(app, _)| app)
}

fn is_lowered(now: f32, was: f32) -> bool {
    (now - was * SHARE).abs() < 0.01 && now < was
}

/// What is owed to this session: its own entry, else its app's when it
/// started out with the lowered volume.
fn owed_to<'a>(owed: &'a [Owed], id: &str, now: f32) -> Option<&'a Owed> {
    owed.iter()
        .find(|o| o.id == id && is_lowered(now, o.was))
        .or_else(|| owed.iter().find(|o| app(&o.id) == app(id) && is_lowered(now, o.was)))
}

/// Lowering: the new list of what is owed, and the volumes to set.
fn plan_lower(owed: &[Owed], live: &[(String, f32)]) -> (Vec<Owed>, Vec<Option<f32>>) {
    // Apps without a living session keep their entry.
    let mut next: Vec<Owed> = owed
        .iter()
        .filter(|o| !live.iter().any(|(id, _)| app(id) == app(&o.id)))
        .cloned()
        .collect();
    let mut set = Vec::new();
    for (id, now) in live {
        if let Some(o) = owed_to(owed, id, *now) {
            next.push(Owed {
                was: o.was,
                id: id.clone(),
            });
            set.push(None);
        } else if *now <= 0.02 {
            set.push(None);
        } else {
            next.push(Owed {
                was: *now,
                id: id.clone(),
            });
            set.push(Some(now * SHARE));
        }
    }
    (next, set)
}

/// Restoring: what stays owed, and the volumes to set. A volume the user
/// changed meanwhile is left alone.
fn plan_restore(owed: &[Owed], live: &[(String, f32)]) -> (Vec<Owed>, Vec<Option<f32>>) {
    let set = live
        .iter()
        .map(|(id, now)| owed_to(owed, id, *now).map(|o| o.was))
        .collect();
    let next = owed
        .iter()
        .filter(|o| !live.iter().any(|(id, _)| app(id) == app(&o.id)))
        .cloned()
        .collect();
    (next, set)
}

fn file() -> Option<std::path::PathBuf> {
    let name = if cfg!(test) { "ducked-test.txt" } else { "ducked.txt" };
    Some(
        std::path::PathBuf::from(std::env::var_os("APPDATA")?)
            .join("Windive")
            .join(name),
    )
}

fn load() -> Vec<Owed> {
    let Some(text) = file().and_then(|f| std::fs::read_to_string(f).ok()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| {
            let (v, id) = l.split_once('\t')?;
            Some(Owed {
                was: v.parse().ok()?,
                id: id.to_string(),
            })
        })
        .collect()
}

fn save(owed: &[Owed]) {
    let Some(f) = file() else { return };
    if owed.is_empty() {
        let _ = std::fs::remove_file(f);
        return;
    }
    let lines: String = owed.iter().map(|o| format!("{}\t{}\n", o.was, o.id)).collect();
    let _ = std::fs::write(f, lines);
}

struct Session {
    id: String,
    now: f32,
    volume: ISimpleAudioVolume,
}

/// The living sessions of other apps, on the default output or on all.
fn sessions(everywhere: bool) -> Vec<Session> {
    let mut out = Vec::new();
    // SAFETY: COM calls on this thread's apartment; every result is checked.
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return out;
        };
        let mut devices: Vec<IMMDevice> = Vec::new();
        if everywhere {
            if let Ok(all) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
                devices.extend((0..all.GetCount().unwrap_or(0)).filter_map(|i| all.Item(i).ok()));
            }
        } else {
            devices.extend(en.GetDefaultAudioEndpoint(eRender, eConsole).ok());
        }
        for dev in devices {
            sessions_on(&dev, &mut out);
        }
    }
    out
}

/// # Safety
/// COM must be initialised on this thread.
unsafe fn sessions_on(dev: &IMMDevice, out: &mut Vec<Session>) {
    // SAFETY: as the caller promises; every result is checked.
    unsafe {
        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return;
        };
        let Ok(list) = mgr.GetSessionEnumerator() else { return };
        let own = std::process::id();
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(c) = list.GetSession(i) else { continue };
            let Ok(c2) = c.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let pid = c2.GetProcessId().unwrap_or(0);
            if pid == own || pid == 0 {
                continue; // Windive's voice; 0 = system sounds
            }
            if c2.GetState().is_ok_and(|s| s == AudioSessionStateExpired) {
                continue; // over; the app's next session gets its volume
            }
            let Ok(id) = c2.GetSessionInstanceIdentifier() else {
                continue;
            };
            let id_text = id.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(id.0 as *const _));
            let Ok(volume) = c2.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let Ok(now) = volume.GetMasterVolume() else { continue };
            out.push(Session {
                id: id_text,
                now,
                volume,
            });
        }
    }
}

fn volumes(live: &[Session]) -> Vec<(String, f32)> {
    live.iter().map(|s| (s.id.clone(), s.now)).collect()
}

fn apply(live: &[Session], set: &[Option<f32>]) {
    for (s, v) in live.iter().zip(set) {
        if let Some(v) = v {
            // SAFETY: COM call on a session held by `s`.
            unsafe {
                let _ = s.volume.SetMasterVolume(*v, std::ptr::null());
            }
        }
    }
}

fn lower(owed: &mut Vec<Owed>) {
    let live = sessions(false);
    let (next, set) = plan_lower(owed, &volumes(&live));
    *owed = next;
    // Written before lowering: a crash in between leaves at most a restore
    // to the volume the app already had.
    save(owed);
    apply(&live, &set);
}

fn give_back(owed: &mut Vec<Owed>) {
    if owed.is_empty() {
        return;
    }
    let live = sessions(true);
    let (next, set) = plan_restore(owed, &volumes(&live));
    apply(&live, &set);
    if next != *owed {
        *owed = next;
        save(owed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = r"{dev}.{1}|\Device\chrome.exe%b{0}|1%b100";
    const B: &str = r"{dev}.{1}|\Device\chrome.exe%b{0}|1%b200";
    const OTHER: &str = r"{dev}.{1}|\Device\vlc.exe%b{0}|1%b300";

    fn live(l: &[(&str, f32)]) -> Vec<(String, f32)> {
        l.iter().map(|(i, v)| (i.to_string(), *v)).collect()
    }

    fn owed(l: &[(&str, f32)]) -> Vec<Owed> {
        l.iter()
            .map(|(i, v)| Owed {
                id: i.to_string(),
                was: *v,
            })
            .collect()
    }

    #[test]
    fn lowers_and_gives_back() {
        let (o, set) = plan_lower(&[], &live(&[(A, 1.0), (OTHER, 0.5)]));
        assert_eq!(set, [Some(0.15), Some(0.075)]);
        let (o, set) = plan_restore(&o, &live(&[(A, 0.15), (OTHER, 0.075)]));
        assert_eq!(set, [Some(1.0), Some(0.5)]);
        assert!(o.is_empty());
    }

    #[test]
    fn a_gone_session_stays_owed_until_the_app_is_back() {
        let o = owed(&[(A, 1.0)]);
        let (o, set) = plan_restore(&o, &live(&[(OTHER, 0.15)]));
        assert_eq!(set, [None]); // not its app
        assert_eq!(o.len(), 1);
        let (o, set) = plan_restore(&o, &live(&[(B, 0.15)]));
        assert_eq!(set, [Some(1.0)]);
        assert!(o.is_empty());
    }

    /// 1.0 -> 0.15 -> 0.0225 was the bug.
    #[test]
    fn never_lowers_twice() {
        let (o, set) = plan_lower(&owed(&[(A, 1.0)]), &live(&[(B, 0.15)]));
        assert_eq!(set, [None]);
        assert_eq!(o, owed(&[(B, 1.0)]));
    }

    #[test]
    fn the_users_own_change_wins() {
        let (o, set) = plan_restore(&owed(&[(A, 1.0)]), &live(&[(A, 0.6)]));
        assert_eq!(set, [None]);
        assert!(o.is_empty());
        let (o, set) = plan_lower(&owed(&[(A, 1.0)]), &live(&[(B, 0.6)]));
        assert_eq!(set.len(), 1);
        assert_eq!(o, owed(&[(B, 0.6)]));
    }

    /// Real sound: an app that is killed while lowered and starts again.
    /// Plays a silent file in PowerShell; lowers other apps for seconds.
    #[test]
    #[ignore]
    fn an_app_restarted_while_lowered_gets_its_volume_back() {
        // SAFETY: COM for the test thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let wav = std::env::temp_dir().join("windive-still.wav");
        let data = 44100u32 * 2 * 5;
        let mut w: Vec<u8> = Vec::new();
        w.extend(b"RIFF");
        w.extend((36 + data).to_le_bytes());
        w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        w.extend(44100u32.to_le_bytes());
        w.extend(88200u32.to_le_bytes());
        w.extend(b"\x02\0\x10\0data");
        w.extend(data.to_le_bytes());
        w.resize(44 + data as usize, 0);
        std::fs::write(&wav, w).unwrap();
        let play = || {
            let c = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command"])
                .arg(format!(
                    "$p = New-Object Media.SoundPlayer '{}'; $p.PlayLooping(); Start-Sleep 60",
                    wav.display()
                ))
                .spawn()
                .unwrap();
            std::thread::sleep(Duration::from_secs(4));
            c
        };
        let volume = || {
            sessions(false)
                .iter()
                .find(|s| s.id.contains("powershell.exe"))
                .map(|s| s.now)
        };
        let mut first = play();
        let before = volume().expect("the first player has a session");
        let mut owed = Vec::new();
        lower(&mut owed);
        let low = volume().unwrap();
        let _ = first.kill();
        let _ = first.wait();
        std::thread::sleep(Duration::from_secs(1));
        give_back(&mut owed);
        println!("before {before} lowered {low} still owed {}", owed.len());
        let mut second = play();
        let started = volume();
        let mut owed = load(); // as after a restart of Windive
        lower(&mut owed);
        let again = volume();
        give_back(&mut owed);
        let after = volume();
        let _ = second.kill();
        let _ = second.wait();
        let _ = std::fs::remove_file(&wav);
        println!("new session {started:?} lowered again {again:?} after {after:?}");
        assert!(is_lowered(low, before));
        assert!((again.unwrap() - low).abs() < 0.01);
        assert!((after.unwrap() - before).abs() < 0.01);
        assert!(!owed.iter().any(|o| o.id.contains("powershell.exe")));
    }
}
