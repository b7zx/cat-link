//! Turns what the friend's keyboard, mouse and controller do into messages, at the right pace.

use crate::{input::Reins, keymap, session::Inputs};
use std::collections::HashSet;

/// Milliseconds between messages: after a press, and for plain movement.
const GAP: f64 = 2.0;
const MOTION_GAP: f64 = 4.0;
const AGAIN: f64 = 8.0;
const AGAIN_MOST: f64 = 40.0;
const IDLE: f64 = 100.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hold {
    /// The friend's input goes to the host.
    pub on: bool,
    /// The game hides its pointer, so only movement counts.
    pub relative: bool,
    /// The whole PC is shared, so system keys go along.
    pub whole: bool,
}

#[derive(Default)]
pub struct Hands {
    reins: Reins,
    hold: Hold,
    allowed: Option<Inputs>,
    keys: HashSet<&'static str>,
    buttons: HashSet<u8>,
    sent_at: f64,
    again: f64,
    again_at: f64,
}

impl Hands {
    pub fn set(&mut self, hold: Hold, allowed: Inputs) {
        if hold.on != self.hold.on {
            self.keys.clear();
            self.buttons.clear();
            if !hold.on {
                self.reins.forget();
            }
        }
        if hold.relative {
            self.reins.point(-1, -1);
        }
        self.hold = hold;
        self.allowed = Some(allowed);
    }

    pub fn hold(&self) -> Hold {
        self.hold
    }

    fn may(&self, which: impl Fn(Inputs) -> bool) -> bool {
        self.hold.on && self.allowed.is_some_and(which)
    }

    /// True for Ctrl+Shift+F9, which never goes to the host.
    pub fn key(&mut self, code: &str, down: bool) -> bool {
        let Some(code) = keymap::known(code, self.hold.whole).filter(|_| self.may(|i| i.keyboard)) else { return false };
        let held = |a, b| self.keys.contains(a) || self.keys.contains(b);
        if code == "F9" && held("ControlLeft", "ControlRight") && held("ShiftLeft", "ShiftRight") {
            return down;
        }
        // These switch windows on the friend's own PC.
        if !self.hold.whole && matches!(code, "Tab" | "Escape") && held("AltLeft", "AltRight") {
            return false;
        }
        if down {
            let how = if self.keys.insert(code) { "d" } else { "r" };
            self.reins.add(format!("{how}:{code}"));
        } else if self.keys.remove(code) {
            self.reins.add(format!("u:{code}"));
        }
        false
    }

    pub fn slide(&mut self, dx: i32, dy: i32) {
        if self.may(|i| i.mouse) && (dx, dy) != (0, 0) {
            self.reins.slide(dx, dy);
        }
    }

    /// `at` goes from 0 to 65535 across the picture, or is None outside it.
    pub fn point(&mut self, at: Option<(i32, i32)>) {
        if let Some((x, y)) = at.filter(|_| self.may(|i| i.mouse) && !self.hold.relative) {
            self.reins.point(x, y);
        }
    }

    pub fn button(&mut self, which: u8, down: bool, at: Option<(i32, i32)>) {
        if !self.may(|i| i.mouse) || which > 4 {
            return;
        }
        if !down {
            if self.buttons.remove(&which) {
                self.reins.add(format!("n:{which}"));
            }
            return;
        }
        let at = if self.hold.relative { Some((-1, -1)) } else { at };
        let Some((x, y)) = at else { return };
        if !self.hold.relative {
            self.reins.point(x, y);
        }
        if self.buttons.insert(which) {
            self.reins.add(format!("b:{which}:{x}:{y}"));
        }
    }

    pub fn wheel(&mut self, dx: i32, dy: i32) {
        if self.may(|i| i.mouse) && (dx, dy) != (0, 0) {
            self.reins.add(format!("w:{}:{}", dx.clamp(-2400, 2400), dy.clamp(-2400, 2400)));
        }
    }

