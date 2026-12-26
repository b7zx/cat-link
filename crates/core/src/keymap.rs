//! Key names as browsers use them, with PC scan codes. 0x100 marks the extended ones.

const KEYS: &[(&str, u16, &str)] = &[
    ("Digit1", 0x002, "1"),
    ("Digit2", 0x003, "2"),
    ("Digit3", 0x004, "3"),
    ("Digit4", 0x005, "4"),
    ("Digit5", 0x006, "5"),
    ("Digit6", 0x007, "6"),
    ("Digit7", 0x008, "7"),
    ("Digit8", 0x009, "8"),
    ("Digit9", 0x00a, "9"),
    ("Digit0", 0x00b, "0"),
    ("KeyQ", 0x010, "Q"),
    ("KeyW", 0x011, "W"),
    ("KeyE", 0x012, "E"),
    ("KeyR", 0x013, "R"),
    ("KeyT", 0x014, "T"),
    ("KeyY", 0x015, "Y"),
    ("KeyU", 0x016, "U"),
    ("KeyI", 0x017, "I"),
    ("KeyO", 0x018, "O"),
    ("KeyP", 0x019, "P"),
    ("KeyA", 0x01e, "A"),
    ("KeyS", 0x01f, "S"),
    ("KeyD", 0x020, "D"),
    ("KeyF", 0x021, "F"),
    ("KeyG", 0x022, "G"),
    ("KeyH", 0x023, "H"),
    ("KeyJ", 0x024, "J"),
    ("KeyK", 0x025, "K"),
    ("KeyL", 0x026, "L"),
    ("KeyZ", 0x02c, "Z"),
    ("KeyX", 0x02d, "X"),
    ("KeyC", 0x02e, "C"),
    ("KeyV", 0x02f, "V"),
    ("KeyB", 0x030, "B"),
    ("KeyN", 0x031, "N"),
    ("KeyM", 0x032, "M"),
    ("F1", 0x03b, "F1"),
    ("F2", 0x03c, "F2"),
    ("F3", 0x03d, "F3"),
    ("F4", 0x03e, "F4"),
    ("F5", 0x03f, "F5"),
    ("F6", 0x040, "F6"),
    ("F7", 0x041, "F7"),
    ("F8", 0x042, "F8"),
    ("F9", 0x043, "F9"),
    ("F10", 0x044, "F10"),
    ("F11", 0x057, "F11"),
    ("F12", 0x058, "F12"),
    ("Escape", 0x001, "Esc"),
    ("Minus", 0x00c, "-"),
    ("Equal", 0x00d, "="),
    ("Backspace", 0x00e, "Backspace"),
    ("Tab", 0x00f, "Tab"),
    ("BracketLeft", 0x01a, "["),
    ("BracketRight", 0x01b, "]"),
    ("Enter", 0x01c, "Enter"),
    ("ControlLeft", 0x01d, "Left Ctrl"),
    ("Semicolon", 0x027, ";"),
    ("Quote", 0x028, "'"),
    ("Backquote", 0x029, "`"),
    ("ShiftLeft", 0x02a, "Left Shift"),
    ("Backslash", 0x02b, "\\"),
    ("Comma", 0x033, ","),
    ("Period", 0x034, "."),
    ("Slash", 0x035, "/"),
    ("ShiftRight", 0x036, "Right Shift"),
    ("NumpadMultiply", 0x037, "Num *"),
    ("AltLeft", 0x038, "Left Alt"),
    ("Space", 0x039, "Space"),
    ("Numpad7", 0x047, "Num 7"),
    ("Numpad8", 0x048, "Num 8"),
    ("Numpad9", 0x049, "Num 9"),
    ("NumpadSubtract", 0x04a, "Num -"),
    ("Numpad4", 0x04b, "Num 4"),
    ("Numpad5", 0x04c, "Num 5"),
    ("Numpad6", 0x04d, "Num 6"),
    ("NumpadAdd", 0x04e, "Num +"),
    ("Numpad1", 0x04f, "Num 1"),
    ("Numpad2", 0x050, "Num 2"),
    ("Numpad3", 0x051, "Num 3"),
    ("Numpad0", 0x052, "Num 0"),
    ("NumpadDecimal", 0x053, "Num ."),
    ("IntlBackslash", 0x056, "<"),
    ("NumpadEnter", 0x11c, "Num Enter"),
    ("ControlRight", 0x11d, "Right Ctrl"),
    ("NumpadDivide", 0x135, "Num /"),
    ("AltRight", 0x138, "Right Alt"),
    ("Home", 0x147, "Home"),
    ("ArrowUp", 0x148, "Up"),
    ("PageUp", 0x149, "Page Up"),
    ("ArrowLeft", 0x14b, "Left"),
    ("ArrowRight", 0x14d, "Right"),
    ("End", 0x14f, "End"),
    ("ArrowDown", 0x150, "Down"),
    ("PageDown", 0x151, "Page Down"),
    ("Insert", 0x152, "Insert"),
    ("Delete", 0x153, "Delete"),
];

/// Only for when the whole PC is shared.
const WHOLE_KEYS: &[(&str, u16)] = &[
    ("MetaLeft", 0x15b),
    ("MetaRight", 0x15c),
    ("ContextMenu", 0x15d),
    ("CapsLock", 0x03a),
    ("PrintScreen", 0x137),
    ("ScrollLock", 0x046),
];

