//! The friend's side: joining, playing and coming back after a lost connection.

use crate::{
    codec,
    hands::{Hands, Hold},
    invite::Invite,
    link::{self, Greeting, Link},
    session::Inputs,
};
use std::{collections::HashMap, mem, time::Instant};

const LATE_MS: f64 = 12_000.0;
const SILENT_MS: f64 = 6_000.0;
const AGAIN_MS: f64 = 10_000.0;
const GIVE_UP_MS: f64 = 90_000.0;
const NOTE_MS: f64 = 2_600.0;
const TICK_MS: f64 = 50.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Looking,
    Asking,
    In,
    Lost,
    /// Something went wrong.
    Over,
    /// The friend left or was sent away.
    Done,
    /// The host stopped sharing.
    Gone,
}

impl Way {
    pub fn ended(self) -> bool {
        matches!(self, Self::Over | Self::Done | Self::Gone)
    }
}

#[derive(Debug, PartialEq)]
pub enum Event {
    /// Text for the page in the browser.
    Page(String),
    Way {
        way: Way,
        head: String,
        detail: String,
    },
    /// Which input the window should catch.
    Hold(Hold),
    Full(bool),
    Log(String),
}

pub struct Visit {
    name: String,
    invite: Invite,
    fallback: bool,
    clock: Box<dyn Fn() -> f64 + Send>,
    events: Vec<Event>,
    hands: Hands,
    greeting: Option<Greeting>,
    link: Option<Link>,
    peer: Option<String>,
    resume_key: Option<[u8; 32]>,
    way: Way,
    control: String,
    whole: bool,
    line: String,
    scene: &'static str,
    away: bool,
    free: bool,
    front: bool,
    pictured: bool,
    hidden: bool,
    full: bool,
    late: bool,
    ping: u32,
    tries: u32,
    ticks: u32,
    stats: HashMap<String, String>,
    /// How many pictures a second this screen shows, if known. A host that sends without a limit goes by it.
    screen: Option<u32>,
    ticked: f64,
    since: f64,
    heard: f64,
    greeted: f64,
    lost_at: f64,
    told: f64,
    hide_at: Option<f64>,
    moved_at: Option<f64>,
}

