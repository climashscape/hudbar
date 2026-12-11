use std::sync::mpsc::Sender;
use std::thread;

use anyhow::{anyhow, bail, Context, Result};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask};
use x11rb::protocol::Event;

use crate::ipc::Command;

const SHIFT: u16 = 1;
const CONTROL: u16 = 4;
const ALT: u16 = 8;
const LOCK: u16 = 2;
const MOD2: u16 = 16;
const SUPER: u16 = 64;

#[derive(Debug, Clone, Copy)]
pub struct Hotkey {
    modifiers: u16,
    keysym: u32,
}

impl Hotkey {
    pub fn parse(spec: &str) -> Result<Self> {
        let mut modifiers = 0u16;
        let mut key: Option<String> = None;
        for part in spec
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            let lower = part.to_ascii_lowercase();
            match lower.as_str() {
                "shift" => modifiers |= SHIFT,
                "ctrl" | "control" => modifiers |= CONTROL,
                "alt" | "mod1" => modifiers |= ALT,
                "super" | "win" | "meta" | "mod4" => modifiers |= SUPER,
                _ => {
                    if key.replace(lower.clone()).is_some() {
                        bail!("hotkey {spec:?} contains more than one key");
                    }
                }
            }
        }
        let key = key.ok_or_else(|| anyhow!("hotkey {spec:?} has no key"))?;
        let keysym = parse_keysym(&key)?;
        Ok(Self { modifiers, keysym })
    }
}

fn parse_keysym(key: &str) -> Result<u32> {
    if key.len() == 1 {
        let byte = key.as_bytes()[0];
        if byte.is_ascii_alphabetic() {
            return Ok(0x0041 + (byte.to_ascii_uppercase() - b'A') as u32);
        }
        if byte.is_ascii_digit() {
            return Ok(0x0030 + (byte - b'0') as u32);
        }
    }
    if let Some(number) = key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=12).contains(&number) {
            return Ok(0xFFBE + number - 1);
        }
    }
    match key {
        "space" => Ok(0x0020),
        "tab" => Ok(0xFF09),
        "esc" | "escape" => Ok(0xFF1B),
        "return" | "enter" => Ok(0xFF0D),
        _ => bail!("unsupported hotkey key {key:?}"),
    }
}

pub fn spawn(hotkey: Hotkey, tx: Sender<Command>) -> Result<()> {
    thread::Builder::new()
        .name("hudbar-hotkey".into())
        .spawn(move || {
            if let Err(error) = run(hotkey, tx) {
                log::warn!("global hotkey disabled: {error:#}");
            }
        })
        .context("spawn hotkey thread")?;
    Ok(())
}

fn run(hotkey: Hotkey, tx: Sender<Command>) -> Result<()> {
    let (connection, screen) = x11rb::connect(None).context("connect to X11")?;
    let root = connection.setup().roots[screen].root;
    let keycode = find_keycode(&connection, hotkey.keysym)?
        .ok_or_else(|| anyhow!("keysym {:#x} is not in the keyboard map", hotkey.keysym))?;

    for extra in [0u16, LOCK, MOD2, LOCK | MOD2] {
        connection
            .grab_key(
                true,
                root,
                ModMask::from(hotkey.modifiers | extra),
                keycode,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )
            .context("grab global hotkey")?;
    }
    connection.flush().context("flush X11 requests")?;
    log::info!(
        "global hotkey registered: modifiers={:#x} keycode={}",
        hotkey.modifiers,
        keycode
    );

    loop {
        match connection.wait_for_event() {
            Ok(Event::KeyPress(event)) => {
                let state = event.state & !(LOCK | MOD2);
                if event.detail == keycode && state == hotkey.modifiers.into() {
                    let _ = tx.send(Command::Toggle);
                }
            }
            Ok(_) => {}
            Err(error) => {
                log::warn!("X11 hotkey loop stopped: {error}");
                break;
            }
        }
    }
    Ok(())
}

fn find_keycode(
    connection: &x11rb::rust_connection::RustConnection,
    keysym: u32,
) -> Result<Option<u8>> {
    let setup = connection.setup();
    let min = setup.min_keycode;
    let max = setup.max_keycode;
    let count = max - min + 1;
    let reply = connection
        .get_keyboard_mapping(min, count)
        .context("request keyboard mapping")?
        .reply()
        .context("read keyboard mapping")?;
    let stride = reply.keysyms_per_keycode as usize;
    if stride == 0 {
        return Ok(None);
    }
    for (index, chunk) in reply.keysyms.chunks(stride).enumerate() {
        if chunk.contains(&keysym) {
            return Ok(Some(min + index as u8));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_alt_r() {
        let hotkey = Hotkey::parse("Alt+R").unwrap();
        assert_eq!(hotkey.modifiers, ALT);
        assert_eq!(hotkey.keysym, 0x0052);
    }

    #[test]
    fn parses_control_shift_h() {
        let hotkey = Hotkey::parse("Ctrl+Shift+H").unwrap();
        assert_eq!(hotkey.modifiers, CONTROL | SHIFT);
        assert_eq!(hotkey.keysym, 0x0048);
    }

    #[test]
    fn rejects_bad_hotkeys() {
        assert!(Hotkey::parse("Alt+").is_err());
        assert!(Hotkey::parse("Alt+R+F").is_err());
        assert!(Hotkey::parse("Alt+Unknown").is_err());
    }
}
