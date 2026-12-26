//! Shares a program on Windows, for now with a text menu.

use catlink_chromium::{self as chromium, Browser, Feed, Options, needs_fallback};
use catlink_core::{
    codec,
    invite::Invite,
    session::{Event, Quality, Session, Stage},
    settings,
};
use catlink_windows::{
    capture::{self, Capture, Report, What},
    native::{self, Window},
    pilot::Pilot,
    sound::Sound,
    targets::{self, Target, Verdict},
};
use std::{
    env,
    fs::File,
    io::{self, Write},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const LOG: &str = "cat-link-log.txt";

/// Everything except what the browser says.
#[derive(Clone)]
enum Said {
    Line(String),
    Hotkey,
    Picture(Arc<Report>),
    Sound(String),
    SoundLog(String),
}

/// Writes what happens to a file that can be sent along when something's wrong. Never the invite.
#[derive(Clone)]
struct Log(Arc<Mutex<Option<File>>>, Instant);

impl Log {
    fn open() -> Self {
        Self(Arc::new(Mutex::new(File::create(LOG).ok())), Instant::now())
    }

    fn write(&self, text: &str) {
        if let Some(file) = self.0.lock().unwrap().as_mut() {
            let _ = writeln!(file, "{:>8.2}  {}", self.1.elapsed().as_secs_f64(), codec::clean(text, 600));
        }
    }

    /// Also shows it.
    fn say(&self, text: &str) {
        println!("{text}");
        self.write(text);
    }
}

pub fn run() {
    let log = Log::open();
    if let Err(why) = share(&log) {
        log.say(&why);
    }
    println!("\nPress Enter to close.");
    let _ = io::stdin().read_line(&mut String::new());
}

fn choose(lines: &Receiver<Said>) -> Option<Target> {
    loop {
        let all = targets::list();
        println!("\nWhat do you want to share?\n");
        for (n, t) in all.iter().enumerate() {
            let title = if t.title == t.program { String::new() } else { format!("  {}", codec::clean(&t.title, 60)) };
            match t.verdict {
                Verdict::Blocked(why) => println!("   -  {}{title}\n        Blocked. {why}", codec::clean(&t.program, 40)),
                Verdict::Careful(why) => println!("  {:>2}  {}{title}\n        Careful. {why}", n + 1, codec::clean(&t.program, 40)),
                Verdict::Fine => println!("  {:>2}  {}{title}", n + 1, codec::clean(&t.program, 40)),
            }
        }
        println!("\nType its number and press Enter. Only Enter looks again.");
        let Ok(Said::Line(line)) = lines.recv() else { return None };
        let picked = line.trim().parse::<usize>().ok().and_then(|n| all.into_iter().nth(n.checked_sub(1)?));
        match picked {
            Some(t) if !matches!(t.verdict, Verdict::Blocked(_)) => return Some(t),
            _ => {}
        }
    }
}

fn number(at: usize, usual: u32, allowed: &[u32]) -> Result<u32, String> {
    match env::args().nth(at) {
        None => Ok(usual),
        Some(text) => text.parse().ok().filter(|n| allowed.contains(n)).ok_or_else(|| format!("{text} has to be one of {allowed:?}")),
    }
}

fn share(log: &Log) -> Result<(), String> {
    let lines = number(2, 1080, &[720, 1080, 1440, 2160])?;
    let fps = number(3, 60, &[30, 60, 90, 120, 144, 165, 240])?;
    native::see_real_pixels();
    if targets::too_old() {
        return Err("This needs Windows 10 version 1903 or newer.".into());
    }
    let (tell, said) = mpsc::channel();
    let typed: Sender<Said> = tell.clone();
    thread::spawn(move || {
        for line in io::stdin().lines().map_while(Result::ok) {
            if typed.send(Said::Line(line)).is_err() {
                return;
            }
        }
    });
    println!("Cat Link {}, a test version", env!("CARGO_PKG_VERSION"));
    let Some(target) = choose(&said) else { return Ok(()) };
    let fallback = needs_fallback();
    log.write(&format!("share: {}, {lines} lines, {fps} fps, other server {fallback}", target.file));
    let (browser, events) = Browser::open(Options { hidden: true, sends: true, ..Options::default() }).map_err(|e| e.to_string())?;
    native::hotkey(tell.clone(), Said::Hotkey);

    let pilot = Pilot::new(target.window, target.process, target.whole, settings::default_pad());
    let mut session = Session::new(pilot);
    session.set_fallback(fallback);
    let mut host = Host {
        log,
        target,
        lines,
        fps,
        browser,
        tell,
        capture: None,
        sound: None,
        stage: Stage::Idle,
        stats: String::new(),
        sent_light: 0,
    };
    let result = host.go(&mut session, &events, &said);
    session.stop();
    host.pass_on(&mut session);
    // Time for the goodbye to get out.
    thread::sleep(Duration::from_millis(250));
    result
}

struct Host<'a> {
    log: &'a Log,
    target: Target,
    lines: u32,
    fps: u32,
    browser: Browser,
    tell: Sender<Said>,
    capture: Option<Capture>,
    sound: Option<Sound>,
    stage: Stage,
    stats: String,
    sent_light: u8,
}

