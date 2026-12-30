//! Keys as the bytes a terminal sends for them.
use gpui::Keystroke;

/// What reads the terminal, which decides how modified keys are encoded.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Reader {
    /// The shell's own line editor. Zsh and Bash type the tail of a sequence
    /// they have not bound, so Ctrl+Left would put `;5D` in the command.
    Shell,
    Program,
    /// A program that turned on the kitty protocol's disambiguated keys.
    Kitty,
}

pub fn key_bytes(k: &Keystroke, screen: &vt100::Screen, reader: Reader) -> Option<Vec<u8>> {
    let m = k.modifiers;
    if m.platform {
        return None;
    }
    let key = k.key.as_str();
    let shell = reader == Reader::Shell;
    let text = k
        .key_char
        .as_deref()
        .filter(|s| !s.is_empty() && !s.contains(char::is_control));
    let mut chars = key.chars();
    let single = chars.next().filter(|_| chars.next().is_none());
    // Windows reports AltGr as Ctrl+Alt, and Option composes text on macOS.
    // Either way the character is what was typed, not a shortcut.
    if m.alt
        && single.is_some()
        && let Some(text) = text
        && text != key
        && text != key.to_uppercase()
    {
        return Some(text.into());
    }
    if shell && (m.alt || m.control) {
        // Both line editors bind these to move or delete by word.
        match key {
            "left" => return Some(b"\x1bb".into()),
            "right" => return Some(b"\x1bf".into()),
            "backspace" => return Some(b"\x1b\x7f".into()),
            "delete" => return Some(b"\x1bd".into()),
            _ => {}
        }
    }
    let mods = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control);
    if let Some(sequence) = function_key(key, if shell { 1 } else { mods }, screen) {
        let unbound = shell && (key == "insert" || key.starts_with('f'));
        return (!unbound).then(|| sequence.into_bytes());
    }
    // Ctrl+C stays a single byte, so that it can overtake a pending paste.
    if reader == Reader::Kitty && !(key == "c" && mods == 5) {
        let code = match key {
            "escape" => Some(27),
            "enter" if mods > 1 => Some(13),
            "tab" if mods > 1 => Some(9),
            "backspace" if mods > 1 => Some(127),
            "space" if m.control => Some(32),
            _ if m.alt || m.control => single.map(u32::from),
            _ => None,
        };
        if let Some(code) = code {
            return Some(if mods == 1 {
                format!("\x1b[{code}u").into_bytes()
            } else {
                format!("\x1b[{code};{mods}u").into_bytes()
            });
        }
    }
    let mut bytes = match key {
        "enter" => b"\r".to_vec(),
        "escape" => b"\x1b".to_vec(),
        "tab" if m.shift => return Some(b"\x1b[Z".into()),
        "tab" => b"\t".to_vec(),
        "backspace" if m.control => b"\x08".to_vec(),
        "backspace" => b"\x7f".to_vec(),
        "space" if m.control => vec![0],
        // Option is often still held from the character before the space.
        "space" => return Some(b" ".into()),
        _ if m.control => vec![match single? {
            '?' => 127,
            '/' => 31,
            c if ('@'..='_').contains(&c.to_ascii_uppercase()) => c as u8 & 31,
            _ => return None,
        }],
        _ => text.or(single.map(|_| key))?.into(),
    };
    if m.alt && (single.is_some() || !shell) {
        bytes.insert(0, 0x1b);
    }
    Some(bytes)
}

/// A cursor, editing or function key with xterm's modifier parameter.
fn function_key(key: &str, mods: u8, screen: &vt100::Screen) -> Option<String> {
    let last = match key {
        "up" => 'A',
        "down" => 'B',
        "right" => 'C',
        "left" => 'D',
        "home" => 'H',
        "end" => 'F',
        "f1" => 'P',
        "f2" => 'Q',
        // With a modifier, `CSI R` would also be a cursor position report.
        "f3" if mods == 1 => 'R',
        "f4" => 'S',
        _ => {
            let number = match key {
                "insert" => 2,
                "delete" => 3,
                "pageup" => 5,
                "pagedown" => 6,
                "f3" => 13,
                "f5" => 15,
                "f6" => 17,
                "f7" => 18,
                "f8" => 19,
                "f9" => 20,
                "f10" => 21,
                "f11" => 23,
                "f12" => 24,
                _ => return None,
            };
            return Some(if mods == 1 {
                format!("\x1b[{number}~")
            } else {
                format!("\x1b[{number};{mods}~")
            });
        }
    };
    Some(if mods > 1 {
        format!("\x1b[1;{mods}{last}")
    } else if key.starts_with('f') || screen.application_cursor() {
        format!("\x1bO{last}")
    } else {
        format!("\x1b[{last}")
    })
}

/// Track evictions even once history is full. ConPTY handles keyboard
/// negotiation itself, so only Unix needs the kitty disambiguation flag.
#[derive(Default)]
pub struct Callbacks {
    pub evicted: usize,
    pub edges: std::collections::BTreeMap<u16, usize>,
    #[cfg(unix)]
    flags: u16,
    #[cfg(unix)]
    pushed: Vec<u16>,
    #[cfg(unix)]
    pub reply: Vec<u8>,
}

#[cfg(unix)]
impl Callbacks {
    const DISAMBIGUATE: u16 = 1;

    pub fn reset_keyboard(&mut self) {
        self.flags = 0;
        self.pushed.clear();
        self.reply.clear();
    }

    pub fn disambiguates(&self) -> bool {
        self.flags != 0
    }

    fn answer(&mut self, reply: &str) {
        // Output can repeat a query faster than its program reads answers.
        if self.reply.len() < 256 {
            self.reply.extend_from_slice(reply.as_bytes());
        }
    }
}

impl vt100::Callbacks for Callbacks {
    fn on_scroll(&mut self, _: vt100::capture::RowContents<'_>, alternate: bool) {
        if !alternate {
            self.evicted = self.evicted.saturating_add(1);
        }
    }

    #[cfg(unix)]
    fn unhandled_csi(
        &mut self,
        _: &mut vt100::Screen,
        prefix: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        command: char,
    ) {
        let param = |i: usize| params.get(i).and_then(|p| p.first()).copied();
        let flags = param(0).unwrap_or(0) & Self::DISAMBIGUATE;
        match (prefix, command) {
            (None, 'c') if matches!(params, [] | [[0]]) => self.answer("\x1b[?62;22c"),
            (Some(b'?'), 'u') => self.answer(&format!("\x1b[?{}u", self.flags)),
            (Some(b'='), 'u') => match param(1) {
                Some(2) => self.flags |= flags,
                Some(3) => self.flags &= !flags,
                _ => self.flags = flags,
            },
            (Some(b'>'), 'u') => {
                if self.pushed.len() == 16 {
                    self.pushed.remove(0);
                }
                self.pushed.push(self.flags);
                self.flags = flags;
            }
            (Some(b'<'), 'u') => {
                for _ in 0..param(0).unwrap_or(1).clamp(1, 16) {
                    self.flags = self.pushed.pop().unwrap_or(0);
                }
            }
            _ => {}
        }
    }
}