const MOUSE: &[(&str, &str)] = &[("Mouse0", "Left click"), ("Mouse1", "Middle click"), ("Mouse2", "Right click")];

/// Controller parts, what they are called and which key they press at first.
pub const PAD: &[(&str, &str, &str)] = &[
    ("Up", "D-pad up", "ArrowUp"),
    ("Down", "D-pad down", "ArrowDown"),
    ("Left", "D-pad left", "ArrowLeft"),
    ("Right", "D-pad right", "ArrowRight"),
    ("LSUp", "Left stick up", "ArrowUp"),
    ("LSDown", "Left stick down", "ArrowDown"),
    ("LSLeft", "Left stick left", "ArrowLeft"),
    ("LSRight", "Left stick right", "ArrowRight"),
    ("A", "A", "KeyZ"),
    ("B", "B", "KeyA"),
    ("X", "X", "KeyX"),
    ("Y", "Y", "KeyD"),
    ("LB", "Left bumper", "Tab"),
    ("RB", "Right bumper", "KeyF"),
    ("LT", "Left trigger", "KeyS"),
    ("RT", "Right trigger", "KeyC"),
    ("Back", "Back", "KeyI"),
    ("Start", "Start", "Escape"),
    ("LS", "Left stick press", ""),
    ("RS", "Right stick press", ""),
    ("RSUp", "Right stick up", ""),
    ("RSDown", "Right stick down", ""),
    ("RSLeft", "Right stick left", ""),
    ("RSRight", "Right stick right", ""),
];

pub fn scan(code: &str, whole: bool) -> Option<u16> {
    let wide = || WHOLE_KEYS.iter().find(|k| whole && k.0 == code).map(|k| k.1);
    KEYS.iter().find(|k| k.0 == code).map(|k| k.1).or_else(wide)
}

/// The same code, if it's a key that can be sent.
pub fn known(code: &str, whole: bool) -> Option<&'static str> {
    let wide = || WHOLE_KEYS.iter().find(|k| whole && k.0 == code).map(|k| k.0);
    KEYS.iter().find(|k| k.0 == code).map(|k| k.0).or_else(wide)
}

/// Every key that goes to a shared program.
pub fn codes() -> impl Iterator<Item = &'static str> {
    KEYS.iter().map(|k| k.0)
}

pub fn from_scan(scan: u16, whole: bool) -> Option<&'static str> {
    let wide = || WHOLE_KEYS.iter().find(|k| whole && k.1 == scan).map(|k| k.0);
    KEYS.iter().find(|k| k.1 == scan).map(|k| k.0).or_else(wide)
}

/// What a key or mouse button is called, if a controller may press it.
pub fn name(code: &str) -> Option<&'static str> {
    let mouse = || MOUSE.iter().find(|m| m.0 == code).map(|m| m.1);
    KEYS.iter().find(|k| k.0 == code).map(|k| k.2).or_else(mouse)
}

#[derive(Clone, Copy, Default)]
pub struct Held {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub meta: bool,
}

/// Shortcuts that would reach past the shared program.
pub fn reserved(code: &str, held: Held) -> bool {
    let function = code.len() <= 3 && code.strip_prefix('F').is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()));
    if held.meta {
        return true;
    }
    if ["Shift", "Control", "Alt"].iter().any(|m| code.starts_with(m)) {
        return false;
    }
    if held.alt {
        return held.ctrl || function || matches!(code, "Tab" | "Escape" | "Space" | "Backquote" | "KeyZ" | "KeyR");
    }
    if held.ctrl {
        return matches!(code, "Escape" | "Tab") || (held.shift && function);
    }
    held.shift && (function || matches!(code, "Tab" | "Backquote"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_go_both_ways() {
        for whole in [false, true] {
            for code in KEYS.iter().map(|k| k.0).chain(WHOLE_KEYS.iter().filter(|_| whole).map(|k| k.0)) {
                assert_eq!(from_scan(scan(code, whole).unwrap(), whole), Some(code));
            }
        }
        assert_eq!(scan("MetaLeft", false), None);
        assert_eq!(scan("F10", false), Some(0x44));
    }

    #[test]
    fn pad_defaults_are_real_keys() {
        assert_eq!(PAD.len(), 24);
        assert!(PAD.iter().all(|p| p.2.is_empty() || name(p.2).is_some()));
    }

    #[test]
    fn shortcuts_that_leave_the_program_are_reserved() {
        let (alt, ctrl, shift, meta) = (
            Held { alt: true, ..Held::default() },
            Held { ctrl: true, ..Held::default() },
            Held { shift: true, ..Held::default() },
            Held { meta: true, ..Held::default() },
        );
        for (code, held) in [
            ("Tab", alt),
            ("F4", alt),
            ("Escape", ctrl),
            ("Tab", shift),
            ("KeyW", meta),
            ("ShiftLeft", meta),
            ("Delete", Held { ctrl: true, ..alt }),
            ("F9", Held { shift: true, ..ctrl }),
        ] {
            assert!(reserved(code, held), "{code}");
        }
        for (code, held) in [("KeyW", shift), ("KeyC", ctrl), ("F5", Held::default()), ("ControlLeft", alt), ("KeyF", alt)] {
            assert!(!reserved(code, held), "{code}");
        }
    }
}
