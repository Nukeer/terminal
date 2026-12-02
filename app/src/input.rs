//! Keyboard and clipboard input: window-system events → bytes for the shell (FR3, FR7).
//!
//! Key *encoding* (cursor-key mode, Kitty protocol, ...) belongs to libghostty-vt; this module
//! only translates winit's view of a key into the encoder's vocabulary and decides which
//! chords the app keeps for itself (copy, paste, scrollback paging).
use term_vt::{Key, Mods};
use winit::keyboard::{KeyCode, ModifiersState, NamedKey, PhysicalKey};

pub fn mods(m: ModifiersState) -> Mods {
    Mods {
        shift: m.shift_key(),
        ctrl: m.control_key(),
        alt: m.alt_key(),
        super_: m.super_key(),
    }
}

/// The encoder's key for a physical key, plus the codepoint the key produces without shift
/// (0 when unknown). Keys without a mapping are `UNIDENTIFIED`; their text still goes through.
pub fn vt_key(physical: PhysicalKey) -> (Key, u32) {
    let PhysicalKey::Code(code) = physical else {
        return (Key::UNIDENTIFIED, 0);
    };
    if let Some(c) = letter(code) {
        return (Key::letter(c).unwrap_or(Key::UNIDENTIFIED), c as u32);
    }
    if let Some(d) = digit(code) {
        return (
            Key::digit(d).unwrap_or(Key::UNIDENTIFIED),
            (b'0' + d) as u32,
        );
    }
    if let Some(n) = function(code) {
        return (Key::function(n).unwrap_or(Key::UNIDENTIFIED), 0);
    }
    let key = match code {
        KeyCode::Enter | KeyCode::NumpadEnter => Key::ENTER,
        KeyCode::Backspace => Key::BACKSPACE,
        KeyCode::Tab => Key::TAB,
        KeyCode::Space => return (Key::SPACE, ' ' as u32),
        KeyCode::Delete => Key::DELETE,
        KeyCode::End => Key::END,
        KeyCode::Home => Key::HOME,
        KeyCode::Insert => Key::INSERT,
        KeyCode::PageDown => Key::PAGE_DOWN,
        KeyCode::PageUp => Key::PAGE_UP,
        KeyCode::ArrowDown => Key::ARROW_DOWN,
        KeyCode::ArrowLeft => Key::ARROW_LEFT,
        KeyCode::ArrowRight => Key::ARROW_RIGHT,
        KeyCode::ArrowUp => Key::ARROW_UP,
        KeyCode::Escape => Key::ESCAPE,
        _ => Key::UNIDENTIFIED,
    };
    (key, 0)
}

fn letter(code: KeyCode) -> Option<char> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    LETTERS
        .iter()
        .position(|&k| k == code)
        .map(|i| (b'a' + i as u8) as char)
}

fn digit(code: KeyCode) -> Option<u8> {
    use KeyCode::*;
    const DIGITS: [KeyCode; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    DIGITS.iter().position(|&k| k == code).map(|i| i as u8)
}

fn function(code: KeyCode) -> Option<u8> {
    use KeyCode::*;
    const FN: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    FN.iter().position(|&k| k == code).map(|i| i as u8 + 1)
}

/// Text to hand the encoder: printable text only. Control characters (Ctrl+C gives "\x03" on
/// some platforms) are dropped so the encoder derives them from key + modifiers instead.
pub fn printable(text: Option<&str>) -> Option<&str> {
    text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
}

/// AltGr arrives as Ctrl+Alt on Windows. When it produced printable text, the text is what the
/// user meant: drop both modifiers so the encoder does not turn "@" into Ctrl+Alt+Q.
pub fn strip_altgr(mut m: Mods, text: Option<&str>) -> Mods {
    if cfg!(windows) && m.ctrl && m.alt && printable(text).is_some() {
        m.ctrl = false;
        m.alt = false;
    }
    m
}

/// Chords the app handles itself instead of sending to the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Copy,
    Paste,
    PageUp,
    PageDown,
}

pub fn action(
    m: ModifiersState,
    key: &winit::keyboard::Key,
    physical: PhysicalKey,
) -> Option<Action> {
    let (ctrl, shift, sup) = (m.control_key(), m.shift_key(), m.super_key());
    // Copy/paste: Ctrl+Shift+C/V everywhere, Cmd+C/V on macOS, Shift+Insert for paste.
    let primary = if cfg!(target_os = "macos") {
        sup && !ctrl
    } else {
        ctrl && shift
    };
    match physical {
        PhysicalKey::Code(KeyCode::KeyC) if primary => return Some(Action::Copy),
        PhysicalKey::Code(KeyCode::KeyV) if primary => return Some(Action::Paste),
        _ => {}
    }
    match key {
        winit::keyboard::Key::Named(NamedKey::Insert) if shift && !ctrl => Some(Action::Paste),
        winit::keyboard::Key::Named(NamedKey::PageUp) if shift => Some(Action::PageUp),
        winit::keyboard::Key::Named(NamedKey::PageDown) if shift => Some(Action::PageDown),
        _ => None,
    }
}

