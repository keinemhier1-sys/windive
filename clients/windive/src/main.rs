//! Windive: Freefall as a Windows tray app.
//!
//! A tray icon, a global shortcut (Ctrl+Space) and a small task window. The
//! app in front when the shortcut is pressed becomes the target: the session
//! binds to it (Private mode), because the Windows client acts only inside a
//! bound app. "öffne X ..." opens X first and binds to it. Each task runs
//! the Freefall Windows client on a worker thread; Esc twice stops it.
//!
//! The brain (Freefall's Python planner) runs for as long as Windive does,
//! started here with the model whose key is set. Keys are entered in the
//! setup window and kept in the Windows vault.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod desk;
mod dictate;
#[cfg(windows)]
mod dictation;
#[cfg(windows)]
mod localstt;
mod look;
mod mail;
mod memory;
mod more;
#[cfg(windows)]
mod outlook;
mod settings;
mod task;
mod think;
mod trash;

#[cfg(windows)]
mod act;
#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod com;
mod companion;
#[cfg(windows)]
mod duck;
mod ink;
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod nav;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod press;
mod quick;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod shortcut;
#[cfg(windows)]
mod speak;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod vault;
#[cfg(windows)]
mod voice;
#[cfg(windows)]
mod wake;
#[cfg(windows)]
mod whatsapp;
#[cfg(windows)]
mod word;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--register") {
        std::process::exit(install::register());
    }
    // `windive --say "Text"`: checks the voice without the tray app.
    if let Some(i) = args.iter().position(|a| a == "--say") {
        speak::say(args.get(i + 1).map_or("Hallo, hier ist Windive.", String::as_str));
        std::thread::sleep(std::time::Duration::from_secs(6));
        return;
    }
    if args.iter().any(|a| a == "--uninstall") {
        std::process::exit(install::uninstall());
    }
    // A crash in any thread must not leave a key or button pressed.
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        act::let_go_everything();
        default(info);
    }));
    ui::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windive runs on Windows only.");
    std::process::exit(2);
}
