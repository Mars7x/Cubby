//! Keys as Chromium knows them. Skaera names a key (`"a"`, `"f5"`, `"["`,
//! `"pageup"`) and gives the text it types; Chromium on Linux takes a key's
//! Windows virtual key code, which its handling of keys keys on, and its X
//! keycode, from which it tells the page which key it was
//! (`KeyboardEvent.code`), as CEF's own `cefclient` sends them.
//!
//! The X keycode is the one the compositor sent with the key (Skaera's
//! `keycode`). A key with none (typed by an input method, or made by a
//! test) takes the one it has on a US keyboard ([`Codes::native`]).

use crate::Modifiers;

/// A key's codes: its Windows virtual key code and its X keycode, 0 each
/// where it has none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Codes {
    /// The Windows virtual key code.
    pub windows: u16,
    /// The X keycode (the evdev code plus 8), as on a US keyboard: for a
    /// key that comes without the compositor's.
    pub native: u32,
}

/// Named keys: Skaera's name, the Windows virtual key code, the X keycode.
const NAMED: &[(&str, u16, u32)] = &[
    // Editing and moving about.
    ("backspace", 0x08, 22),
    ("tab", 0x09, 23),
    ("enter", 0x0D, 36),
    ("escape", 0x1B, 9),
    ("space", 0x20, 65),
    ("pageup", 0x21, 112),
    ("pagedown", 0x22, 117),
    ("end", 0x23, 115),
    ("home", 0x24, 110),
    ("left", 0x25, 113),
    ("up", 0x26, 111),
    ("right", 0x27, 114),
    ("down", 0x28, 116),
    ("insert", 0x2D, 118),
    ("delete", 0x2E, 119),
    // The number pad's 5 with Num Lock off.
    ("begin", 0x0C, 84),
    ("print", 0x2C, 107),
    ("pause", 0x13, 127),
    ("menu", 0x5D, 135),
    ("caps_lock", 0x14, 66),
    ("num_lock", 0x90, 77),
    ("scroll_lock", 0x91, 78),
    // Modifiers, left and right alike, as Chromium takes them.
    ("shift", 0x10, 50),
    ("shift_l", 0x10, 50),
    ("shift_r", 0x10, 62),
    ("control", 0x11, 37),
    ("control_l", 0x11, 37),
    ("control_r", 0x11, 105),
    ("alt", 0x12, 64),
    ("alt_l", 0x12, 64),
    ("alt_r", 0x12, 108),
    ("iso_level3_shift", 0xE1, 108),
    ("super", 0x5B, 133),
    ("super_l", 0x5B, 133),
    ("super_r", 0x5C, 134),
    ("meta_l", 0x5B, 133),
    ("meta_r", 0x5C, 134),
    ("platform", 0x5B, 133),
    // The number pad's operators (Skaera drops their `kp_`).
    ("multiply", 0x6A, 63),
    ("add", 0x6B, 86),
    ("separator", 0x6C, 129),
    ("subtract", 0x6D, 82),
    ("decimal", 0x6E, 91),
    ("divide", 0x6F, 106),
    ("equal", 0xBB, 125),
    // Punctuation, unshifted and shifted, by its place on a US keyboard
    // (the `VK_OEM_` codes).
    (";", 0xBA, 47),
    (":", 0xBA, 47),
    ("=", 0xBB, 21),
    ("+", 0xBB, 21),
    (",", 0xBC, 59),
    ("<", 0xBC, 59),
    ("-", 0xBD, 20),
    ("_", 0xBD, 20),
    (".", 0xBE, 60),
    (">", 0xBE, 60),
    ("/", 0xBF, 61),
    ("?", 0xBF, 61),
    ("`", 0xC0, 49),
    ("~", 0xC0, 49),
    ("[", 0xDB, 34),
    ("{", 0xDB, 34),
    ("\\", 0xDC, 51),
    ("|", 0xDC, 51),
    ("]", 0xDD, 35),
    ("}", 0xDD, 35),
    ("'", 0xDE, 48),
    ("\"", 0xDE, 48),
    // The digits' shifted symbols.
    (")", 0x30, 19),
    ("!", 0x31, 10),
    ("@", 0x32, 11),
    ("#", 0x33, 12),
    ("$", 0x34, 13),
    ("%", 0x35, 14),
    ("^", 0x36, 15),
    ("&", 0x37, 16),
    ("*", 0x38, 17),
    ("(", 0x39, 18),
    // Browser and media keys (Skaera names them by their keysyms).
    ("back", 0xA6, 166),
    ("forward", 0xA7, 167),
    ("xf86reload", 0xA8, 181),
    ("xf86search", 0xAA, 225),
    ("xf86homepage", 0xAC, 180),
    ("xf86audiomute", 0xAD, 121),
    ("xf86audiolowervolume", 0xAE, 122),
    ("xf86audioraisevolume", 0xAF, 123),
    ("xf86audionext", 0xB0, 171),
    ("xf86audioprev", 0xB1, 173),
    ("xf86audiostop", 0xB2, 174),
    ("xf86audioplay", 0xB3, 172),
];

