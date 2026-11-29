use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SOCK_PATH: &str = "/run/loq-rgb-keyd/zones.sock";

fn is_keyboard_event_node(sys_name: &str) -> bool {
    let ev_path = format!("/sys/class/input/{sys_name}/device/capabilities/ev");
    let key_path = format!("/sys/class/input/{sys_name}/device/capabilities/key");

    let Ok(ev_str) = fs::read_to_string(ev_path) else {
        return false;
    };
    let ev_bits = u64::from_str_radix(ev_str.trim(), 16).unwrap_or(0);
    if (ev_bits & 0x2) == 0 {
        return false;
    }

    let Ok(key_str) = fs::read_to_string(key_path) else {
        return false;
    };
    let Some(last_word) = key_str.split_whitespace().last() else {
        return false;
    };
    let low_keys = u64::from_str_radix(last_word, 16).unwrap_or(0);
    let mask = (1u64 << 28) | (1u64 << 30);
    (low_keys & mask) == mask
}

fn map_linux_keycode_to_zone(code: u16) -> u8 {
    match code {
        1 | 41 | 15 | 58 | 42 | 29 => 0,
        59 | 2 => 1,
        60 | 3 | 16 | 30 => 2,
        17 | 44 | 125 => 3,
        61 | 4 | 31 | 45 | 56 => 4,
        62 | 5 | 18 | 32 => 5,
        63 | 6 | 19 | 33 | 46 => 6,
        64 | 20 | 47 => 7,
        65 | 7 | 34 | 48 | 57 => 8,
        8 | 21 | 35 => 9,
        66 | 22 | 49 => 10,
        67 | 9 | 36 | 50 => 11,
        68 | 10 | 23 | 37 | 51 | 100 => 12,
        87 | 11 | 24 | 38 => 13,
        88 | 25 | 52 | 126 => 14,
        12 | 39 | 53 | 105 => 15,
        110 | 13 | 26 | 40 | 103 | 108 => 16,
        99 | 14 | 27 | 28 | 54 => 17,
        111 | 43 | 106 => 18,
        102 | 69 | 71 | 75 | 79 | 82 => 20,
        107 | 98 | 72 | 76 | 80 => 21,
        104 | 55 | 73 | 77 | 81 | 83 => 22,
        109 | 74 | 78 | 96 => 23,
        _ => 12,
    }
}

struct KeyboardDev {
    path: PathBuf,
    rdev: u64,
    file: File,
}

fn scan_and_open_new_keyboards(devs: &mut Vec<KeyboardDev>) {
    let known: HashSet<(PathBuf, u64)> = devs.iter().map(|d| (d.path.clone(), d.rdev)).collect();
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("event") || !is_keyboard_event_node(&name_str) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let rdev = meta.rdev();
        if known.contains(&(path.clone(), rdev)) {
            continue;
        }
        match File::open(&path) {
            Ok(file) => {
                eprintln!("opened keyboard device: {}", path.display());
                devs.push(KeyboardDev { path, rdev, file });
            }
            Err(e) => {
                eprintln!("failed to open {}: {e}", path.display());
            }
        }
    }
}

fn main() {
    let sock_path = Path::new(SOCK_PATH);
    if let Some(parent) = sock_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(sock_path);

    let listener = UnixListener::bind(sock_path).expect("failed to bind zones.sock");
    let _ = fs::set_permissions(sock_path, fs::Permissions::from_mode(0o666));

    let clients: Arc<Mutex<Vec<UnixStream>>> = Arc::new(Mutex::new(Vec::new()));
    let clients_accept = Arc::clone(&clients);

    std::thread::spawn(move || {
        for stream in listener.incoming() {
            if let Ok(s) = stream {
                let _ = s.set_nonblocking(true);
                if let Ok(mut list) = clients_accept.lock() {
                    list.push(s);
                }
            }
        }
    });

    let mut buf = [0u8; 24];
    let mut devs: Vec<KeyboardDev> = Vec::new();

    loop {
        scan_and_open_new_keyboards(&mut devs);
        if devs.is_empty() {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }

        let mut pollfds: Vec<libc::pollfd> = devs
            .iter()
            .map(|d| libc::pollfd {
                fd: d.file.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();

        // Poll with 3s timeout so newly-created/re-enumerated keyboards are picked up automatically
        let ret = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, 3000) };
        if ret < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }

        for idx in (0..pollfds.len()).rev() {
            let revents = pollfds[idx].revents;
            if (revents & libc::POLLIN) != 0 {
                match devs[idx].file.read_exact(&mut buf) {
                    Ok(()) => {
                        let ev_type = u16::from_ne_bytes([buf[16], buf[17]]);
                        let code = u16::from_ne_bytes([buf[18], buf[19]]);
                        let value = i32::from_ne_bytes([buf[20], buf[21], buf[22], buf[23]]);
                        if ev_type == 1 && value == 1 {
                            let zone = map_linux_keycode_to_zone(code);
                            if let Ok(mut list) = clients.lock() {
                                list.retain_mut(|client| client.write_all(&[zone]).is_ok());
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!("read error on {}: {e}", devs[idx].path.display());
                        devs.remove(idx);
                    }
                }
            } else if (revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
                eprintln!("device closed: {}", devs[idx].path.display());
                devs.remove(idx);
            }
        }
    }
}
