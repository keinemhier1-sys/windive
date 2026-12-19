//! "Neuer Tab", "nächster Tab", "größer", "rückgängig" in Handeln mode.
//! Background input posts window messages and cannot hold Ctrl or Alt, so
//! the brain refused these instant commands ("modifier_shortcut", 17.12.2026).
//! The user asked for exactly this key in the app they are working in: Windive
//! brings that app to the front and presses the shortcut itself.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_0, VK_CONTROL, VK_END, VK_F, VK_HOME, VK_LEFT, VK_MENU, VK_N, VK_OEM_MINUS, VK_OEM_PLUS, VK_RIGHT,
    VK_SHIFT, VK_T, VK_TAB, VK_W, VK_Z,
};

/// The keys for an English instant phrase that needs a modifier, held in
/// order and let go in reverse.
pub fn combo(instant: &str) -> Option<&'static [VIRTUAL_KEY]> {
    Some(match instant {
        "new tab" => &[VK_CONTROL, VK_T],
        "next tab" => &[VK_CONTROL, VK_TAB],
        "previous tab" => &[VK_CONTROL, VK_SHIFT, VK_TAB],
        "zoom in" => &[VK_CONTROL, VK_OEM_PLUS],
        "zoom out" => &[VK_CONTROL, VK_OEM_MINUS],
        "go back" => &[VK_MENU, VK_LEFT],
        "go forward" => &[VK_MENU, VK_RIGHT],
        "close tab" => &[VK_CONTROL, VK_W],
        "reset zoom" => &[VK_CONTROL, VK_0],
        "new page" => &[VK_CONTROL, VK_N],
        "undo" => &[VK_CONTROL, VK_Z],
        "find" => &[VK_CONTROL, VK_F],
        "to the top" => &[VK_CONTROL, VK_HOME],
        "to the end" => &[VK_CONTROL, VK_END],
        _ => return None,
    })
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if [VK_LEFT, VK_RIGHT, VK_HOME, VK_END].contains(&vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Press `keys` together in the app in front.
pub fn press(keys: &[VIRTUAL_KEY]) -> Result<(), String> {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|k| key(*k, false))
        .chain(keys.iter().rev().map(|k| key(*k, true)))
        .collect();
    // SAFETY: a valid slice of keyboard inputs.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("Windows hat die Tasten nicht angenommen (anderes Fenster mit Adminrechten vorn?)".into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn modifier_shortcuts_are_known_and_plain_keys_left_to_the_brain() {
        assert_eq!(super::combo("new tab").map(<[_]>::len), Some(2));
        assert_eq!(super::combo("previous tab").map(<[_]>::len), Some(3));
        assert!(super::combo("scroll down").is_none());
        assert!(super::combo("reload").is_none());
    }
}