/// The letters' X keycodes, a to z.
const LETTERS: [u32; 26] = [
    38, 56, 54, 40, 26, 41, 42, 43, 31, 44, 45, 46, 58, 57, 32, 33, 24, 27, 39, 28, 30, 55, 25, 53,
    29, 52,
];

/// The codes of the key Skaera names `name`.
pub fn codes(name: &str) -> Codes {
    if let Some((_, windows, native)) = NAMED.iter().find(|(named, ..)| *named == name) {
        return Codes {
            windows: *windows,
            native: *native,
        };
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphabetic() {
            let c = c.to_ascii_uppercase();
            return Codes {
                windows: c as u16,
                native: LETTERS[(c as u8 - b'A') as usize],
            };
        }
        if let Some(digit) = c.to_digit(10) {
            // 1 to 9 are keycodes 10 to 18, and 0 follows them.
            return Codes {
                windows: c as u16,
                native: if digit == 0 { 19 } else { 9 + digit },
            };
        }
    }
    // F1 to F24.
    if let Some(number) = name
        .strip_prefix('f')
        .and_then(|number| number.parse::<u16>().ok())
        .filter(|number| (1..=24).contains(number))
    {
        let native = match number {
            1..=10 => 66 + u32::from(number),
            11 | 12 => 84 + u32::from(number),
            _ => 178 + u32::from(number),
        };
        return Codes {
            windows: 0x6F + number,
            native,
        };
    }
    Codes::default()
}

/// The text a key going down types: what Skaera says it types, or a carriage
/// return for Enter (which Skaera types nothing for, and which Chromium
/// submits forms and breaks lines on); none for a shortcut (with Control,
/// Alt or Super held).
pub fn typed(name: &str, key_char: Option<&str>, modifiers: Modifiers) -> String {
    if modifiers.control || modifiers.alt || modifiers.meta {
        return String::new();
    }
    match (name, key_char) {
        ("enter", _) => "\r".to_owned(),
        (_, Some(text)) => text.to_owned(),
        _ => String::new(),
    }
}

/// What a key does to the clipboard, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clipboard {
    /// Copies the selection.
    Copy,
    /// Cuts the selection.
    Cut,
    /// Pastes.
    Paste,
}