fn sketch_fits(most: &str, average: &str, cells: &str) -> bool {
    let number = |t: &str| t.parse::<u8>().is_ok();
    number(most) && number(average) && cells.len() == 144 && cells.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Visit {
    /// `fallback` goes through VDO.Ninja's other server, for networks that block the usual one.
    pub fn new(name: &str, invite: Invite, fallback: bool) -> Self {
        let born = Instant::now();
        Self::with_clock(name, invite, fallback, move || born.elapsed().as_secs_f64() * 1000.0)
    }

    /// `clock` gives milliseconds and never goes back.
    pub fn with_clock(name: &str, invite: Invite, fallback: bool, clock: impl Fn() -> f64 + Send + 'static) -> Self {
        Self {
            name: codec::clean(name, 24),
            invite,
            fallback,
            clock: Box::new(clock),
            events: Vec::new(),
            hands: Hands::default(),
            greeting: None,
            link: None,
            peer: None,
            resume_key: None,
            way: Way::Looking,
            control: String::new(),
            whole: false,
            line: String::new(),
            scene: "",
            away: false,
            free: false,
            front: false,
            pictured: false,
            hidden: false,
            full: false,
            late: false,
            ping: 0,
            tries: 0,
            ticks: 0,
            stats: HashMap::new(),
            screen: None,
            ticked: 0.0,
            since: 0.0,
            heard: 0.0,
            greeted: 0.0,
            lost_at: 0.0,
            told: 0.0,
            hide_at: None,
            moved_at: None,
        }
    }

    /// What happened since the last call. Collect it after every call to anything else here.
    pub fn events(&mut self) -> Vec<Event> {
        mem::take(&mut self.events)
    }

    pub fn way(&self) -> Way {
        self.way
    }

    fn now(&self) -> f64 {
        (self.clock)()
    }

    fn page(&mut self, text: impl Into<String>) {
        self.events.push(Event::Page(text.into()));
    }

    fn log(&mut self, text: impl Into<String>) {
        self.events.push(Event::Log(text.into()));
    }

    fn go(&mut self, way: Way, head: &str, detail: &str) {
        self.way = way;
        self.since = self.now();
        self.events.push(Event::Way { way, head: head.into(), detail: detail.into() });
    }

    /// Call this once the page is ready.
    pub fn open(&mut self) {
        self.go(Way::Looking, "Looking for your friend\u{2019}s PC", "This takes a few seconds.");
        self.seek();
    }

    fn seek(&mut self) {
        let more = if self.fallback { "\tproxy" } else { "" };
        self.page(format!("visit\t{}\t{}{more}", self.invite.id, self.invite.vdo_password));
    }

    fn post(&mut self, payload: &str) {
        if let Some(peer) = &self.peer {
            self.events.push(Event::Page(format!("send\t{peer}\t{payload}")));
        }
    }

    fn say(&mut self, text: &str) {
        if let Some(sealed) = self.link.as_mut().map(|l| l.seal(text)) {
            self.post(&sealed);
        }
    }

    /// For both logs, so the host's log shows what went wrong here.
    fn mention(&mut self, text: &str) {
        let text = codec::clean(text, 300);
        if self.way == Way::In {
            self.say(&format!("note {}", codec::to64(text.as_bytes())));
        }
        self.log(text);
    }

    fn quickly(&mut self, text: &str) {
        if self.line != "connected" {
            return;
        }
        if let Some(sealed) = self.link.as_mut().map(|l| l.seal_fast(text)) {
            self.page(format!("fast\t{sealed}"));
        }
    }

    /// Text from the page and from the script that catches input.
    pub fn from_page(&mut self, message: &str) {
        if self.way.ended() {
            return;
        }
        let parts: Vec<&str> = message.split('\t').collect();
        let number = |t: &str| t.parse::<i32>().ok();
        let spot = |x: &str, y: &str| Some((number(x)?, number(y)?)).filter(|(x, y)| (0..=65535).contains(x) && (0..=65535).contains(y));
        match parts[..] {
            ["peer", uuid, "1"] => {
                if self.peer.as_deref() != Some(uuid) {
                    self.unlink();
                    self.peer = Some(uuid.to_owned());
                }
                self.greet();
            }
            ["peer", uuid, _] if self.peer.as_deref() == Some(uuid) => {
                self.peer = None;
                self.lose("the introduction ended");
            }
            ["data", uuid, payload] if self.peer.as_deref() == Some(uuid) => self.hear(payload),
            ["signal", ..] => self.say(&format!("sig {}", &message["signal\t".len()..])),
            ["fast", payload] => self.hear_fast(payload),
            // Only says that the fast channel is there.
            ["line", "open"] => {}
            ["line", state] => {
                self.line = state.to_owned();
                self.mention(&format!("line: {state}"));
                self.bar();
            }
            ["shown", w, h] => {
                self.mention(&format!("picture: {w}x{h}"));
                self.pictured = true;
                self.told = 0.0;
                self.update();
            }
            ["stats", ..] => {
                let lost = self.count("lost");
                self.stats = parts[1..].iter().filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
                self.numbers(lost);
                if self.now() - self.told >= 4500.0 {
                    self.told = self.now();
                    self.say(&format!("far {}", codec::to64(&message.as_bytes()["stats\t".len()..])));
                }
                if matches!(self.scene, "free" | "aside" | "away") {
                    self.bar();
                }
            }
            // Whether the picture is really on this screen can't be checked here.
            ["seen", most, average, cells] if sketch_fits(most, average, cells) => {
                self.say(&format!("seen {most} {average} {cells} covered"));
            }
            ["screen", rate] => {
                self.screen = rate.parse().ok().filter(|r| (30..=1000).contains(r));
                self.log(format!("screen: {} pictures a second", self.screen.unwrap_or(0)));
            }
            ["do", what] => self.act(what),
            ["note", ..] => self.mention(&format!("page: {}", &message["note\t".len()..])),
            ["front", on] => {
                self.front = on == "1";
                if self.front {
                    self.free = false;
                }
                self.update();
            }
            ["moved"] => self.moved(),
            ["key", code, down] => {
                if self.hands.key(code, down == "1") {
                    self.free = !self.free;
                    self.update();
                }
            }
            ["slide", dx, dy] => {
                if let (Some(dx), Some(dy)) = (number(dx), number(dy)) {
                    self.hands.slide(dx, dy);
                }
            }
            ["point", x, y] => self.hands.point(spot(x, y)),
            ["button", which, down, x, y] => {
                if let Ok(which) = which.parse() {
                    self.hands.button(which, down == "1", spot(x, y));
                }
            }
            ["wheel", dx, dy] => {
                if let (Some(dx), Some(dy)) = (number(dx), number(dy)) {
                    self.hands.wheel(dx, dy);
                }
            }
            ["pad", control, down] => self.hands.pad(control, down == "1"),
            _ => {}
        }
    }

    fn unlink(&mut self) {
        self.link = None;
        self.greeting = None;
        self.line.clear();
    }

    fn greet(&mut self) {
        if self.link.is_some() || self.peer.is_none() {
            return;
        }
        self.greeted = self.now();
        let greeting = self.greeting.get_or_insert_with(|| Greeting::new(&self.invite, &self.name, self.resume_key.as_ref()));
        let line = greeting.line.clone();
        self.post(&line);
    }

    fn hear(&mut self, payload: &str) {
        if link::greets(payload) {
            let Some(greeting) = self.greeting.as_ref().filter(|_| self.link.is_none()) else { return };
            let Some(link) = Link::meet(&self.invite, greeting, payload) else { return };
            self.resume_key = Some(link.resume_key);
            self.link = Some(link);
            self.heard = self.now();
            self.say("ready");
            return;
        }
        let Some(link) = &mut self.link else { return };
        let text = link.open(payload);
        if link.torn() || text.as_deref() == Some("again") {
            self.lose("a message went missing");
            return;
        }
        let Some(text) = text else { return };
        self.heard = self.now();
        if let Some(signal) = text.strip_prefix("sig ") {
            self.page(format!("signal\t{}", signal.replace('\t', " ")));
            return;
        }
        let parts: Vec<&str> = text.split(' ').collect();
        match parts[..] {
            ["wait"] => self.go(Way::Asking, "Waiting for your friend to let you in", "They see your name and have to allow it."),
            ["in"] => {
                self.go(Way::In, "You\u{2019}re in your friend\u{2019}s game", "Ctrl+Shift+F9 releases your mouse and keyboard.");
                if !self.full {
                    self.full = true;
                    self.events.push(Event::Full(true));
                }
                // Version 2.3 looks for the number before "Hz".
                let screen = self.screen.map_or(String::new(), |r| format!(", screen {r} Hz"));
                let about = format!("Cat Link {}, {}{screen}", crate::VERSION, std::env::consts::OS);
                self.say(&format!("about {}", codec::to64(about.as_bytes())));
                self.update();
            }
            ["control", allowed, ref rest @ ..] => {
                self.control = if allowed == "-" { String::new() } else { allowed.to_owned() };
                self.whole = rest == ["whole"];
                self.free = false;
                self.update();
            }
            ["away", away] => {
                self.away = away == "1";
                self.update();
            }
            ["look"] => self.page("look"),
            ["no"] => self.end(Way::Done, "Request denied", "Ask your friend, then join again."),
            ["bye"] => self.end(Way::Gone, "Your friend stopped sharing", "Paste the new invite when they share again."),
            _ => {}
        }
    }

    fn hear_fast(&mut self, payload: &str) {
        let Some(text) = self.link.as_mut().and_then(|l| l.open_fast(payload)) else { return };
        self.heard = self.now();
        let parts: Vec<&str> = text.split(' ').collect();
        match parts[..] {
            ["o", then] => {
                if let Ok(then) = then.parse::<u64>() {
                    let took = (self.now() - then as f64).clamp(0.0, 60_000.0) as u32;
                    self.ping = if self.ping == 0 { took } else { (self.ping * 3 + took) / 4 };
                }
            }
            ["a", last, hidden, _, _] => {
                if let Ok(last) = last.parse() {
                    self.hands.received(last);
                }
                if self.hidden != (hidden == "1") {
                    self.hidden = !self.hidden;
                    self.steer();
                }
            }
            _ => {}
        }
    }

    fn allowed(&self) -> bool {
        self.way == Way::In && !self.control.is_empty() && !self.away && self.pictured
    }

    fn steer(&mut self) {
        let has = |c| self.control.contains(c);
        let inputs = Inputs { keyboard: has('k'), mouse: has('m'), controller: has('c') };
        let on = self.allowed() && self.front && !self.free;
        let hold = Hold { on, relative: on && self.hidden && inputs.mouse, whole: self.whole };
        let changed = hold != self.hands.hold();
        self.hands.set(hold, inputs);
        if changed {
            self.events.push(Event::Hold(hold));
        }
    }

    fn update(&mut self) {
        self.steer();
        self.bar();
    }

    fn moved(&mut self) {
        if self.scene != "watching" {
            return;
        }
        let now = self.now();
        if self.moved_at.replace(now).is_some() {
            self.hide_at = Some(now + NOTE_MS);
        } else {
            self.bar();
        }
    }

    /// The words at the bottom of the picture.
    fn bar(&mut self) {
        let scene = match self.way {
            Way::Lost => "lost",
            Way::In if !self.pictured => "getting",
            Way::In if self.line == "disconnected" || self.line == "failed" => "shaky",
            Way::In if self.away => "away",
            Way::In if self.control.is_empty() => "watching",
            Way::In if self.free => "free",
            Way::In if !self.front => "aside",
            Way::In => "playing",
            _ => return,
        };
        let passing = matches!(scene, "watching" | "playing");
        if scene != self.scene {
            self.scene = scene;
            self.moved_at = None;
        } else if passing && self.moved_at.is_none() {
            return;
        }
        self.hide_at = passing.then(|| self.now() + NOTE_MS);
        let size = if self.full { "size:Show in a window" } else { "size:Fill the screen" };
        let (keep, plain) = (format!("keep:Keep playing|{size}|leave:Leave"), format!("{size}|leave:Leave"));
        let moved = self.moved_at.is_some();
        let (head, detail, facts, actions) = match scene {
            "lost" => ("Connection lost", "Reconnecting.", false, "leave:Leave"),
            "getting" => ("Loading the picture", "This takes a moment.", false, ""),
            "shaky" => ("Unstable connection", "Waiting for it to recover.", false, "leave:Leave"),
            "away" => ("Paused", "Your friend is outside the game. The controls come back when they return.", true, &*plain),
            "watching" => ("You\u{2019}re watching", "Your friend is playing right now.", moved, if moved { &*plain } else { "" }),
            "free" => ("Mouse and keyboard released", "The game keeps running on your friend\u{2019}s PC.", true, &*keep),
            "aside" => ("Click the picture to keep playing", "The game keeps running on your friend\u{2019}s PC.", true, &*keep),
            _ => ("You have the controls", "Ctrl+Shift+F9 releases your mouse and keyboard, Ctrl+Shift+F10 shows numbers.", false, ""),
        };
        let stat = |key: &str| self.stats.get(key).map_or("", |s| s.as_str());
        let ping = match (facts, self.ping) {
            (false, _) => String::new(),
            (true, 0) => "\u{2013}".into(),
            (true, ms) => format!("{ms} ms"),
        };
        let lines = stat("size").split_once('x').map_or(String::new(), |(_, h)| format!("{h}p, "));
        let fps = stat("fps").parse::<f64>().unwrap_or(0.0).round();
        let route = if stat("way") == "relay" { "Relayed" } else { "Direct" };
        self.page(format!("show\t{head}\t{detail}\t{ping}\t{lines}{fps} fps\t{route}\t{actions}"));
    }

    fn count(&self, key: &str) -> f64 {
        self.stats.get(key).and_then(|v| v.parse().ok()).unwrap_or(0.0)
    }

    /// Once a second, for the log and for the overlay. `lost` is how many packets were missing before.
    fn numbers(&mut self, lost: f64) {
        let part = |k: &str| self.stats.get(k).map_or("?", |v| v.as_str());
        let lost = (self.count("lost") - lost).max(0.0);
        let (inside, cost) = (self.count("inside"), self.count("cost"));
        let (coming, screen) = ((inside - cost).max(0.0), (self.count("screen") - cost).max(0.0));
        let text = format!(
            "video: {} {} fps, longest pause {} ms, dropped {}, frozen {}, {} kb/s, ping {}, arriving {coming:.1} ms, decoding {cost} ms, \
             to the screen {screen:.1} ms, lost {lost}, {} {}, {}",
            part("size"),
            part("fps"),
            part("pause"),
            part("dropped"),
            part("freezes"),
            part("kbps"),
            self.ping,
            part("codec"),
            part("coder"),
            part("way"),
        );
        let rows = [
            ("Frame rate", format!("{} fps", part("fps"))),
            ("Longest pause", format!("{} ms", part("pause"))),
            ("Ping", if self.ping == 0 { "\u{2013}".into() } else { format!("{} ms", self.ping) }),
            ("Arriving", format!("{coming:.1} ms")),
            ("Decoding", format!("{cost:.1} ms")),
            ("To the screen", format!("{screen:.1} ms")),
            ("Bitrate", format!("{:.1} Mbit/s", self.count("kbps") / 1000.0)),
            ("Lost packets", format!("{lost}")),
            ("Picture", format!("{} {}", part("size"), part("codec"))),
            ("Connection", if part("way") == "relay" { "Relayed" } else { "Direct" }.into()),
        ];
        let rows: String = rows.iter().map(|(name, value)| format!("\t{name}\t{value}")).collect();
        self.log(text);
        self.page(format!("numbers{rows}"));
    }

    fn act(&mut self, what: &str) {
        match what {
            "leave" => self.leave(),
            "size" => {
                self.full = !self.full;
                self.events.push(Event::Full(self.full));
                self.bar();
            }
            _ if self.allowed() => {
                self.free = false;
                self.front = true;
                self.update();
            }
            _ => {}
        }
    }

    /// Does whatever is due and says in how many milliseconds to call it again.
    pub fn tick(&mut self) -> f64 {
        if self.way.ended() {
            return TICK_MS;
        }
        let now = self.now();
        if now - self.ticked >= TICK_MS {
            self.ticked = now;
            self.beat(now);
        }
        let (text, next) = self.hands.flush(now);
        if let Some(text) = text {
            self.quickly(&text);
        }
        next.min((self.ticked + TICK_MS - now).max(1.0))
    }

    fn beat(&mut self, now: f64) {
        self.ticks += 1;
        if self.hide_at.is_some_and(|at| now > at) {
            self.hide_at = None;
            self.moved_at = None;
            self.page("hide");
        }
        if self.link.is_none() && now - self.greeted > 1000.0 {
            self.greet();
        }
        if self.way == Way::Looking && now - self.since > LATE_MS && !self.late {
            self.late = true;
            self.log("visit: nobody answers");
            let (head, detail) = ("No answer yet", "Check that your friend is sharing and that this is their latest invite.");
            self.events.push(Event::Way { way: Way::Looking, head: head.into(), detail: detail.into() });
        }
        if self.link.is_some() && now - self.heard > SILENT_MS {
            self.lose("nothing heard");
        }
        if self.way == Way::Lost {
            if now - self.lost_at > GIVE_UP_MS {
                self.end(Way::Over, "Couldn\u{2019}t reconnect", "Your friend\u{2019}s PC stopped answering.");
                return;
            }
            if self.link.is_none() && now - self.lost_at > AGAIN_MS * f64::from(self.tries + 1) {
                self.tries += 1;
                self.page("stop");
                self.unlink();
                self.peer = None;
                self.seek();
            }
        }
        if self.ticks.is_multiple_of(5) {
            self.quickly(&format!("t {} {}", now as u64, self.ping));
        }
        if self.ticks.is_multiple_of(20) {
            if self.line != "connected" {
                self.say("hb");
            }
            if self.way == Way::In {
                self.page("stats");
            }
        }
    }

    fn lose(&mut self, why: &str) {
        self.unlink();
        if !matches!(self.way, Way::In | Way::Asking) {
            return;
        }
        self.log(format!("visit: lost, {why}"));
        self.lost_at = self.now();
        self.tries = 0;
        self.pictured = false;
        self.go(Way::Lost, "Connection lost", "Reconnecting.");
        self.update();
        self.greet();
    }

    pub fn leave(&mut self) {
        if self.way.ended() {
            return;
        }
        self.say("bye");
        if let Some(quit) = self.link.as_ref().map(|l| l.quit()) {
            self.post(&quit);
        }
        self.end(Way::Done, "", "");
    }

    /// The caller closes the browser, but a moment later, so the last words still go out.
    fn end(&mut self, way: Way, head: &str, detail: &str) {
        self.unlink();
        self.go(way, head, detail);
        self.steer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Event as Out, Pilot, Pointer, Quality, Session, Stage};
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    };

    #[derive(Default)]
    struct Fake {
        did: Vec<String>,
        hidden: bool,
    }

    impl Pilot for Fake {
        fn key(&mut self, code: &str, down: bool) {
            self.did.push(format!("key {code} {down}"));
        }
        fn button(&mut self, which: u8, down: bool) {
            self.did.push(format!("button {which} {down}"));
        }
        fn wheel(&mut self, dx: i32, dy: i32) {
            self.did.push(format!("wheel {dx} {dy}"));
        }
        fn pad(&mut self, control: &str, down: bool) {
            self.did.push(format!("pad {control} {down}"));
        }
        fn steer(&mut self, dx: i32, dy: i32, x: i32, y: i32) {
            if (dx, dy) != (0, 0) {
                self.did.push(format!("slide {dx} {dy}"));
            } else if x >= 0 && self.did.last() != Some(&format!("at {x} {y}")) {
                self.did.push(format!("at {x} {y}"));
            }
        }
        fn pointer(&mut self) -> Pointer {
            Pointer { hidden: self.hidden, at: None }
        }
        fn release_all(&mut self) {
            self.did.push("release".into());
        }
    }

    /// Both sides on one table, with the pages' part played by `run`.
    struct Table {
        time: Arc<AtomicU64>,
        host: Session<Fake>,
        friend: Visit,
        cut: bool,
        uuid: u32,
        shows: Vec<String>,
        ways: Vec<Way>,
        holds: Vec<Hold>,
    }

    impl Table {
        fn new() -> Self {
            let time = Arc::new(AtomicU64::new(1_000_000));
            let (a, b) = (time.clone(), time.clone());
            let invite = Invite::new("abcdefghjkmn", "ABCDEFGHJKMNPQRSTUVWXYZ2");
            let mut host = Session::with_clock(Fake::default(), move || a.load(Relaxed));
            host.start(invite.clone(), false, Quality { kbps: 1, width: 1920, height: 1080, fps: 60 });
            host.from_page("room");
            host.from_page("live");
            let mut friend = Visit::with_clock("Zoë", invite, false, move || b.load(Relaxed) as f64);
            friend.open();
            friend.from_page("front\t1");
            Self { time, host, friend, cut: false, uuid: 0, shows: vec![], ways: vec![], holds: vec![] }
        }

        fn run(&mut self, ms: u64) {
            for _ in 0..ms {
                self.time.fetch_add(1, Relaxed);
                self.friend.tick();
                if self.time.load(Relaxed).is_multiple_of(40) {
                    self.host.tick();
                    self.host.look();
                }
                self.deliver();
            }
        }

        fn deliver(&mut self) {
            loop {
                let (from_host, from_friend) = (self.host.events(), self.friend.events());
                if from_host.is_empty() && from_friend.is_empty() {
                    return;
                }
                for event in from_host {
                    let Out::Page(text) = event else { continue };
                    let parts: Vec<&str> = text.split('\t').collect();
                    match parts[..] {
                        _ if self.cut => {}
                        ["send", uuid, payload] if uuid == format!("f{}", self.uuid) => {
                            self.friend.from_page(&format!("data\thost\t{payload}"))
                        }
                        ["fast", _] => self.friend.from_page(&text),
                        ["line", _] => {
                            self.host.from_page("line\tconnected");
                            self.friend.from_page("line\tconnected");
                            self.friend.from_page("shown\t1920\t1080");
                        }
                        _ => {}
                    }
                }
                for event in from_friend {
                    match event {
                        Event::Page(text) => {
                            let parts: Vec<&str> = text.split('\t').collect();
                            match parts[..] {
                                ["show", head, ..] => self.shows.push(head.to_owned()),
                                _ if self.cut => {}
                                ["visit", ..] => {
                                    self.uuid += 1;
                                    self.friend.from_page("peer\thost\t1");
                                }
                                ["send", "host", payload] => self.host.from_page(&format!("data\tf{}\t{payload}", self.uuid)),
                                ["fast", _] => self.host.from_page(&text),
                                _ => {}
                            }
                        }
                        Event::Way { way, .. } => self.ways.push(way),
                        Event::Hold(hold) => self.holds.push(hold),
                        _ => {}
                    }
                }
            }
        }

        fn playing() -> Self {
            let mut t = Self::new();
            t.run(100);
            assert_eq!((t.host.stage(), t.friend.way()), (Stage::Asking, Way::Asking));
            t.host.admit(true);
            t.run(100);
            assert_eq!(t.friend.way(), Way::In);
            t.did();
            t
        }

        fn did(&mut self) -> Vec<String> {
            mem::take(&mut self.host.pilot.did)
        }
    }

    #[test]
    fn the_host_hears_how_fast_the_screen_is() {
        let mut t = Table::new();
        t.friend.from_page("screen\t165");
        t.friend.from_page("screen\tfast");
        assert_eq!(t.friend.screen, None);
        t.friend.from_page("screen\t165");
        assert_eq!(t.friend.screen, Some(165));
    }

    #[test]
    fn numbers_for_the_log_and_the_overlay() {
        let mut t = Table::playing();
        t.friend.from_page("stats\tlost=10\tfps=60");
        t.friend.events();
        t.friend.from_page(
            "stats\tsize=1920x1080\tfps=60\tkbps=24800\tinside=17.5\tcost=3.5\tscreen=12.5\tpause=21\tlost=12\tcodec=AV1\tway=relay",
        );
        let events = t.friend.events();
        let page = events.iter().find_map(|e| if let Event::Page(p) = e { p.strip_prefix("numbers\t") } else { None }).unwrap();
        for row in ["Arriving\t14.0 ms", "To the screen\t9.0 ms", "Bitrate\t24.8 Mbit/s", "Lost packets\t2\t", "Connection\tRelayed"] {
            assert!(page.contains(row), "{row} in {page}");
        }
        assert!(events.iter().any(|e| matches!(e, Event::Log(t) if t.starts_with("video: 1920x1080 60 fps, longest pause 21 ms"))));
    }

    #[test]
    fn joining_and_playing() {
        let mut t = Table::playing();
        assert_eq!(t.holds, [Hold { on: true, relative: false, whole: false }]);
        for text in ["key\tKeyW\t1", "point\t100\t200", "button\t0\t1\t100\t200", "button\t0\t0\t100\t200", "wheel\t0\t120", "pad\tA\t1"] {
            t.friend.from_page(text);
        }
        t.run(20);
        assert_eq!(
            t.did(),
            ["at 100 200", "key KeyW true", "at 100 200", "button 0 true", "button 0 false", "wheel 0 120", "pad A true", "at 100 200"]
        );
        assert_eq!(t.shows.last().unwrap(), "You have the controls");
        t.run(1000);
        assert!(t.did().is_empty());
    }

    #[test]
    fn a_hidden_pointer_switches_to_movement() {
        let mut t = Table::playing();
        // Movement counts from the first message on.
        t.friend.from_page("point\t1\t1");
        t.host.pilot.hidden = true;
        t.run(100);
        t.did();
        assert!(t.holds.last().unwrap().relative);
        t.friend.from_page("slide\t5\t-3");
        t.friend.from_page("point\t9\t9");
        t.run(20);
        assert_eq!(t.did(), ["slide 5 -3"]);
        t.host.pilot.hidden = false;
        t.run(100);
        assert!(!t.holds.last().unwrap().relative);
    }

    #[test]
    fn keys_are_let_go_when_the_window_loses_focus_or_is_freed() {
        for how in ["front\t0", "shortcut"] {
            let mut t = Table::playing();
            t.friend.from_page("key\tKeyW\t1");
            t.run(20);
            if how == "shortcut" {
                for code in ["ControlLeft", "ShiftLeft", "F9"] {
                    t.friend.from_page(&format!("key\t{code}\t1"));
                }
            } else {
                t.friend.from_page(how);
            }
            t.run(20);
            assert_eq!(t.did().last().unwrap(), "release", "{how}");
            assert!(!t.holds.last().unwrap().on);
            t.friend.from_page("key\tKeyA\t1");
            t.run(20);
            assert!(t.did().is_empty());
            t.friend.from_page("do\tkeep");
            t.friend.from_page("key\tKeyA\t1");
            t.run(20);
            assert_eq!(t.did(), ["key KeyA true"]);
        }
    }

    #[test]
    fn a_watcher_holds_nothing() {
        let mut t = Table::playing();
        t.host.set_playing(false);
        t.run(50);
        assert!(!t.holds.last().unwrap().on);
        assert_eq!(t.shows.last().unwrap(), "You\u{2019}re watching");
        t.host.set_playing(true);
        t.host.set_away(true);
        t.run(50);
        assert!(!t.holds.last().unwrap().on);
        assert_eq!(t.shows.last().unwrap(), "Paused");
    }

    #[test]
    fn a_lost_connection_comes_back_by_itself() {
        let mut t = Table::playing();
        t.cut = true;
        t.run(16_000);
        assert_eq!((t.friend.way(), t.host.stage()), (Way::Lost, Stage::Waiting));
        assert!(!t.holds.last().unwrap().on);
        t.cut = false;
        t.run(12_000);
        assert_eq!((t.friend.way(), t.host.stage(), t.host.playing()), (Way::In, Stage::Together, true));
        assert!(t.holds.last().unwrap().on);
    }

    #[test]
    fn it_gives_up_in_the_end() {
        let mut t = Table::playing();
        t.cut = true;
        t.run(100_000);
        assert_eq!(t.friend.way(), Way::Over);
    }

    #[test]
    fn no_goodbye_and_leaving() {
        let mut t = Table::new();
        t.run(100);
        t.host.decline();
        t.run(10);
        assert_eq!(t.friend.way(), Way::Done);
        let mut t = Table::playing();
        t.host.stop();
        t.run(10);
        assert_eq!(t.friend.way(), Way::Gone);
        let mut t = Table::playing();
        t.friend.from_page("do\tleave");
        t.run(10);
        assert_eq!((t.friend.way(), t.host.stage()), (Way::Done, Stage::Waiting));
    }

    #[test]
    fn the_fallback_server_is_asked_for() {
        let mut v = Visit::new("Zoë", Invite::new("abcdefghjkmn", "ABCDEFGHJKMNPQRSTUVWXYZ2"), true);
        v.open();
        assert!(v.events().iter().any(|e| matches!(e, Event::Page(p) if p.starts_with("visit\t") && p.ends_with("\tproxy"))));
    }
}
