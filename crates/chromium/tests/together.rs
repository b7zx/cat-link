#![cfg(any(target_os = "linux", windows))]
//! Needs an installed Chromium. The second test also needs the internet: `cargo test -- --ignored`

use catlink_chromium::{Browser, Event, Feed, Options};
use catlink_core::{
    invite::Invite,
    link::{Greeting, Link},
    session::{Event as Out, Pilot, Pointer, Quality, Session, Stage},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::Receiver,
    },
    thread,
    time::{Duration, Instant},
};

const HIDDEN: Options = Options { hidden: true, hands: false, sends: false, screen: None };

fn ready(events: &Receiver<Event>) {
    assert_eq!(events.recv_timeout(Duration::from_secs(20)), Ok(Event::Ready));
}

#[test]
fn the_page_loads_talks_and_closes() {
    let (browser, events) = Browser::open(HIDDEN).unwrap();
    ready(&events);
    browser.tell("look");
    assert_eq!(events.recv_timeout(Duration::from_secs(5)), Ok(Event::Said("seen\t0\t0\t".into())));
    // Nothing but our page and VDO.Ninja may load.
    browser.run("fetch('https://example.com/').catch(() => chrome.webview.postMessage('refused'))");
    assert_eq!(events.recv_timeout(Duration::from_secs(5)), Ok(Event::Said("refused".into())));
    drop(browser);
    assert_eq!(events.recv_timeout(Duration::from_secs(5)), Ok(Event::Closed));
}

/// How fast frames get from here into a `VideoFrame` in the page.
#[test]
fn frames_get_to_the_page_fast_enough() {
    let (browser, events) = Browser::open(Options { sends: true, ..HIDDEN }).unwrap();
    ready(&events);
    browser.run("let n = 0; chrome.webview.addEventListener('frame', f => { const v = new VideoFrame(new Uint8Array(f.data, f.at), { format: 'NV12', codedWidth: f.width, codedHeight: f.height, timestamp: f.time, transfer: [f.data] }); chrome.webview.postMessage([++n, v.codedWidth, v.codedHeight, v.timestamp].join(' ')); v.close(); })");
    let feed = browser.feed().unwrap();
    assert_eq!(events.recv_timeout(Duration::from_secs(5)), Ok(Event::Said("room".into())));
    let picture = vec![90; 1920 * 1080 * 3 / 2];
    let (mut took, count) = (Vec::new(), 120);
    for n in 1..=count {
        let began = Instant::now();
        while !feed.frame(1920, 1080, f64::from(n), &picture) {
            assert!(began.elapsed() < Duration::from_secs(2), "stuck at frame {n}");
            thread::sleep(Duration::from_micros(200));
        }
        loop {
            match events.recv_timeout(Duration::from_secs(2)) {
                Ok(Event::Said(text)) if text.starts_with("note") => {}
                other => break assert_eq!(other, Ok(Event::Said(format!("{n} 1920 1080 {n}")))),
            }
        }
        took.push(began.elapsed());
    }
    took.sort();
    println!("1080p there and back: median {:?}, slowest {:?}", took[took.len() / 2], took.last().unwrap());
    assert!(took[took.len() / 2] < Duration::from_millis(16), "{:?}", took[took.len() / 2]);
}

#[derive(Default)]
struct Keys(Vec<String>);

impl Pilot for Keys {
    fn key(&mut self, code: &str, down: bool) {
        self.0.push(format!("{code} {down}"));
    }
    fn button(&mut self, _: u8, _: bool) {}
    fn wheel(&mut self, _: i32, _: i32) {}
    fn pad(&mut self, _: &str, _: bool) {}
    fn steer(&mut self, _: i32, _: i32, _: i32, _: i32) {}
    fn pointer(&mut self) -> Pointer {
        Pointer { hidden: false, at: None }
    }
    fn release_all(&mut self) {}
}

#[test]
#[ignore = "goes through VDO.Ninja"]
fn a_friend_sees_the_picture_and_presses_a_key() {
    meet("");
}

#[test]
#[ignore = "goes through VDO.Ninja's other server"]
fn it_works_through_the_fallback_server_too() {
    meet("\tproxy");
}

/// A picture that moves until this is dropped.
struct Moving(Arc<AtomicBool>);