/// The clipboard's keys, as Chromium on Linux has them: Control with C, X
/// or V (Shift too, for pasting plain text), Control+Insert,
/// Shift+Delete, Shift+Insert, and keyboards' own Copy, Cut and Paste.
pub fn clipboard(name: &str, modifiers: Modifiers) -> Option<Clipboard> {
    if modifiers.alt || modifiers.meta {
        return None;
    }
    let (control, shift) = (modifiers.control, modifiers.shift);
    match name {
        "copy" => Some(Clipboard::Copy),
        "cut" => Some(Clipboard::Cut),
        "paste" => Some(Clipboard::Paste),
        "c" if control => Some(Clipboard::Copy),
        "x" if control => Some(Clipboard::Cut),
        "v" if control => Some(Clipboard::Paste),
        "insert" if control && !shift => Some(Clipboard::Copy),
        "insert" if shift && !control => Some(Clipboard::Paste),
        "delete" if shift && !control => Some(Clipboard::Cut),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(control: bool, shift: bool, alt: bool) -> Modifiers {
        Modifiers {
            shift,
            control,
            alt,
            meta: false,
        }
    }

    #[test]
    fn keys_have_windows_and_x_codes() {
        let code = |name| {
            let codes = codes(name);
            (codes.windows, codes.native)
        };
        assert_eq!(code("a"), (0x41, 38));
        assert_eq!(code("A"), (0x41, 38));
        assert_eq!(code("q"), (0x51, 24));
        assert_eq!(code("z"), (0x5A, 52));
        assert_eq!(code("m"), (0x4D, 58));
        assert_eq!(code("1"), (0x31, 10));
        assert_eq!(code("9"), (0x39, 18));
        assert_eq!(code("0"), (0x30, 19));
        assert_eq!(code("!"), code("1"));
        assert_eq!(code("f1"), (0x70, 67));
        assert_eq!(code("f10"), (0x79, 76));
        assert_eq!(code("f11"), (0x7A, 95));
        assert_eq!(code("f12"), (0x7B, 96));
        assert_eq!(code("f13"), (0x7C, 191));
        assert_eq!(code("f24"), (0x87, 202));
        assert_eq!(code("f25"), (0, 0));
        assert_eq!(code("["), (0xDB, 34));
        assert_eq!(code("{"), code("["));
        assert_eq!(code("'"), (0xDE, 48));
        assert_eq!(code("/"), (0xBF, 61));
        assert_eq!(code("enter"), (0x0D, 36));
        assert_eq!(code("pageup"), (0x21, 112));
        assert_eq!(code("delete"), (0x2E, 119));
        assert_eq!(code("divide"), (0x6F, 106));
        assert_eq!(code("super_l"), (0x5B, 133));
        assert_eq!(code("é"), (0, 0));
        assert_eq!(code(""), (0, 0));
    }

    #[test]
    fn every_named_key_is_named_once_with_codes() {
        for (index, (name, windows, native)) in NAMED.iter().enumerate() {
            assert!(*windows != 0 && *native != 0, "{name}");
            assert!(
                !NAMED[index + 1..].iter().any(|(other, ..)| other == name),
                "{name} twice"
            );
        }
    }

    #[test]
    fn keys_type_their_text_unless_a_shortcut() {
        assert_eq!(typed("a", Some("a"), held(false, false, false)), "a");
        assert_eq!(typed("a", Some("A"), held(false, true, false)), "A");
        assert_eq!(typed("enter", None, held(false, false, false)), "\r");
        assert_eq!(typed("enter", None, held(false, true, false)), "\r");
        assert_eq!(typed("a", Some("a"), held(true, false, false)), "");
        assert_eq!(typed("a", Some("a"), held(false, false, true)), "");
        assert_eq!(typed("backspace", None, held(false, false, false)), "");
    }

    #[test]
    fn the_clipboards_keys_are_known() {
        assert_eq!(
            clipboard("c", held(true, false, false)),
            Some(Clipboard::Copy)
        );
        assert_eq!(
            clipboard("x", held(true, false, false)),
            Some(Clipboard::Cut)
        );
        assert_eq!(
            clipboard("v", held(true, false, false)),
            Some(Clipboard::Paste)
        );
        assert_eq!(
            clipboard("v", held(true, true, false)),
            Some(Clipboard::Paste)
        );
        assert_eq!(
            clipboard("insert", held(true, false, false)),
            Some(Clipboard::Copy)
        );
        assert_eq!(
            clipboard("insert", held(false, true, false)),
            Some(Clipboard::Paste)
        );
        assert_eq!(
            clipboard("delete", held(false, true, false)),
            Some(Clipboard::Cut)
        );
        assert_eq!(clipboard("c", held(false, false, false)), None);
        assert_eq!(clipboard("c", held(true, false, true)), None);
        assert_eq!(clipboard("delete", held(false, false, false)), None);
    }
}
