//! A host with a drawn picture instead of a game, to try out playing without a second PC.
//! It shows what arrives and never presses anything here.

use catlink_chromium::{self as chromium, Browser, Error, Options};
use catlink_core::{
    invite::Invite,
    session::{Event, Pilot, Pointer, Quality, Session, Stage},
};
use serde_json::json;
use std::{
    collections::BTreeSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::RecvTimeoutError,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;

#[derive(Default)]
struct Board {
    held: BTreeSet<String>,
    seen: Arc<Mutex<Vec<String>>>,
    at: (i32, i32),
    slid: (i64, i64),
    wheel: (i64, i64),
    clicks: u32,
    captured: bool,
    busy: bool,
    changed: bool,
}

impl Board {
    fn note(&mut self, what: String) {
        self.seen.lock().unwrap().push(what);
        self.changed = true;
    }

    fn set(&mut self, name: String, down: bool) {
        self.note(format!("{name} {}", if down { "down" } else { "up" }));
        if down {
            self.held.insert(name);
        } else {
            self.held.remove(&name);
        }
    }

    fn script(&self) -> String {
        let state = json!({
            "held": self.held, "x": self.at.0, "y": self.at.1, "sx": self.slid.0, "sy": self.slid.1,
            "wx": self.wheel.0, "wy": self.wheel.1, "clicks": self.clicks, "captured": self.captured, "busy": self.busy,
        });
        format!("catlinkPractice({state})")
    }
}

impl Pilot for Board {
    fn key(&mut self, code: &str, down: bool) {
        // Repeats come in as more presses.
        if down && code == "KeyM" && !self.held.contains(code) {
            self.captured = !self.captured;
        }
        if down && code == "KeyN" && !self.held.contains(code) {
            self.busy = !self.busy;
        }
        self.set(code.to_owned(), down);
    }
    fn button(&mut self, which: u8, down: bool) {
        self.clicks += u32::from(down);
        self.set(format!("Mouse{which}"), down);
    }
    fn wheel(&mut self, dx: i32, dy: i32) {
        self.wheel = (self.wheel.0 + i64::from(dx), self.wheel.1 + i64::from(dy));
        self.note(format!("wheel {dx} {dy}"));
    }
    fn pad(&mut self, control: &str, down: bool) {
        self.set(format!("Pad {control}"), down);
    }
    fn steer(&mut self, dx: i32, dy: i32, x: i32, y: i32) {
        if x >= 0 && !self.captured {
            if self.at != (x, y) {
                self.at = (x, y);
                self.note(format!("at {x} {y}"));
            }
        } else if (dx, dy) != (0, 0) {
            self.slid = (self.slid.0 + i64::from(dx), self.slid.1 + i64::from(dy));
            self.note(format!("slide {dx} {dy}"));
        }
    }
    fn pointer(&mut self) -> Pointer {
        Pointer { hidden: self.captured, at: (!self.captured).then_some(self.at) }
    }
    fn release_all(&mut self) {
        if !self.held.is_empty() {
            self.held.clear();
            self.note("let go".into());
        }
    }
}

pub struct Practice {
    /// Everything that arrived, in order.
    pub seen: Arc<Mutex<Vec<String>>>,
    over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Practice {
    pub fn start(invite: Invite, fallback: bool) -> Result<Self, Error> {
        let (browser, events) = Browser::open(Options { hidden: true, sends: true, ..Options::default() })?;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let over = Arc::new(AtomicBool::new(false));
        let (board, stop) = (Board { seen: seen.clone(), ..Board::default() }, over.clone());
        let thread = thread::spawn(move || {
            let mut session = Session::new(board);
            session.set_fallback(fallback);
            let mut beat = Instant::now();
            while !stop.load(Relaxed) {
                match events.recv_timeout(Duration::from_millis(10)) {
                    Ok(chromium::Event::Ready) => {
                        session.start(invite.clone(), false, Quality { kbps: 80_000, width: WIDTH, height: HEIGHT, fps: 60 });
                        browser.run(include_str!("practice.js"));
                    }
                    Ok(chromium::Event::Said(text)) => session.from_page(&text),
                    Err(RecvTimeoutError::Timeout) => {}
                    Ok(chromium::Event::Closed) | Err(RecvTimeoutError::Disconnected) => return,
                }
                if beat.elapsed() > Duration::from_millis(40) {
                    beat = Instant::now();
                    session.tick();
                    session.look();
                }
                for event in session.events() {
                    match event {
                        Event::Page(text) => browser.tell(&text),
                        Event::Asked(_) => session.admit(true),
                        _ => {}
                    }
                }
                // Letting the friend in says things too.
                for event in session.events() {
                    if let Event::Page(text) = event {
                        browser.tell(&text);
                    }
                }
                if session.pilot.changed {
                    session.pilot.changed = false;
                    browser.run(&session.pilot.script());
                }
            }
            if session.stage() != Stage::Idle {
                session.stop();
                for event in session.events() {
                    if let Event::Page(text) = event {
                        browser.tell(&text);
                    }
                }
                thread::sleep(Duration::from_millis(250));
            }
        });
        Ok(Self { seen, over, thread: Some(thread) })
    }
}

impl Drop for Practice {
    fn drop(&mut self) {
        self.over.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