impl Moving {
    fn start(feed: Feed) -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let (stop, began) = (over.clone(), Instant::now());
        thread::spawn(move || {
            let size: (usize, usize) = (1280, 720);
            let mut data = vec![128; size.0 * size.1 * 3 / 2];
            for n in 0.. {
                if stop.load(Relaxed) {
                    return;
                }
                for (y, row) in data.chunks_exact_mut(size.0).take(size.1).enumerate() {
                    row.fill(40 + ((y + n * 4) % 180) as u8);
                }
                feed.frame(size.0 as u32, size.1 as u32, began.elapsed().as_micros() as f64, &data);
                thread::sleep(Duration::from_millis(33));
            }
        });
        Self(over)
    }
}

impl Drop for Moving {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

fn meet(more: &str) {
    let began = Instant::now();
    let note = |what: &str| println!("{:>6} ms  {what}", began.elapsed().as_millis());
    let invite = Invite::create();
    let (host, host_events) = Browser::open(Options { sends: true, ..HIDDEN }).unwrap();
    let (friend, friend_events) = Browser::open(HIDDEN).unwrap();
    ready(&host_events);
    ready(&friend_events);
    note("both browsers ready");

    let mut session = Session::new(Keys::default());
    session.start(invite.clone(), false, Quality { kbps: 20_000, width: 1280, height: 720, fps: 30 });
    let mut picture = None;

    let hello = Greeting::new(&invite, "Zoë", None);
    let (mut link, mut peer, mut greeted, mut visiting): (Option<Link>, Option<String>, Option<Instant>, bool) = (None, None, None, false);
    let (mut shown, mut pressed, mut line) = (None, false, String::new());
    while began.elapsed() < Duration::from_secs(25) {
        while let Ok(event) = host_events.try_recv() {
            match event {
                Event::Said(text) => session.from_page(&text),
                other => panic!("host: {other:?}"),
            }
        }
        for out in session.events() {
            match out {
                Out::Page(text) if text.starts_with("share\t") => {
                    host.tell(&format!("{text}{more}"));
                    picture = Some(Moving::start(host.feed().unwrap()));
                }
                Out::Page(text) => host.tell(&text),
                Out::Asked(name) => {
                    note("the host is asked");
                    assert_eq!(name, "Zoë");
                    session.admit(true);
                }
                _ => {}
            }
        }
        session.tick();
        if session.stage() == Stage::Waiting && !visiting {
            note("the host is waiting");
            visiting = true;
            friend.tell(&format!("visit\t{}\t{}{more}", invite.id, invite.vdo_password));
        }
        while let Ok(event) = friend_events.try_recv() {
            let Event::Said(text) = event else { panic!("friend: {event:?}") };
            let parts: Vec<&str> = text.split('\t').collect();
            match parts[..] {
                ["peer", uuid, "1"] => peer = Some(uuid.to_owned()),
                ["data", uuid, payload] => match &mut link {
                    None => {
                        link = Link::meet(&invite, &hello, payload);
                        if let Some(l) = &mut link {
                            friend.tell(&format!("send\t{uuid}\t{}", l.seal("ready")));
                        }
                    }
                    Some(l) => {
                        if let Some(signal) = l.open(payload).as_deref().and_then(|t| t.strip_prefix("sig ")) {
                            friend.tell(&format!("signal\t{signal}"));
                        }
                    }
                },
                ["signal", signal] => {
                    let sealed = link.as_mut().unwrap().seal(&format!("sig {signal}"));
                    friend.tell(&format!("send\t{}\t{sealed}", peer.as_ref().unwrap()));
                }
                // Only says that the fast channel is there.
                ["line", "open"] => {}
                ["line", state] => {
                    note(&format!("line {state}"));
                    line = state.to_owned();
                }
                ["shown", w, h] => {
                    note(&format!("the friend sees {w}x{h}"));
                    shown = Some(Instant::now());
                }
                ["note", what] => note(&format!("friend's page: {what}")),
                _ => {}
            }
        }
        if let (Some(uuid), None) = (&peer, &link)
            && greeted.is_none_or(|t| t.elapsed() > Duration::from_secs(1))
        {
            greeted = Some(Instant::now());
            friend.tell(&format!("send\t{uuid}\t{}", hello.line));
        }
        if shown.is_some() && line == "connected" && !pressed {
            pressed = true;
            let sealed = link.as_mut().unwrap().seal_fast("i 0 0 -1 -1 1 d:KeyW u:KeyW");
            friend.tell(&format!("fast\t{sealed}"));
        }
        if session.pilot.0 == ["KeyW true", "KeyW false"] {
            note("the key arrived");
            assert!(picture.is_some());
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "not finished: stage {:?}, peer {}, link {}, line {line:?}, shown {}",
        session.stage(),
        peer.is_some(),
        link.is_some(),
        shown.is_some()
    );
}
