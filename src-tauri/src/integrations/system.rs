//! "System" actions: open an application, a file or a web address, and send a
//! keyboard shortcut to Windows (a Discord global shortcut, for instance).

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VIRTUAL_KEY,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Opens `target` the way a double-click in Explorer would: an executable, a file,
/// a folder, a shortcut or a web address. `args` is the argument line (executables).
pub fn launch(target: &str, args: &str) -> Result<(), String> {
    let target = target.trim();
    if target.is_empty() {
        return Err("nothing to open".into());
    }
    let file = HSTRING::from(target);
    let params = HSTRING::from(args.trim());
    let params = if args.trim().is_empty() { PCWSTR::null() } else { PCWSTR(params.as_ptr()) };
    // SAFETY: NUL-terminated UTF-16 strings, valid for the duration of the call.
    let result = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &file, params, PCWSTR::null(), SW_SHOWNORMAL) };
    // ShellExecute returns a value above 32 on success.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("cannot open '{target}' (code {})", result.0 as isize))
    }
}

/// Like [`launch`], without blocking the caller (the engine thread): the opening
/// happens on a thread of its own. A missing file is reported right away; any other
/// error is only logged.
pub fn launch_detached(target: &str, args: &str) -> Result<(), String> {
    let target = target.trim().to_string();
    if target.is_empty() {
        return Err("nothing to open".into());
    }
    let looks_like_path = (target.contains('\\') || target.contains('/')) && !target.contains("://");
    if looks_like_path && !std::path::Path::new(&target).exists() {
        return Err(format!("'{target}' not found"));
    }
    let args = args.to_string();
    std::thread::Builder::new()
        .name("launch".into())
        .spawn(move || {
            // ShellExecute may go through COM extensions that want an STA thread.
            // SAFETY: initializes COM for this thread, which exists only for this call.
            let _ = unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
            };
            if let Err(e) = launch(&target, &args) {
                log::warn!("{e}");
            }
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// A key: its Windows virtual code, and whether it is an "extended" key (arrows,
/// Insert, Delete, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Key {
    vk: u16,
    extended: bool,
}

const fn key(vk: u16) -> Key {
    Key { vk, extended: false }
}

const fn ext(vk: u16) -> Key {
    Key { vk, extended: true }
}

/// A key name (case-insensitive) to a Windows key.
fn parse_key(name: &str) -> Option<Key> {
    let name = name.trim().to_ascii_lowercase();
    let k = match name.as_str() {
        "ctrl" | "control" | "ctl" => key(0x11),
        "shift" => key(0x10),
        "alt" => key(0x12),
        "win" | "windows" | "meta" | "super" => ext(0x5B),
        "space" => key(0x20),
        "enter" | "return" => key(0x0D),
        "tab" => key(0x09),
        "esc" | "escape" => key(0x1B),
        "backspace" => key(0x08),
        "delete" | "del" => ext(0x2E),
        "insert" | "ins" => ext(0x2D),
        "home" => ext(0x24),
        "end" => ext(0x23),
        "pageup" => ext(0x21),
        "pagedown" => ext(0x22),
        "up" => ext(0x26),
        "down" => ext(0x28),
        "left" => ext(0x25),
        "right" => ext(0x27),
        "printscreen" => key(0x2C),
        "pause" => key(0x13),
        "playpause" | "mediaplaypause" | "play" => key(0xB3),
        "next" | "nexttrack" | "mediatracknext" => key(0xB0),
        "prev" | "previous" | "prevtrack" | "mediatrackprevious" => key(0xB1),
        "stop" | "mediastop" => key(0xB2),
        "mute" | "volumemute" | "audiovolumemute" => key(0xAD),
        "volumedown" | "audiovolumedown" => key(0xAE),
        "volumeup" | "audiovolumeup" => key(0xAF),
        s if s.len() == 1 => {
            let c = s.chars().next()?;
            match c {
                'a'..='z' => key(c.to_ascii_uppercase() as u16),
                '0'..='9' => key(c as u16),
                _ => return None,
            }
        }
        s if s.starts_with("numpad") => {
            let n: u16 = s["numpad".len()..].parse().ok().filter(|n| *n <= 9)?;
            key(0x60 + n)
        }
        s if s.starts_with('f') => {
            let n: u16 = s[1..].parse().ok().filter(|n| (1..=24).contains(n))?;
            key(0x70 + n - 1)
        }
        _ => return None,
    };
    Some(k)
}

/// "ctrl+shift+m" to the keys in press order.
fn parse_combo(combo: &str) -> Result<Vec<Key>, String> {
    let keys: Vec<Key> = combo
        .split('+')
        .filter(|part| !part.trim().is_empty())
        .map(|part| parse_key(part).ok_or_else(|| format!("unknown key: '{}'", part.trim())))
        .collect::<Result<_, _>>()?;
    if keys.is_empty() {
        return Err("empty shortcut".into());
    }
    Ok(keys)
}

fn keyboard_input(k: Key, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if k.extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(k.vk), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

/// Sends a shortcut ("ctrl+shift+m", "alt+f4", "playpause", ...) to the active
/// window or to Windows' global shortcuts: keys are pressed in order and released
/// in reverse order.
pub fn send_keys(combo: &str) -> Result<(), String> {
    let keys = parse_combo(combo)?;
    let mut inputs: Vec<INPUT> = keys.iter().map(|k| keyboard_input(*k, false)).collect();
    inputs.extend(keys.iter().rev().map(|k| keyboard_input(*k, true)));
    // SAFETY: an array of valid keyboard INPUTs, with the exact structure size.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(format!("Windows rejected the shortcut '{combo}'"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_combos() {
        assert_eq!(parse_combo("ctrl+shift+m").unwrap(), vec![key(0x11), key(0x10), key(0x4D)]);
        assert_eq!(parse_combo("Alt + F4").unwrap(), vec![key(0x12), key(0x73)]);
        assert_eq!(parse_combo("playpause").unwrap(), vec![key(0xB3)]);
        assert_eq!(parse_combo("win+up").unwrap(), vec![ext(0x5B), ext(0x26)]);
        assert_eq!(parse_combo("numpad7").unwrap(), vec![key(0x67)]);
        assert_eq!(parse_combo("f24").unwrap(), vec![key(0x87)]);
        assert!(parse_combo("ctrl+whatever").is_err());
        assert!(parse_combo("f25").is_err());
        assert!(parse_combo("").is_err());
    }

    #[test]
    fn empty_or_missing_target_is_refused() {
        assert!(launch("   ", "").is_err());
        assert!(launch_detached("", "").is_err());
        assert!(launch_detached(r"C:\nowhere\missing.exe", "").unwrap_err().contains("not found"));
    }
}
