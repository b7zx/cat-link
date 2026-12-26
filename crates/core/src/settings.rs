//! What the app remembers, in the same text file format as before.

use crate::{codec, keymap, session::Inputs};
use std::collections::BTreeMap;

/// Which key each part of the controller presses. An empty key means nothing.
pub type PadMap = BTreeMap<String, String>;

pub fn default_pad() -> PadMap {
    keymap::PAD.iter().map(|(control, _, code)| (control.to_string(), code.to_string())).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub program: String,
    pub name: String,
    pub inputs: Inputs,
    pub plays: bool,
    pub lines: u32,
    /// None is as many as the friend's screen can show.
    pub fps: Option<u32>,
    pub picture_mode: usize,
    pads: BTreeMap<String, PadMap>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            program: String::new(),
            name: String::new(),
            inputs: Inputs::default(),
            plays: false,
            lines: 1080,
            fps: Some(60),
            picture_mode: 0,
            pads: BTreeMap::new(),
        }
    }
}

/// Windows doesn't care about upper and lower case in paths.
fn path_key(program: &str) -> String {
    if cfg!(windows) { program.to_lowercase() } else { program.to_owned() }
}

impl Settings {
    /// Lines that make no sense are skipped.
    pub fn read(text: &str) -> Self {
        let mut s = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key {
                "program" => s.program = value.to_owned(),
                "name" => s.name = codec::clean(value, 24),
                "side" => s.plays = value == "play",
                "keyboard" => s.inputs.keyboard = value != "off",
                "mouse" => s.inputs.mouse = value != "off",
                "controller" => s.inputs.controller = value != "off",
                "picture" => s.lines = value.parse().ok().filter(|n| [720, 1080, 1440, 2160].contains(n)).unwrap_or(1080),
                "frames" if value == "unlimited" => s.fps = None,
                "frames" => s.fps = Some(value.parse().ok().filter(|n| [30, 60, 120].contains(n)).unwrap_or(60)),
                "picture mode" => s.picture_mode = value.parse().unwrap_or(0),
                _ => {
                    let Some(control) = key.strip_prefix("pad ") else { continue };
                    let Some((program, code)) = value.rsplit_once('|').filter(|(p, _)| !p.is_empty()) else { continue };
                    if keymap::PAD.iter().any(|p| p.0 == control) && (code.is_empty() || keymap::name(code).is_some()) {
                        s.pad_mut(program).insert(control.to_owned(), code.to_owned());
                    }
                }
            }
        }
        s
    }

    pub fn pad(&self, program: &str) -> PadMap {
        self.pads.get(&path_key(program)).cloned().unwrap_or_else(default_pad)
    }

    pub fn pad_mut(&mut self, program: &str) -> &mut PadMap {
        self.pads.entry(path_key(program)).or_insert_with(default_pad)
    }

    pub fn write(&self) -> String {
        let on = |b| if b { "on" } else { "off" };
        let fps = self.fps.map_or("unlimited".into(), |f| f.to_string());
        // Linux allows line breaks in paths, and they would break the file.
        let program = if self.program.contains(['\n', '\r']) { "" } else { &self.program };
        let mut text = format!(
            "program={program}\nname={}\nside={}\npicture={}\nframes={fps}\npicture mode={}\nkeyboard={}\nmouse={}\ncontroller={}\n",
            self.name,
            if self.plays { "play" } else { "share" },
            self.lines,
            self.picture_mode,
            on(self.inputs.keyboard),
            on(self.inputs.mouse),
            on(self.inputs.controller),
        );
        let normal = default_pad();
        for (program, pad) in self.pads.iter().filter(|(p, _)| !p.contains(['\n', '\r'])) {
            for (control, code) in pad.iter().filter(|(c, k)| normal.get(*c) != Some(k)) {
                text.push_str(&format!("pad {control}={program}|{code}\n"));
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_survives_saving() {
        let mut s =
            Settings { program: "/games/a=b|c".into(), name: "Zoë".into(), plays: true, lines: 2160, fps: None, ..Settings::default() };
        s.inputs.mouse = false;
        s.pad_mut("/games/a=b|c").insert("A".into(), "Mouse0".into());
        s.pad_mut("/games/a=b|c").insert("B".into(), String::new());
        assert_eq!(Settings::read(&s.write()), s);
    }

    #[test]
    fn a_2_3_file_is_understood() {
        let s = Settings::read(
            "program=C:\\Game.exe\r\nside=play\r\npicture=1440\r\nframes=120\r\nkeyboard=off\r\npad A=C:\\Game.exe|Space\r\n",
        );
        assert_eq!((s.program.as_str(), s.plays, s.lines, s.fps, s.inputs.keyboard), ("C:\\Game.exe", true, 1440, Some(120), false));
        assert_eq!(s.pad("C:\\Game.exe")["A"], "Space");
        assert_eq!(s.pad("C:\\Game.exe")["X"], "KeyX");
    }

    #[test]
    fn nonsense_falls_back() {
        let s = Settings::read("picture=99\nframes=7\npad Z=x|KeyA\npad A=x|Bogus\npad A=|KeyA\nhello\n=\n");
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn line_breaks_in_paths_cannot_add_settings() {
        let mut s = Settings { program: "x\nside=play".into(), ..Settings::default() };
        s.pad_mut("y\nside=play").insert("A".into(), "Space".into());
        assert!(!Settings::read(&s.write()).plays);
    }
}