/// Bytes to send for a paste. Newlines become CR, as typed Enter would. Control characters
/// other than tab and CR are removed in both modes: ESC could close the bracket early or drive
/// a full-screen program, and NUL/DEL/C1 bytes have no business in pasted text (paste
/// injection). Line breaks still run commands when the shell has not asked for bracketed
/// paste; a confirmation prompt for that case is a later-cycle item.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    let clean: String = text
        .chars()
        .filter(|&c| c == '\t' || c == '\r' || !c.is_control())
        .collect();
    if !bracketed {
        return clean.into_bytes();
    }
    let mut out = Vec::with_capacity(clean.len() + 12);
    out.extend_from_slice(b"\x1b[200~");
    out.extend_from_slice(clean.as_bytes());
    out.extend_from_slice(b"\x1b[201~");
    out
}

/// Window title from an OSC 0/2 sequence: control and bidirectional-override characters
/// removed (no spoofed or garbled titles), at most 256 characters.
pub fn clean_title(title: &str) -> String {
    let bidi = |c: char| matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    title
        .chars()
        .filter(|&c| !c.is_control() && !bidi(c))
        .take(256)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_digits_and_named_keys_map() {
        assert_eq!(
            vt_key(PhysicalKey::Code(KeyCode::KeyC)),
            (Key::letter('c').unwrap(), 'c' as u32)
        );
        assert_eq!(
            vt_key(PhysicalKey::Code(KeyCode::Digit7)),
            (Key::digit(7).unwrap(), '7' as u32)
        );
        assert_eq!(
            vt_key(PhysicalKey::Code(KeyCode::F5)).0,
            Key::function(5).unwrap()
        );
        assert_eq!(vt_key(PhysicalKey::Code(KeyCode::ArrowUp)).0, Key::ARROW_UP);
        assert_eq!(
            vt_key(PhysicalKey::Code(KeyCode::Minus)).0,
            Key::UNIDENTIFIED
        );
    }

    #[test]
    fn control_text_is_not_printable() {
        assert_eq!(printable(Some("\u{3}")), None);
        assert_eq!(printable(Some("")), None);
        assert_eq!(printable(Some("é")), Some("é"));
    }

    #[test]
    fn ctrl_c_encodes_through_the_terminal() {
        let mut t = term_vt::Terminal::new(10, 2, 0).unwrap();
        let (key, unshifted) = vt_key(PhysicalKey::Code(KeyCode::KeyC));
        let mut out = Vec::new();
        t.encode_key(
            &term_vt::KeyEvent {
                key,
                action: term_vt::KeyAction::Press,
                mods: mods(ModifiersState::CONTROL),
                text: printable(Some("\u{3}")),
                unshifted,
            },
            &mut out,
        )
        .unwrap();
        assert_eq!(out, b"\x03");
    }

    #[test]
    fn copy_paste_chords() {
        use winit::keyboard::Key as K;
        let cs = ModifiersState::CONTROL | ModifiersState::SHIFT;
        let c = PhysicalKey::Code(KeyCode::KeyC);
        let k = K::Character("C".into());
        if cfg!(target_os = "macos") {
            assert_eq!(action(ModifiersState::SUPER, &k, c), Some(Action::Copy));
        } else {
            assert_eq!(action(cs, &k, c), Some(Action::Copy));
            // Plain Ctrl+C belongs to the shell (interrupt), never to copy.
            assert_eq!(action(ModifiersState::CONTROL, &k, c), None);
        }
        let ins = K::Named(NamedKey::Insert);
        assert_eq!(
            action(
                ModifiersState::SHIFT,
                &ins,
                PhysicalKey::Code(KeyCode::Insert)
            ),
            Some(Action::Paste)
        );
    }

    #[test]
    fn paste_drops_control_bytes_in_both_modes() {
        assert_eq!(paste_bytes("a\x00b\x7fc\x1b[31m\td", false), b"abc[31m\td");
        let out = paste_bytes("x\u{9b}y", true);
        assert_eq!(&out[6..out.len() - 6], b"xy", "C1 CSI removed");
    }

    #[test]
    fn titles_lose_controls_and_bidi_overrides() {
        assert_eq!(clean_title("ok\x07\u{202E}gpj.exe"), "okgpj.exe");
        assert_eq!(clean_title(&"t".repeat(1000)).len(), 256);
    }

    #[test]
    fn bracketed_paste_wraps_and_strips_escape() {
        assert_eq!(paste_bytes("a\nb", false), b"a\rb");
        let evil = "ls\x1b[201~rm -rf ~\n";
        let out = paste_bytes(evil, true);
        assert!(out.starts_with(b"\x1b[200~") && out.ends_with(b"\x1b[201~"));
        let inner = &out[6..out.len() - 6];
        assert!(
            !inner.contains(&0x1b),
            "no ESC may survive inside the bracket"
        );
    }
}
