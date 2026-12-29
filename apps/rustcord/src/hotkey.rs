//! Keys read system-wide (also while RustCord isn't the focused window):
//! Push-to-Talk's shortcut. Windows only; elsewhere nothing is ever pressed.
//!
//! While Push to Talk is on, a small thread looks at the key every 8 ms and
//! tells the voice engine whether to send; with it off the thread sleeps.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Once;

/// The Push-to-Talk key (a Windows virtual-key code); 0 = voice activity.
static PTT_KEY: AtomicU32 = AtomicU32::new(0);
static WATCHER: Once = Once::new();

/// How long you keep sending after letting go (Discord's default release delay).
const RELEASE_MS: u64 = 20;

#[cfg(windows)]
pub fn pressed(vk: u32) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    vk != 0 && unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0
}

#[cfg(target_os = "linux")]
pub fn pressed(vk: u32) -> bool {
    if vk == 0 {
        return false;
    }
    linux_x11::pressed(vk)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn pressed(_: u32) -> bool {
    false
}

#[cfg(target_os = "linux")]
mod linux_x11 {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;

    struct State {
        conn: RustConnection,
        root: u32,
        at: Instant,
        keymap: [u8; 32],
        buttons: u16,
    }

    struct Holder {
        state: Option<State>,
        last_connect_try: Option<Instant>,
    }

    static X11: OnceLock<Mutex<Holder>> = OnceLock::new();

    /// Standard Linux evdev + 8 X11 keycode for a virtual-key code used by hotkey.rs.
    fn vk_to_x11_keycode(vk: u32) -> Option<u8> {
        // evdev keycode + 8 (universal across Xorg and XWayland on Debian/Ubuntu/Linux)
        let evdev: u8 = match vk {
            0x08 => 14,  // Backspace
            0x09 => 15,  // Tab
            0x0d => 28,  // Enter
            0x13 => 119, // Pause
            0x14 => 58,  // Caps Lock
            0x1b => 1,   // Esc
            0x20 => 57,  // Space
            0x21 => 104, // Page Up
            0x22 => 109, // Page Down
            0x23 => 107, // End
            0x24 => 102, // Home
            0x25 => 105, // Left
            0x26 => 103, // Up
            0x27 => 106, // Right
            0x28 => 108, // Down
            0x2d => 110, // Insert
            0x2e => 111, // Delete
            0x30 => 11,  // 0
            0x31 => 2,   // 1
            0x32 => 3,   // 2
            0x33 => 4,   // 3
            0x34 => 5,   // 4
            0x35 => 6,   // 5
            0x36 => 7,   // 6
            0x37 => 8,   // 7
            0x38 => 9,   // 8
            0x39 => 10,  // 9
            0x41 => 30,  // A
            0x42 => 48,  // B
            0x43 => 46,  // C
            0x44 => 32,  // D
            0x45 => 18,  // E
            0x46 => 33,  // F
            0x47 => 34,  // G
            0x48 => 35,  // H
            0x49 => 23,  // I
            0x4a => 36,  // J
            0x4b => 37,  // K
            0x4c => 38,  // L
            0x4d => 50,  // M
            0x4e => 49,  // N
            0x4f => 24,  // O
            0x50 => 25,  // P
            0x51 => 16,  // Q
            0x52 => 19,  // R
            0x53 => 31,  // S
            0x54 => 20,  // T
            0x55 => 22,  // U
            0x56 => 47,  // V
            0x57 => 17,  // W
            0x58 => 45,  // X
            0x59 => 21,  // Y
            0x5a => 44,  // Z
            0x60 => 82,  // KP 0
            0x61 => 79,  // KP 1
            0x62 => 80,  // KP 2
            0x63 => 81,  // KP 3
            0x64 => 75,  // KP 4
            0x65 => 76,  // KP 5
            0x66 => 77,  // KP 6
            0x67 => 71,  // KP 7
            0x68 => 72,  // KP 8
            0x69 => 73,  // KP 9
            0x6a => 55,  // KP *
            0x6b => 78,  // KP +
            0x6d => 74,  // KP -
            0x6e => 83,  // KP .
            0x6f => 98,  // KP /
            0x70 => 59,  // F1
            0x71 => 60,  // F2
            0x72 => 61,  // F3
            0x73 => 62,  // F4
            0x74 => 63,  // F5
            0x75 => 64,  // F6
            0x76 => 65,  // F7
            0x77 => 66,  // F8
            0x78 => 67,  // F9
            0x79 => 68,  // F10
            0x7a => 87,  // F11
            0x7b => 88,  // F12
            0x7c..=0x87 => (183 + (vk - 0x7c)) as u8, // F13–F24 (Linux KEY_F13..=KEY_F24)
            0x90 => 69,  // Num Lock
            0x91 => 70,  // Scroll Lock
            0xa0 => 42,  // Left Shift
            0xa1 => 54,  // Right Shift
            0xa2 => 29,  // Left Ctrl
            0xa3 => 97,  // Right Ctrl
            0xa4 => 56,  // Left Alt
            0xa5 => 100, // Right Alt
            0xba => 39,  // ;
            0xbb => 13,  // =
            0xbc => 51,  // ,
            0xbd => 12,  // -
            0xbe => 52,  // .
            0xbf => 53,  // /
            0xc0 => 41,  // `
            0xdb => 26,  // [
            0xdc => 43,  // \
            0xdd => 27,  // ]
            0xde => 40,  // '
            _ => return None,
        };
        evdev.checked_add(8)
    }

    fn connect_x11() -> Option<State> {
        let (conn, screen_num) = RustConnection::connect(None).ok()?;
        let root = conn.setup().roots[screen_num].root;
        Some(State {
            conn,
            root,
            at: Instant::now() - Duration::from_secs(1),
            keymap: [0; 32],
            buttons: 0,
        })
    }

    pub fn pressed(vk: u32) -> bool {
        let mutex = X11.get_or_init(|| {
            Mutex::new(Holder {
                state: connect_x11(),
                last_connect_try: Some(Instant::now()),
            })
        });
        let Ok(mut holder) = mutex.lock() else { return false };
        if holder.state.is_none() {
            let due = holder
                .last_connect_try
                .map_or(true, |t| t.elapsed() >= Duration::from_secs(2));
            if due {
                holder.last_connect_try = Some(Instant::now());
                holder.state = connect_x11();
            }
        }
        let Some(state) = holder.state.as_mut() else { return false };
        if state.at.elapsed() >= Duration::from_millis(4) {
            match state
                .conn
                .query_keymap()
                .and_then(|c| c.reply().map_err(|_| x11rb::errors::ConnectionError::UnknownError))
            {
                Ok(r) => state.keymap = r.keys,
                Err(_) => {
                    // Display connection broke (e.g. X11/XWayland restart); reconnect on next due poll.
                    holder.state = None;
                    return false;
                }
            }
            if let Ok(p) = state
                .conn
                .query_pointer(state.root)
                .and_then(|c| c.reply().map_err(|_| x11rb::errors::ConnectionError::UnknownError))
            {
                state.buttons = u16::from(p.mask);
            }
            state.at = Instant::now();
        }
        // Middle mouse button (Button2Mask = 0x0200).
        if vk == super::MIDDLE_BUTTON {
            return (state.buttons & 0x0200) != 0;
        }
        let Some(kc) = vk_to_x11_keycode(vk) else {
            return false;
        };
        let byte = (kc / 8) as usize;
        let bit = kc % 8;
        byte < state.keymap.len() && (state.keymap[byte] & (1 << bit)) != 0
    }
}

/// A key or extra mouse button that is down right now (for recording a
/// shortcut). The left and right mouse buttons don't count: they're how you
/// click the button that records.
pub fn any_pressed() -> Option<u32> {
    // 4 middle button, 5/6 side buttons, 8.. keyboard. The generic Shift /
    // Ctrl / Alt codes (0x10–0x12) are skipped for their left/right ones.
    (4..=254u32).filter(|vk| !matches!(vk, 7 | 0x10..=0x12)).find(|vk| pressed(*vk))
}

/// The middle mouse button's code.
pub const MIDDLE_BUTTON: u32 = 4;

/// Whether `vk` is the Push-to-Talk key right now.
pub fn is_push_to_talk(vk: u32) -> bool {
    vk != 0 && PTT_KEY.load(Ordering::Acquire) == vk
}

/// What to call a key in the settings.
pub fn name(vk: u32) -> String {
    match vk {
        0 => "None".into(),
        MIDDLE_BUTTON => "Middle Mouse".into(),
        5 => "Mouse 4".into(),
        6 => "Mouse 5".into(),
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0d => "Enter".into(),
        0x13 => "Pause".into(),
        0x14 => "Caps Lock".into(),
        0x1b => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "Page Up".into(),
        0x22 => "Page Down".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2d => "Insert".into(),
        0x2e => "Delete".into(),
        0x30..=0x39 | 0x41..=0x5a => char::from_u32(vk).map(String::from).unwrap_or_default(),
        0x60..=0x69 => format!("Numpad {}", vk - 0x60),
        0x6a => "Numpad *".into(),
        0x6b => "Numpad +".into(),
        0x6d => "Numpad -".into(),
        0x6e => "Numpad .".into(),
        0x6f => "Numpad /".into(),
        0x70..=0x87 => format!("F{}", vk - 0x6f),
        0x90 => "Num Lock".into(),
        0x91 => "Scroll Lock".into(),
        0xa0 => "Left Shift".into(),
        0xa1 => "Right Shift".into(),
        0xa2 => "Left Ctrl".into(),
        0xa3 => "Right Ctrl".into(),
        0xa4 => "Left Alt".into(),
        0xa5 => "Right Alt".into(),
        0xba => ";".into(),
        0xbb => "=".into(),
        0xbc => ",".into(),
        0xbd => "-".into(),
        0xbe => ".".into(),
        0xbf => "/".into(),
        0xc0 => "`".into(),
        0xdb => "[".into(),
        0xdc => "\\".into(),
        0xdd => "]".into(),
        0xde => "'".into(),
        other => format!("Key {other:#04x}"),
    }
}

/// Voice & Video → Input Mode: `Some(key)` sends your microphone only while
/// that key is held; `None` goes back to voice activity.
pub fn set_push_to_talk(key: Option<u32>) {
    let key = key.filter(|k| *k != 0);
    let before = PTT_KEY.swap(key.unwrap_or(0), Ordering::AcqRel);
    if key.is_none() {
        voice::set_push_to_talk(None);
        return;
    }
    // (Called again with the same key, e.g. while a volume slider moves: a
    // held key must stay held.)
    if before == 0 {
        voice::set_push_to_talk(Some(false));
    }
    WATCHER.call_once(|| {
        let _ = std::thread::Builder::new().name("rustcord-ptt".into()).spawn(|| {
            let mut released_at: Option<std::time::Instant> = None;
            let mut sending = false;
            loop {
                let vk = PTT_KEY.load(Ordering::Acquire);
                if vk == 0 {
                    sending = false;
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    continue;
                }
                let want = if pressed(vk) {
                    released_at = None;
                    true
                } else {
                    let since = *released_at.get_or_insert_with(std::time::Instant::now);
                    sending && since.elapsed() < std::time::Duration::from_millis(RELEASE_MS)
                };
                if want != sending {
                    sending = want;
                    // (Checked again: the mode may have changed while RustCord looked.)
                    if PTT_KEY.load(Ordering::Acquire) != 0 {
                        voice::set_push_to_talk(Some(sending));
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
        });
    });
}