impl Host<'_> {
    fn go(&mut self, session: &mut Session<Pilot>, events: &Receiver<chromium::Event>, said: &Receiver<Said>) -> Result<(), String> {
        let began = Instant::now();
        let (mut beat, mut second, mut minute) = (began, began, began);
        // Tries to bring the program back to the front for a moment after somebody was let in.
        let mut raising: Option<Instant> = None;
        loop {
            match events.recv_timeout(Duration::from_millis(4)) {
                Ok(chromium::Event::Ready) => {
                    let whole = self.target.whole;
                    let (width, height) = capture::fit(self.target.window.size(whole), self.lines);
                    let kbps = match self.lines {
                        720 => 60_000,
                        1080 => 80_000,
                        1440 => 120_000,
                        _ => 160_000,
                    };
                    let kbps = if self.fps > 60 { kbps * 5 / 4 } else { kbps };
                    session.start(Invite::create(), whole, Quality { kbps, width, height, fps: self.fps });
                }
                Ok(chromium::Event::Said(text)) => self.page_said(session, &text),
                Err(RecvTimeoutError::Timeout) => {}
                Ok(chromium::Event::Closed) | Err(RecvTimeoutError::Disconnected) => return Err("The browser part stopped.".into()),
            }
            while let Ok(what) = said.try_recv() {
                match what {
                    Said::Line(line) => {
                        let line = line.trim().to_lowercase();
                        match (session.stage(), line.as_str()) {
                            (_, "stop") => return Ok(()),
                            (Stage::Asking, "p" | "w") => {
                                session.admit(line == "p");
                                raising = Some(Instant::now());
                            }
                            (Stage::Asking, "n") => session.decline(),
                            (Stage::Together, "p" | "w") => session.set_playing(line == "p"),
                            _ => {}
                        }
                    }
                    Said::Hotkey => match session.stage() {
                        Stage::Asking => {
                            session.admit(true);
                            raising = Some(Instant::now());
                        }
                        Stage::Together => session.set_playing(!session.playing()),
                        _ => {}
                    },
                    Said::Sound(packet) => self.browser.tell(&packet),
                    Said::SoundLog(text) => self.log.write(&text),
                    Said::Picture(report) => self.picture(session, &report)?,
                }
            }
            if !self.target.whole && !self.target.window.exists() {
                return Err("The program closed, so sharing ended.".into());
            }
            if session.stage() == Stage::Starting && began.elapsed() > Duration::from_secs(20) {
                return Err("VDO.Ninja didn’t answer. Check your internet and try again.".into());
            }
            if session.stage() != Stage::Idle {
                let was = session.away();
                session.set_away(!session.pilot.ready());
                if session.away() != was && self.stage == Stage::Together {
                    let front = if session.away() { "Paused: the program isn’t in front" } else { "The program is in front again" };
                    self.log.say(&format!("{front} ({})", Window::foreground().class()));
                }
            }
            match raising {
                Some(since) if session.pilot.ready() || self.target.whole || since.elapsed() > Duration::from_millis(1200) => {
                    raising = None
                }
                Some(_) => self.target.window.raise(),
                None => {}
            }
            if beat.elapsed() >= Duration::from_millis(40) {
                beat = Instant::now();
                session.tick();
                if session.stage() == Stage::Together {
                    session.look();
                }
            }
            if session.stage() == Stage::Together && second.elapsed() >= Duration::from_secs(1) {
                second = Instant::now();
                self.browser.tell("stats");
                if minute.elapsed() >= Duration::from_secs(10) {
                    minute = Instant::now();
                    self.log.write(&format!("video: {}, ping {}", self.stats, session.ping()));
                    session.ask("look");
                }
            }
            self.pass_on(session);
            self.follow(session)?;
        }
    }

    /// Carries out what the session wants.
    fn pass_on(&mut self, session: &mut Session<Pilot>) {
        loop {
            let events = session.events();
            if events.is_empty() {
                return;
            }
            for event in events {
                match event {
                    Event::Page(text) => {
                        self.browser.tell(&text);
                        if text.starts_with("share\t") {
                            self.film();
                        }
                    }
                    Event::Asked(name) => {
                        println!("\n{name} wants to come in. Type p to let them play, w to let them watch or n for no, then press Enter.");
                        self.log.write("somebody asks to come in");
                    }
                    Event::Reported(parts) => self.reported(&parts),
                    Event::Log(text) => self.log.write(&text),
                    Event::Changed => {}
                }
            }
        }
    }

    fn film(&mut self) {
        let Some(feed): Option<Feed> = self.browser.feed() else { return };
        let what = What { window: self.target.window, whole: self.target.whole, lines: self.lines, fps: self.fps };
        let tell = self.tell.clone();
        self.capture = Some(Capture::start(
            what,
            move |w, h, time, picture| feed.frame(w, h, time, picture),
            move |report| drop(tell.send(Said::Picture(Arc::new(report)))),
        ));
    }

    /// Starts and stops things as the session goes on.
    fn follow(&mut self, session: &Session<Pilot>) -> Result<(), String> {
        let now = session.stage();
        if now == self.stage {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.stage, now);
        self.log.write(&format!("stage: {now:?}"));
        let together = now == Stage::Together;
        if let Some(capture) = &self.capture {
            capture.send(together);
        }
        if !together {
            self.sound = None;
        } else if self.sound.is_none() {
            let (packets, notes) = (self.tell.clone(), self.tell.clone());
            self.sound = Some(Sound::start(
                self.target.process,
                self.target.whole,
                move |packet| drop(packets.send(Said::Sound(format!("sound\t{}", chromium::base64(packet))))),
                move |text| drop(notes.send(Said::SoundLog(text))),
            ));
        }
        match now {
            Stage::Idle => return Err(session.problem().unwrap_or("Sharing ended.").to_owned()),
            Stage::Waiting if was == Stage::Together => println!("\nYour friend left. The invite still works."),
            Stage::Waiting if was == Stage::Starting => {
                if let Some(invite) = session.invite() {
                    println!("\nSend this to your friend, and only to them:\n\nStream ID: {}\nPassword: {}\n", invite.id, invite.spaced());
                    println!("Type stop and press Enter to end sharing.");
                }
            }
            Stage::Together => {
                println!("\n{} is in. Go to your game now: keys only reach it while it’s in front.", session.friend_name());
                println!("Ctrl+Shift+F9 stops them from playing, or lets them play again.");
                self.log.write(&format!("friend: Cat Link {}", codec::clean(session.friend_version(), 20)));
            }
            _ => {}
        }
        Ok(())
    }

    fn picture(&mut self, session: &mut Session<Pilot>, report: &Report) -> Result<(), String> {
        match report {
            Report::Size(w, h) => session.set_size(*w, *h),
            Report::Dark(true) => self.log.say("Windows only gives a black picture. Try the game in a window or borderless."),
            Report::Dark(false) => self.log.say("The picture is back."),
            Report::Rate { new, sent, busy, average } => {
                self.sent_light = *average;
                if *busy > 0 || *new == 0 {
                    self.log.write(&format!("capture: {new} new, {sent} sent on, {busy} too many"));
                }
            }
            Report::Failed(why) => return Err(format!("The picture stopped. {why}")),
            Report::Log(text) => self.log.write(text),
        }
        Ok(())
    }

    fn page_said(&mut self, session: &mut Session<Pilot>, text: &str) {
        match text.split_once('\t') {
            Some(("note", note)) => self.log.write(&format!("page: {note}")),
            Some(("stats", all)) => self.stats = all.replace('\t', ", "),
            _ => session.from_page(text),
        }
    }

    fn reported(&self, parts: &[String]) {
        match parts {
            [kind, words] if kind == "about" || kind == "note" => self.log.write(&format!("friend: {}", codec::words(words, 300))),
            [kind, most, average, ..] if kind == "seen" => {
                let sent = (i32::from(self.sent_light) - 16).max(0) * 255 / 219;
                self.log.write(&format!("friend sees: brightest {most}, average {average}, sent {sent}"));
            }
            _ => {}
        }
    }
}
