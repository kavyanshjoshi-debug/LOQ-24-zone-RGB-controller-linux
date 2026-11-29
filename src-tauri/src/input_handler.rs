use once_cell::sync::Lazy;
use rdev::{Event, EventType, Key};
use std::sync::Mutex;

// Store the index of the last pressed zone (0-23)
// We use a Mutex<Vec<u32>> to store a queue of recent key presses for the ripple effect to consume
pub static KEY_EVENTS: Lazy<Mutex<Vec<u32>>> = Lazy::new(|| Mutex::new(Vec::new()));

fn push_zone_event(zone: u32) {
    if let Ok(mut events) = KEY_EVENTS.lock() {
        events.push(zone);
        // Keep only the last 10 events to avoid bloating if the effect isn't running
        if events.len() > 10 {
            events.remove(0);
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub fn start_key_listener() {
    std::thread::spawn(|| {
        if let Err(error) = rdev::listen(callback) {
            println!("Error starting key listener: {:?}", error);
        }
    });
}

#[cfg(target_os = "linux")]
pub fn start_key_listener() {
    std::thread::spawn(linux_key_listener);
}

#[cfg(target_os = "linux")]
fn linux_key_listener() {
    use std::io::Read;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    const SOCK_PATH: &str = "/run/loq-rgb-keyd/zones.sock";

    // Prefer the isolated loq-keyd service socket so the user doesn't need `input` group.
    if std::path::Path::new(SOCK_PATH).exists() {
        loop {
            match UnixStream::connect(SOCK_PATH) {
                Ok(mut stream) => {
                    let mut byte = [0u8; 1];
                    while stream.read_exact(&mut byte).is_ok() {
                        if (byte[0] as usize) < 24 {
                            push_zone_event(byte[0] as u32);
                        }
                    }
                }
                Err(_) => {}
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    // Fallback if loq-keyd is not running yet (e.g. while user still has `input` group)
    linux_evdev_listener();
}

#[cfg(target_os = "linux")]
fn is_keyboard_event_node(sys_name: &str) -> bool {
    let ev_path = format!("/sys/class/input/{sys_name}/device/capabilities/ev");
    let key_path = format!("/sys/class/input/{sys_name}/device/capabilities/key");

    let Ok(ev_str) = std::fs::read_to_string(ev_path) else {
        return false;
    };
    let ev_bits = u64::from_str_radix(ev_str.trim(), 16).unwrap_or(0);
    // Must support EV_KEY (bit 1)
    if (ev_bits & 0x2) == 0 {
        return false;
    }

    let Ok(key_str) = std::fs::read_to_string(key_path) else {
        return false;
    };
    // Lowest 64 bits are in the last space-separated hex word
    let Some(last_word) = key_str.split_whitespace().last() else {
        return false;
    };
    let low_keys = u64::from_str_radix(last_word, 16).unwrap_or(0);
    // Require KEY_ENTER (28) and KEY_A (30) to avoid mice/power buttons
    let mask = (1u64 << 28) | (1u64 << 30);
    (low_keys & mask) == mask
}

#[cfg(target_os = "linux")]
fn linux_evdev_listener() {
    use std::fs::{self, File};
    use std::io::Read;
    use std::os::fd::AsRawFd;

    let mut files: Vec<File> = Vec::new();
    if let Ok(entries) = fs::read_dir("/dev/input") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with("event") && is_keyboard_event_node(&name_str) {
                if let Ok(file) = File::open(entry.path()) {
                    files.push(file);
                }
            }
        }
    }

    if files.is_empty() {
        eprintln!("No readable keyboard /dev/input/event* devices found; falling back to rdev");
        if let Err(error) = rdev::listen(callback) {
            eprintln!("Error starting rdev key listener: {:?}", error);
        }
        return;
    }

    let mut pollfds: Vec<libc::pollfd> = files
        .iter()
        .map(|f| libc::pollfd {
            fd: f.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();

    // 64-bit Linux struct input_event is 24 bytes: tv_sec(8), tv_usec(8), type(2), code(2), value(4)
    let mut buf = [0u8; 24];

    loop {
        let ret = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, -1) };
        if ret < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }

        for idx in (0..pollfds.len()).rev() {
            let revents = pollfds[idx].revents;
            if (revents & libc::POLLIN) != 0 {
                if files[idx].read_exact(&mut buf).is_ok() {
                    let ev_type = u16::from_ne_bytes([buf[16], buf[17]]);
                    let code = u16::from_ne_bytes([buf[18], buf[19]]);
                    let value = i32::from_ne_bytes([buf[20], buf[21], buf[22], buf[23]]);
                    // EV_KEY = 1, value = 1 (key press, ignore release=0 and repeat=2)
                    if ev_type == 1 && value == 1 {
                        push_zone_event(map_linux_keycode_to_zone(code));
                    }
                }
            } else if (revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
                pollfds.remove(idx);
                files.remove(idx);
            }
        }

        if files.is_empty() {
            break;
        }
    }
}

#[cfg(target_os = "linux")]
fn map_linux_keycode_to_zone(code: u16) -> u32 {
    match code {
        // Col 1 & 2 (Left Edge): Esc, `, Tab, Caps, LShift, LCtrl
        1 | 41 | 15 | 58 | 42 | 29 => 0,
        // F1, 1
        59 | 2 => 1,
        // Col 3 & 4: F2, 2, Q, A
        60 | 3 | 16 | 30 => 2,
        // W, Z, LMeta
        17 | 44 | 125 => 3,
        // Col 5 & 6: F3, 3, S, X, LAlt
        61 | 4 | 31 | 45 | 56 => 4,
        // F4, 4, E, D
        62 | 5 | 18 | 32 => 5,
        // Col 7 & 8: F5, 5, R, F, C
        63 | 6 | 19 | 33 | 46 => 6,
        // F6, T, V
        64 | 20 | 47 => 7,
        // Col 9 & 10: F7, 6, G, B, Space
        65 | 7 | 34 | 48 | 57 => 8,
        // 7, Y, H
        8 | 21 | 35 => 9,
        // Col 11 & 12: F8, U, N
        66 | 22 | 49 => 10,
        // F9, 8, J, M
        67 | 9 | 36 | 50 => 11,
        // Col 13 & 14: F10, 9, I, K, Comma, RAlt
        68 | 10 | 23 | 37 | 51 | 100 => 12,
        // F11, 0, O, L
        87 | 11 | 24 | 38 => 13,
        // Col 15 & 16: F12, P, Dot, RMeta
        88 | 25 | 52 | 126 => 14,
        // Minus, Semicolon, Slash, LeftArrow
        12 | 39 | 53 | 105 => 15,
        // Mid-Right: Insert, Equal, LeftBrace, Apostrophe, UpArrow, DownArrow
        110 | 13 | 26 | 40 | 103 | 108 => 16,
        // SysRq/PrintScreen, Backspace, RightBrace, Enter, RShift
        99 | 14 | 27 | 28 | 54 => 17,
        // Delete, Backslash, RightArrow
        111 | 43 | 106 => 18,
        // Numpad Area: Home, NumLock, KP7, KP4, KP1, KP0
        102 | 69 | 71 | 75 | 79 | 82 => 20,
        // End, KPSlash, KP8, KP5, KP2
        107 | 98 | 72 | 76 | 80 => 21,
        // PageUp, KPAsterisk, KP9, KP6, KP3, KPDel
        104 | 55 | 73 | 77 | 81 | 83 => 22,
        // PageDown, KPMinus, KPPlus, KPEnter
        109 | 74 | 78 | 96 => 23,
        _ => 12,
    }
}

fn callback(event: Event) {
    if let EventType::KeyPress(key) = event.event_type {
        push_zone_event(map_key_to_zone(key));
    }
}

fn map_key_to_zone(key: Key) -> u32 {
    match key {
        // Col 1 & 2 (Left Edge)
        Key::Escape | Key::BackQuote | Key::Tab | Key::CapsLock | Key::ShiftLeft | Key::ControlLeft => 0,
        Key::F1 | Key::Num1 => 1,
        
        // Col 3 & 4
        Key::F2 | Key::Num2 | Key::KeyQ | Key::KeyA => 2,
        Key::KeyW | Key::KeyZ | Key::MetaLeft => 3,
        
        // Col 5 & 6
        Key::F3 | Key::Num3 | Key::KeyS | Key::KeyX | Key::Alt => 4,
        Key::F4 | Key::Num4 | Key::KeyE | Key::KeyD => 5,
        
        // Col 7 & 8 (Center Left)
        Key::F5 | Key::Num5 | Key::KeyR | Key::KeyF | Key::KeyC => 6,
        Key::F6 | Key::KeyT | Key::KeyV => 7,
        
        // Col 9 & 10 (Center Right)
        Key::F7 | Key::Num6 | Key::KeyG | Key::KeyB => 8,
        Key::Num7 | Key::KeyY | Key::KeyH => 9,
        
        // Col 11 & 12
        Key::F8 | Key::KeyU | Key::KeyN => 10,
        Key::F9 | Key::Num8 | Key::KeyJ | Key::KeyM => 11,
        
        // Col 13 & 14
        Key::F10 | Key::Num9 | Key::KeyI | Key::KeyK | Key::Comma | Key::AltGr => 12,
        Key::F11 | Key::Num0 | Key::KeyO | Key::KeyL => 13,
        
        // Col 15 & 16
        Key::F12 | Key::KeyP | Key::Dot | Key::MetaRight | Key::Function => 14,
        Key::Minus | Key::SemiColon | Key::Slash | Key::LeftArrow => 15,
        
        // Mid-Right (Arrows/Edit Block)
        Key::Insert | Key::Equal | Key::LeftBracket | Key::Quote | Key::UpArrow | Key::DownArrow => 16,
        Key::PrintScreen | Key::Backspace | Key::RightBracket | Key::Return | Key::ShiftRight => 17,
        Key::Delete | Key::BackSlash | Key::RightArrow => 18,
        
        // Numpad Area
        Key::Home | Key::NumLock | Key::Kp7 | Key::Kp4 | Key::Kp1 | Key::Kp0 => 20,
        Key::End | Key::KpDivide | Key::Kp8 | Key::Kp5 | Key::Kp2 => 21,
        Key::PageUp | Key::KpMultiply | Key::Kp9 | Key::Kp6 | Key::Kp3 | Key::KpDelete => 22,
        Key::PageDown | Key::KpMinus | Key::KpPlus | Key::KpReturn => 23,

        // Spacebar spans many zones (05-12), mapping to 8 (center-ish)
        Key::Space => 8,

        _ => 12, // Default to middle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_specific_mapping_cases() {
        // Col 1 & 2
        assert_eq!(map_key_to_zone(Key::Escape), 0);
        assert_eq!(map_key_to_zone(Key::F1), 1);
        
        // Mid-Right (Edit Block) - The PR review concerns
        assert_eq!(map_key_to_zone(Key::Insert), 16);
        assert_eq!(map_key_to_zone(Key::PrintScreen), 17);
        assert_eq!(map_key_to_zone(Key::Delete), 18);
        
        // Arrows
        assert_eq!(map_key_to_zone(Key::LeftArrow), 15);
        assert_eq!(map_key_to_zone(Key::UpArrow), 16);
        assert_eq!(map_key_to_zone(Key::DownArrow), 16);
        assert_eq!(map_key_to_zone(Key::RightArrow), 18);
        
        // Numpad
        assert_eq!(map_key_to_zone(Key::NumLock), 20);
        assert_eq!(map_key_to_zone(Key::Kp5), 21);
        assert_eq!(map_key_to_zone(Key::Kp9), 22);
        assert_eq!(map_key_to_zone(Key::KpReturn), 23);
        
        // Space
        assert_eq!(map_key_to_zone(Key::Space), 8);
    }
}