    pub fn pad(&mut self, control: &str, down: bool) {
        if self.may(|i| i.controller) && keymap::PAD.iter().any(|p| p.0 == control) {
            self.reins.add(format!("{}:{control}", if down { "p" } else { "q" }));
        }
    }

    pub fn received(&mut self, last: i32) {
        self.reins.received(last);
    }

    /// What to send now, and in how many milliseconds to ask again.
    pub fn flush(&mut self, now: f64) -> (Option<String>, f64) {
        let mut text = None;
        if self.reins.dirty() {
            let left = self.sent_at + if self.reins.urgent() { GAP } else { MOTION_GAP } - now;
            if left > 0.0 {
                return (None, left);
            }
            self.again = AGAIN;
            text = Some(self.reins.compose());
        } else if self.reins.waiting() > 0 && now >= self.again_at {
            self.again = (self.again * 1.5).min(AGAIN_MOST);
            text = Some(self.reins.compose());
        }
        if text.is_some() {
            self.sent_at = now;
            self.again_at = now + self.again;
        }
        let next = if self.reins.waiting() > 0 { (self.again_at - now).clamp(1.0, IDLE) } else { IDLE };
        (text, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hands(relative: bool, whole: bool) -> Hands {
        let mut h = Hands::default();
        h.set(Hold { on: true, relative, whole }, Inputs::default());
        h
    }

    fn sent(h: &mut Hands) -> String {
        h.flush(1e9).0.unwrap_or_default()
    }

    #[test]
    fn nothing_is_taken_while_not_playing() {
        let mut h = Hands::default();
        h.key("KeyW", true);
        h.button(0, true, Some((1, 1)));
        h.slide(5, 5);
        h.pad("A", true);
        assert_eq!(h.flush(1e9).0, None);
    }

    #[test]
    fn repeats_and_stray_releases_are_told_apart() {
        let mut h = hands(false, false);
        h.key("KeyA", false);
        h.key("KeyW", true);
        h.key("KeyW", true);
        h.key("KeyW", false);
        h.key("Nonsense", true);
        assert_eq!(sent(&mut h), "i 0 0 -1 -1 1 d:KeyW r:KeyW u:KeyW");
    }

    #[test]
    fn the_release_shortcut_and_window_switching_stay_here() {
        let mut h = hands(false, false);
        h.key("ControlLeft", true);
        h.key("ShiftLeft", true);
        assert!(h.key("F9", true));
        h.set(Hold::default(), Inputs::default());
        assert_eq!(sent(&mut h), "i 0 0 -1 -1 3 0");
        let mut h = hands(false, false);
        h.key("AltLeft", true);
        h.key("Tab", true);
        h.key("MetaLeft", true);
        assert_eq!(sent(&mut h), "i 0 0 -1 -1 1 d:AltLeft");
        let mut h = hands(false, true);
        h.key("AltLeft", true);
        h.key("Tab", true);
        h.key("MetaLeft", true);
        assert_eq!(sent(&mut h), "i 0 0 -1 -1 1 d:AltLeft d:Tab d:MetaLeft");
    }

    #[test]
    fn clicks_need_the_picture_unless_the_pointer_is_hidden() {
        let mut h = hands(false, false);
        h.button(0, true, None);
        h.button(0, false, None);
        h.button(2, true, Some((7, 8)));
        assert_eq!(sent(&mut h), "i 0 0 7 8 1 b:2:7:8");
        let mut h = hands(true, false);
        h.button(0, true, None);
        h.slide(3, -4);
        assert_eq!(sent(&mut h), "i 3 -4 -1 -1 1 b:0:-1:-1");
    }

    #[test]
    fn unanswered_presses_go_out_again_ever_slower() {
        let mut h = hands(false, false);
        h.key("KeyW", true);
        let mut times = Vec::new();
        for ms in 100..300 {
            if h.flush(ms.into()).0.is_some() {
                times.push(ms);
            }
        }
        assert_eq!(times[..5], [100, 108, 120, 138, 165]);
        h.received(1);
        assert_eq!(h.flush(1000.0), (None, IDLE));
    }
}
