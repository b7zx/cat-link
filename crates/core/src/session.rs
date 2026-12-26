//! The sharing side: who may come in, and what they may do.

use crate::{
    input::{Grip, Step},
    invite::Invite,
    link::{self, Link},
};
use std::{collections::HashMap, mem, time::Instant};

const RESUME_MS: u64 = 90_000;
const QUIET_MS: u64 = 1_500;
const STALE_MS: u64 = 2_500;
const GONE_MS: u64 = 15_000;
const DROP_MS: u64 = 2_500;
const LINE_MS: u64 = 12_000;
const MOST_PER_SECOND: u32 = 4_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Idle,
    Starting,
    Waiting,
    Asking,
    Together,
}

/// Where the friend's pointer is, if it's over the picture, and whether the game hides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointer {
    pub hidden: bool,
    pub at: Option<(i32, i32)>,
}

/// Presses keys and moves the mouse on this PC. It has to refuse whenever the shared program isn't in front.
pub trait Pilot {
    fn key(&mut self, code: &str, down: bool);
    fn button(&mut self, which: u8, down: bool);
    fn wheel(&mut self, dx: i32, dy: i32);
    fn pad(&mut self, control: &str, down: bool);
    /// `x` and `y` go from 0 to 65535 across the picture, or are -1.
    fn steer(&mut self, dx: i32, dy: i32, x: i32, y: i32);
    fn pointer(&mut self) -> Pointer;
    fn release_all(&mut self);
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// Text for the page in the browser.
    Page(String),
    Changed,
    /// Somebody with the invite wants to come in.
    Asked(String),
    /// What the friend's PC says about itself.
    Reported(Vec<String>),
    Log(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inputs {
    pub keyboard: bool,
    pub mouse: bool,
    pub controller: bool,
}

impl Default for Inputs {
    fn default() -> Self {
        Self { keyboard: true, mouse: true, controller: true }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Quality {
    pub kbps: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

struct Resume {
    key: [u8; 32],
    playing: bool,
    until: u64,
}

pub struct Session<P> {
    pub pilot: P,
    clock: Box<dyn Fn() -> u64 + Send>,
    events: Vec<Event>,
    stage: Stage,
    invite: Option<Invite>,
    links: HashMap<String, Link>,
    friend: Option<String>,
    grip: Grip,
    resume: Option<Resume>,
    line: String,
    line_at: u64,
    line_id: u32,
    last_heard: u64,
    second: u64,
    in_second: u32,
    holding: bool,
    hidden: bool,
    room: bool,
    live: bool,
    playing: bool,
    away: bool,
    whole: bool,
    old_friend: bool,
    inputs: Inputs,
    size: (u32, u32),
    fallback: bool,
    ping: u32,
    problem: Option<String>,
}

fn number(text: &str, low: i32, high: i32) -> Option<i32> {
    text.parse().ok().filter(|n| (low..=high).contains(n))
}

impl<P: Pilot> Session<P> {
    pub fn new(pilot: P) -> Self {
        let born = Instant::now();
        Self::with_clock(pilot, move || born.elapsed().as_millis() as u64)
    }

    /// `clock` gives milliseconds and never goes back.
    pub fn with_clock(pilot: P, clock: impl Fn() -> u64 + Send + 'static) -> Self {
        Self {
            pilot,
            clock: Box::new(clock),
            events: Vec::new(),
            stage: Stage::Idle,
            invite: None,
            links: HashMap::new(),
            friend: None,
            grip: Grip::default(),
            resume: None,
            line: String::new(),
            line_at: 0,
            line_id: 0,
            last_heard: 0,
            second: 0,
            in_second: 0,
            holding: false,
            hidden: false,
            room: false,
            live: false,
            playing: false,
            away: false,
            whole: false,
            old_friend: false,
            inputs: Inputs::default(),
            size: (0, 0),
            fallback: false,
            ping: 0,
            problem: None,
        }
    }

    /// What happened since the last call. Collect it after every call to anything else here.
    pub fn events(&mut self) -> Vec<Event> {
        mem::take(&mut self.events)
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }
    pub fn invite(&self) -> Option<&Invite> {
        self.invite.as_ref()
    }
    pub fn playing(&self) -> bool {
        self.playing
    }
    pub fn away(&self) -> bool {
        self.away
    }
    pub fn inputs(&self) -> Inputs {
        self.inputs
    }
    pub fn ping(&self) -> u32 {
        self.ping
    }
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }
    /// Somebody tried to come in with the old web page.
    pub fn old_friend(&self) -> bool {
        self.old_friend
    }
    pub fn line_up(&self) -> bool {
        self.line == "connected"
    }
    pub fn friend_name(&self) -> &str {
        self.friend_link().map_or("", |l| &l.name)
    }
    pub fn friend_version(&self) -> &str {
        self.friend_link().map_or("", |l| &l.version)
    }

    /// Goes through VDO.Ninja's other server, for networks that block the usual one. Set it before `start`.
    pub fn set_fallback(&mut self, on: bool) {
        self.fallback = on;
    }

    fn friend_link(&self) -> Option<&Link> {
        self.links.get(self.friend.as_ref()?)
    }

    fn now(&self) -> u64 {
        (self.clock)()
    }

    fn page(&mut self, text: impl Into<String>) {
        self.events.push(Event::Page(text.into()));
    }

    fn changed(&mut self) {
        self.events.push(Event::Changed);
    }

    fn send(&mut self, uuid: &str, text: &str) {
        if let Some(sealed) = self.links.get_mut(uuid).map(|l| l.seal(text)) {
            self.page(format!("send\t{uuid}\t{sealed}"));
        }
    }

    fn tell(&mut self, text: &str) {
        if let Some(friend) = self.friend.clone() {
            self.send(&friend, text);
        }
    }

    fn tell_fast(&mut self, text: &str) {
        let Some(friend) = &self.friend else { return };
        if let Some(sealed) = self.links.get_mut(friend).map(|l| l.seal_fast(text)) {
            self.page(format!("fast\t{sealed}"));
        }
    }

    pub fn start(&mut self, invite: Invite, whole: bool, q: Quality) {
        self.clear();
        let more = if self.fallback { "\tproxy" } else { "" };
        self.page(format!("share\t{}\t{}\t{}\t{}\t{}\t{}{more}", invite.id, invite.vdo_password, q.kbps, q.width, q.height, q.fps));
        self.invite = Some(invite);
        self.whole = whole;
        self.size = (q.width, q.height);
        self.problem = None;
        self.room = false;
        self.live = false;
        self.old_friend = false;
        self.stage = Stage::Starting;
        self.changed();
    }

    pub fn stop(&mut self) {
        if self.stage == Stage::Idle {
            return;
        }
        let proven: Vec<String> = self.links.iter().filter(|(_, l)| l.proven).map(|(u, _)| u.clone()).collect();
        for uuid in proven {
            self.send(&uuid, "bye");
        }
        self.page("stop");
        self.clear();
        self.changed();
    }

    pub fn fail(&mut self, reason: impl Into<String>) {
        if self.stage != Stage::Idle {
            self.stop();
            self.problem = Some(reason.into());
            self.changed();
        }
    }

    fn clear(&mut self) {
        self.drop_friend();
        self.links.clear();
        self.invite = None;
        self.resume = None;
        self.stage = Stage::Idle;
    }

    fn drop_friend(&mut self) {
        self.let_go();
        if self.friend.take().is_some() {
            self.page("hangup");
        }
        self.line.clear();
        self.playing = false;
        self.ping = 0;
        self.grip.reset();
    }

    fn let_go(&mut self) {
        self.pilot.release_all();
        self.holding = false;
    }

    /// Text from the page in the browser.
    pub fn from_page(&mut self, message: &str) {
        let parts: Vec<&str> = message.split('\t').collect();
        match parts[..] {
            ["room" | "live"] => {
                if parts[0] == "room" {
                    self.room = true;
                } else {
                    self.live = true;
                }
                if self.stage == Stage::Starting && self.room && self.live {
                    self.stage = Stage::Waiting;
                    self.changed();
                }
            }
            ["peer", uuid, "0"] => self.gone(uuid),
            ["data", uuid, payload] => self.hear(uuid, payload),
            ["fast", payload] => self.hear_fast(payload),
            ["signal", ..] if self.stage == Stage::Together => self.tell(&format!("sig {}", &message["signal\t".len()..])),
            ["line", state] if self.stage == Stage::Together && state != "open" => {
                self.line = state.to_owned();
                self.line_at = self.now();
                self.events.push(Event::Log(format!("line: {}", crate::codec::clean(state, 20))));
                if state == "failed" {
                    self.reach();
                }
                self.changed();
            }
            _ => {}
        }
    }

    /// Asks the page for a new direct line.
    fn reach(&mut self) {
        self.line = "reaching".into();
        self.line_at = self.now();
        self.grip.reset();
        self.line_id += 1;
        self.page(format!("line\t{}", self.line_id));
    }

    fn remember(&mut self, uuid: &str) {
        if self.stage != Stage::Together {
            return;
        }
        let until = self.now() + RESUME_MS;
        self.resume = self.links.get(uuid).map(|l| Resume { key: l.resume_key, playing: self.playing, until });
    }

    fn gone(&mut self, uuid: &str) {
        if !self.links.contains_key(uuid) {
            return;
        }
        if self.friend.as_deref() == Some(uuid) {
            self.remember(uuid);
            self.drop_friend();
            self.stage = Stage::Waiting;
            self.changed();
        }
        self.links.remove(uuid);
    }

    fn hear(&mut self, uuid: &str, payload: &str) {
        if !matches!(self.stage, Stage::Waiting | Stage::Asking | Stage::Together) {
            return;
        }
        if link::greets(payload) {
            self.greeted(uuid, payload);
            return;
        }
        let is_friend = self.friend.as_deref() == Some(uuid);
        let Some(link) = self.links.get_mut(uuid) else {
            if !self.old_friend && self.invite.as_ref().is_some_and(|v| link::outdated(v, payload)) {
                self.old_friend = true;
                self.events.push(Event::Log("friend: came with the old web page".into()));
                self.changed();
            }
            return;
        };
        if link.quits(payload) {
            if is_friend {
                self.dismiss();
            }
            return;
        }
        let Some(text) = link.open(payload) else {
            if link.torn() && is_friend {
                self.send(uuid, "again");
            }
            return;
        };
        if link.proven {
            if is_friend {
                self.last_heard = self.now();
                self.obey(&text);
            }
            return;
        }
        if text != "ready" || self.friend.is_some() {
            return;
        }
        link.proven = true;
        let (name, resumed) = (link.name.clone(), link.resumed);
        self.friend = Some(uuid.to_owned());
        self.last_heard = self.now();
        self.old_friend = false;
        if resumed && let Some(resume) = self.resume.take() {
            self.events.push(Event::Log("share: your friend is back".into()));
            self.admit(resume.playing);
            return;
        }
        self.send(uuid, "wait");
        self.stage = Stage::Asking;
        self.changed();
        self.events.push(Event::Asked(name));
    }

    fn greeted(&mut self, uuid: &str, payload: &str) {
        let Some(invite) = self.invite.clone().filter(|v| link::vouched(v, payload)) else { return };
        if let Some(old) = self.friend.clone().filter(|f| f != uuid) {
            // Only a friend who went quiet can be replaced.
            if self.now() - self.last_heard < STALE_MS {
                return;
            }
            self.gone(&old);
            self.page(format!("kick\t{old}"));
        }
        if !self.links.get(uuid).is_some_and(|l| l.greeted_by(payload)) {
            if self.friend.as_deref() == Some(uuid) {
                self.remember(uuid);
                self.drop_friend();
                self.stage = Stage::Waiting;
                self.changed();
            }
            let now = self.now();
            let key = self.resume.as_ref().filter(|r| now < r.until).map(|r| &r.key);
            let Some(fresh) = Link::greet(&invite, payload, key) else { return };
            self.links.insert(uuid.to_owned(), fresh);
        }
        let reply = format!("send\t{uuid}\t{}", self.links[uuid].reply);
        self.page(reply);
    }

    pub fn admit(&mut self, play: bool) {
        if self.friend.is_none() || !matches!(self.stage, Stage::Asking | Stage::Waiting) {
            return;
        }
        self.stage = Stage::Together;
        self.playing = play;
        self.tell("in");
        self.tell_size();
        self.tell_away();
        self.tell_control();
        self.reach();
        self.changed();
    }

    pub fn decline(&mut self) {
        if self.friend.is_some() {
            self.tell("no");
            self.dismiss();
        }
    }

    /// The friend is out for good and has to ask again.
    fn dismiss(&mut self) {
        let Some(gone) = self.friend.clone() else { return };
        self.links.remove(&gone);
        self.page(format!("kick\t{gone}"));
        self.drop_friend();
        self.resume = None;
        self.stage = Stage::Waiting;
        self.changed();
    }

    pub fn set_playing(&mut self, on: bool) {
        if self.stage != Stage::Together || self.playing == on {
            return;
        }
        self.playing = on;
        if !on {
            self.let_go();
        }
        self.tell_control();
        self.changed();
    }

    pub fn set_inputs(&mut self, inputs: Inputs) {
        self.inputs = inputs;
        self.let_go();
        if self.stage == Stage::Together {
            self.tell_control();
        }
        self.changed();
    }

    /// Away means the shared program isn't in front, so nothing may be pressed.
    pub fn set_away(&mut self, away: bool) {
        if self.away == away {
            return;
        }
        self.away = away;
        if away {
            self.let_go();
        }
        if self.stage == Stage::Together {
            self.tell_away();
        }
        self.changed();
    }

    pub fn set_size(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || self.size == (width, height) {
            return;
        }
        self.size = (width, height);
        if self.stage == Stage::Together {
            self.tell_size();
        }
    }

    pub fn ask(&mut self, what: &str) {
        if self.stage == Stage::Together {
            self.tell(what);
        }
    }

    fn tell_size(&mut self) {
        self.tell(&format!("size {} {}", self.size.0, self.size.1));
    }

    fn tell_away(&mut self) {
        self.tell(if self.away { "away 1" } else { "away 0" });
    }

    fn tell_control(&mut self) {
        let Inputs { keyboard, mouse, controller } = self.inputs;
        let allowed: String =
            [(controller, 'c'), (keyboard, 'k'), (mouse, 'm')].iter().filter(|(on, _)| self.playing && *on).map(|(_, c)| c).collect();
        let allowed = if allowed.is_empty() { "-" } else { &allowed };
        self.tell(&format!("control {allowed} {}", if self.whole { "whole" } else { "program" }));
    }

    /// Call this a few times a second.
    pub fn tick(&mut self) {
        let Some(friend) = self.friend.clone() else { return };
        let now = self.now();
        let quiet = now - self.last_heard;
        if self.holding && quiet > QUIET_MS {
            self.let_go();
        }
        if self.stage == Stage::Together {
            let since = now - self.line_at;
            let hopeless = match self.line.as_str() {
                "connected" => false,
                "disconnected" => since > DROP_MS,
                _ => since > LINE_MS,
            };
            if hopeless {
                self.reach();
            }
        }
        if quiet >= GONE_MS {
            self.gone(&friend);
            self.page(format!("kick\t{friend}"));
        }
    }

    /// Tells the friend where the pointer is. Call it often while together.
    pub fn look(&mut self) {
        if self.stage == Stage::Together && self.line_up() {
            self.acknowledge();
        }
    }

    fn acknowledge(&mut self) {
        let p = self.pilot.pointer();
        self.hidden = p.hidden;
        let (x, y) = p.at.unwrap_or((-1, -1));
        self.tell_fast(&format!("a {} {} {x} {y}", self.grip.last(), u8::from(p.hidden)));
    }

    fn too_fast(&mut self) -> bool {
        let second = self.now() / 1000;
        if second != self.second {
            self.second = second;
            self.in_second = 0;
        }
        self.in_second += 1;
        self.in_second > MOST_PER_SECOND
    }

    fn hear_fast(&mut self, payload: &str) {
        if self.friend.is_none() || self.stage != Stage::Together || self.too_fast() {
            return;
        }
        let Some(text) = self.friend.as_ref().and_then(|f| self.links.get_mut(f)).and_then(|l| l.open_fast(payload)) else { return };
        self.last_heard = self.now();
        let parts: Vec<&str> = text.split(' ').collect();
        match parts[..] {
            ["t", then, ping] if then.len() < 20 => {
                if let Some(ms) = number(ping, 0, 60_000) {
                    self.ping = ms as u32;
                }
                self.tell_fast(&format!("o {then}"));
                self.acknowledge();
            }
            ["i", ..] => {
                let before = self.grip.last();
                let live = self.playing && !self.away;
                for step in self.grip.take(&parts) {
                    match step {
                        Step::Move { dx, dy, x, y } if live && self.inputs.mouse => self.pilot.steer(dx, dy, x, y),
                        Step::Move { .. } => {}
                        Step::Act(act) => self.act(&act, live),
                    }
                }
                if self.grip.last() != before || self.pilot.pointer().hidden != self.hidden {
                    self.acknowledge();
                }
            }
            _ => {}
        }
    }

    fn act(&mut self, act: &[&str], live: bool) {
        if act[0] == "0" {
            self.let_go();
            return;
        }
        if !live {
            return;
        }
        let Inputs { keyboard, mouse, controller } = self.inputs;
        match *act {
            [how @ ("d" | "r" | "u"), code] if keyboard && code.len() <= 20 => {
                self.holding = true;
                self.pilot.key(code, how != "u");
            }
            [how @ ("p" | "q"), control] if controller && control.len() <= 10 => {
                self.holding = true;
                self.pilot.pad(control, how == "p");
            }
            ["b", which, x, y] if mouse => {
                let Some(which) = number(which, 0, 4) else { return };
                if let (Some(x), Some(y)) = (number(x, 0, 65535), number(y, 0, 65535)) {
                    self.pilot.steer(0, 0, x, y);
                }
                self.holding = true;
                self.pilot.button(which as u8, true);
            }
            ["n", which] if mouse => {
                if let Some(which) = number(which, 0, 4) {
                    self.pilot.button(which as u8, false);
                }
            }
            ["w", dx, dy] if mouse => {
                if let (Some(dx), Some(dy)) = (number(dx, -2400, 2400), number(dy, -2400, 2400)) {
                    self.pilot.wheel(dx, dy);
                }
            }
            _ => {}
        }
    }

    fn obey(&mut self, text: &str) {
        if let Some(signal) = text.strip_prefix("sig ") {
            if self.stage == Stage::Together {
                self.page(format!("signal\t{}", signal.replace('\t', " ")));
            }
            return;
        }
        let parts: Vec<&str> = text.split(' ').collect();
        match parts[0] {
            "hb" => self.tell("hb"),
            "bye" => self.dismiss(),
            "far" | "seen" | "about" | "note" if self.stage == Stage::Together => {
                self.events.push(Event::Reported(parts.into_iter().map(str::to_owned).collect()));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::Greeting;
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    };

    #[derive(Default)]
    struct Fake(Vec<String>);

    impl Pilot for Fake {
        fn key(&mut self, code: &str, down: bool) {
            self.0.push(format!("key {code} {down}"));
        }
        fn button(&mut self, which: u8, down: bool) {
            self.0.push(format!("button {which} {down}"));
        }
        fn wheel(&mut self, dx: i32, dy: i32) {
            self.0.push(format!("wheel {dx} {dy}"));
        }
        fn pad(&mut self, control: &str, down: bool) {
            self.0.push(format!("pad {control} {down}"));
        }
        fn steer(&mut self, dx: i32, dy: i32, x: i32, y: i32) {
            self.0.push(format!("steer {dx} {dy} {x} {y}"));
        }
        fn pointer(&mut self) -> Pointer {
            Pointer { hidden: false, at: None }
        }
        fn release_all(&mut self) {
            self.0.push("release".into());
        }
    }

    struct Table {
        host: Session<Fake>,
        time: Arc<AtomicU64>,
        invite: Invite,
    }

    impl Table {
        fn new() -> Self {
            let time = Arc::new(AtomicU64::new(1_000_000));
            let clock = time.clone();
            let mut host = Session::with_clock(Fake::default(), move || clock.load(Relaxed));
            let invite = Invite::new("abcdefghjkmn", "ABCDEFGHJKMNPQRSTUVWXYZ2");
            host.start(invite.clone(), false, Quality { kbps: 80_000, width: 1920, height: 1080, fps: 60 });
            host.from_page("room");
            assert_eq!(host.stage(), Stage::Starting);
            host.from_page("live");
            assert_eq!(host.stage(), Stage::Waiting);
            host.events();
            Self { host, time, invite }
        }

        fn pass(&self, ms: u64) {
            self.time.fetch_add(ms, Relaxed);
        }

        /// Everything the host sent to `uuid`, opened with `link`.
        fn heard(&mut self, uuid: &str, link: &mut Link) -> Vec<String> {
            let start = format!("send\t{uuid}\t");
            let events = self.host.events();
            events.iter().filter_map(|e| if let Event::Page(p) = e { link.open(p.strip_prefix(&start)?) } else { None }).collect()
        }

        fn join(&mut self, uuid: &str, resume: Option<&[u8; 32]>) -> Option<Link> {
            let hello = Greeting::new(&self.invite, "Zoë", resume);
            self.host.from_page(&format!("data\t{uuid}\t{}", hello.line));
            let start = format!("send\t{uuid}\t");
            let events = self.host.events();
            let reply = events
                .iter()
                .find_map(|e| if let Event::Page(p) = e { p.strip_prefix(&start).filter(|p| link::greets(p)) } else { None })?;
            let mut link = Link::meet(&self.invite, &hello, reply)?;
            self.say(uuid, &mut link, "ready");
            Some(link)
        }

        fn say(&mut self, uuid: &str, link: &mut Link, text: &str) {
            self.host.from_page(&format!("data\t{uuid}\t{}", link.seal(text)));
        }

        fn fast(&mut self, link: &mut Link, text: &str) {
            self.host.from_page(&format!("fast\t{}", link.seal_fast(text)));
        }

        fn did(&mut self) -> Vec<String> {
            mem::take(&mut self.host.pilot.0)
        }
    }

    #[test]
    fn nobody_plays_before_being_let_in() {
        let mut t = Table::new();
        let mut zoe = t.join("u1", None).unwrap();
        assert_eq!((t.host.stage(), t.host.friend_name()), (Stage::Asking, "Zoë"));
        assert_eq!(t.heard("u1", &mut zoe), ["wait"]);
        t.did();
        t.fast(&mut zoe, "i 0 0 5 5 1 d:KeyW");
        assert!(t.did().is_empty());
        t.host.admit(true);
        assert_eq!(t.heard("u1", &mut zoe), ["in", "size 1920 1080", "away 0", "control ckm program"]);
        t.fast(&mut zoe, "i 0 0 5 5 1 d:KeyW");
        assert_eq!(t.did(), ["steer 0 0 5 5", "key KeyW true", "steer 0 0 5 5"]);
    }

    #[test]
    fn watching_away_and_switched_off_inputs_press_nothing() {
        let mut t = Table::new();
        let mut zoe = t.join("u1", None).unwrap();
        t.host.admit(false);
        t.did();
        t.fast(&mut zoe, "i 0 0 5 5 1 d:KeyW b:0:1:1 p:A w:0:120");
        assert!(t.did().is_empty());
        t.host.set_playing(true);
        t.host.set_away(true);
        t.did();
        t.fast(&mut zoe, "i 0 0 5 5 5 d:KeyW b:0:1:1 p:A w:0:120");
        assert!(t.did().is_empty());
        t.host.set_away(false);
        t.host.set_inputs(Inputs { keyboard: false, mouse: false, controller: true });
        t.did();
        t.fast(&mut zoe, "i 0 0 5 5 9 d:KeyW b:0:1:1 p:A w:0:120 n:0");
        assert_eq!(t.did(), ["pad A true"]);
    }

    #[test]
    fn strange_presses_are_ignored() {
        let mut t = Table::new();
        let mut zoe = t.join("u1", None).unwrap();
        t.host.admit(true);
        t.did();
        let long = "K".repeat(21);
        t.fast(&mut zoe, &format!("i 0 0 -1 -1 1 d:{long} b:5:1:1 b:-1:1:1 w:0:9999 zz d w:1 :"));
        assert_eq!(t.did(), ["steer 0 0 -1 -1", "steer 0 0 -1 -1"]);
    }

    #[test]
    fn keys_are_let_go_when_the_friend_goes_quiet() {
        let mut t = Table::new();
        let mut zoe = t.join("u1", None).unwrap();
        t.host.admit(true);
        t.fast(&mut zoe, "i 0 0 -1 -1 1 d:KeyW");
        t.did();
        t.pass(QUIET_MS + 1);
        t.host.tick();
        assert_eq!(t.did(), ["release"]);
        t.pass(GONE_MS);
        t.host.tick();
        assert_eq!(t.host.stage(), Stage::Waiting);
    }

    #[test]
    fn a_lost_friend_comes_back_without_asking_but_not_forever() {
        for (wait, stage) in [(5_000, Stage::Together), (RESUME_MS + 1, Stage::Asking)] {
            let mut t = Table::new();
            let zoe = t.join("u1", None).unwrap();
            t.host.admit(true);
            t.host.from_page("peer\tu1\t0");
            assert_eq!(t.host.stage(), Stage::Waiting);
            t.pass(wait);
            t.join("u2", Some(&zoe.resume_key)).unwrap();
            assert_eq!(t.host.stage(), stage);
            assert_eq!(t.host.playing(), stage == Stage::Together);
        }
    }

    #[test]
    fn a_reload_on_the_same_connection_resumes_too() {
        let mut t = Table::new();
        let zoe = t.join("u1", None).unwrap();
        t.host.admit(true);
        t.join("u1", Some(&zoe.resume_key)).unwrap();
        assert_eq!((t.host.stage(), t.host.playing()), (Stage::Together, true));
    }

    #[test]
    fn a_stranger_cannot_take_or_borrow_the_place() {
        let mut t = Table::new();
        let zoe = t.join("u1", None).unwrap();
        t.host.admit(true);
        assert!(t.join("u2", None).is_none());
        t.pass(STALE_MS + 1);
        t.join("u2", Some(&[9; 32])).unwrap();
        assert_eq!((t.host.stage(), t.host.playing()), (Stage::Asking, false));
        drop(zoe);
    }

    #[test]
    fn declined_and_leaving_friends_have_to_ask_again() {
        for decline in [true, false] {
            let mut t = Table::new();
            let mut zoe = t.join("u1", None).unwrap();
            if decline {
                t.host.decline();
            } else {
                t.host.admit(true);
                t.say("u1", &mut zoe, "bye");
            }
            assert_eq!(t.host.stage(), Stage::Waiting);
            t.join("u2", Some(&zoe.resume_key)).unwrap();
            assert_eq!(t.host.stage(), Stage::Asking);
        }
    }

    #[test]
    fn a_failed_line_is_made_again() {
        let mut t = Table::new();
        t.join("u1", None).unwrap();
        t.host.admit(true);
        t.host.events();
        t.host.from_page("line\tfailed");
        assert!(t.host.events().contains(&Event::Page("line\t2".into())));
        t.host.from_page("line\tconnected");
        assert!(t.host.line_up());
        t.host.from_page("line\tdisconnected");
        t.host.events();
        t.pass(DROP_MS + 1);
        t.host.tick();
        assert!(t.host.events().contains(&Event::Page("line\t3".into())));
    }

    #[test]
    fn a_flood_is_cut_off() {
        let mut t = Table::new();
        let mut zoe = t.join("u1", None).unwrap();
        t.host.admit(true);
        t.did();
        for i in 1..=MOST_PER_SECOND + 500 {
            t.fast(&mut zoe, &format!("i 0 0 -1 -1 {i} w:0:120"));
        }
        assert_eq!(t.did().iter().filter(|d| d.starts_with("wheel")).count(), MOST_PER_SECOND as usize);
    }

    #[test]
    fn stopping_says_bye_and_lets_go() {
        let mut t = Table::new();
        let mut zoe = t.join("u1", None).unwrap();
        t.host.admit(true);
        t.heard("u1", &mut zoe);
        t.did();
        t.host.fail("The program closed.");
        assert_eq!(t.heard("u1", &mut zoe), ["bye"]);
        assert_eq!(t.did(), ["release"]);
        assert_eq!((t.host.stage(), t.host.problem()), (Stage::Idle, Some("The program closed.")));
    }
}
