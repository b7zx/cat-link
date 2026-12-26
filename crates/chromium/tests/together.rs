#![cfg(target_os = "linux")]
//! Needs an installed Chromium. The second test also needs the internet: `cargo test -- --ignored`

use catlink_chromium::{Browser, Event, Options};
use catlink_core::{
    invite::Invite,
    link::{Greeting, Link},
    session::{Event as Out, Pilot, Pointer, Quality, Session, Stage},
};
use std::{
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

const HIDDEN: Options = Options { hidden: true, hands: false };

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

fn meet(more: &str) {
    let began = Instant::now();
    let note = |what: &str| println!("{:>6} ms  {what}", began.elapsed().as_millis());
    let invite = Invite::create();
    let (host, host_events) = Browser::open(HIDDEN).unwrap();
    let (friend, friend_events) = Browser::open(HIDDEN).unwrap();
    ready(&host_events);
    ready(&friend_events);
    note("both browsers ready");

    let mut session = Session::new(Keys::default());
    session.start(invite.clone(), false, Quality { kbps: 20_000, width: 1280, height: 720, fps: 30 });
    host.run(include_str!("picture.js"));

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
                Out::Page(text) if text.starts_with("share\t") => host.tell(&format!("{text}{more}")),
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
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "not finished: stage {:?}, peer {}, link {}, line {line:?}, shown {}",
        session.stage(),
        peer.is_some(),
        link.is_some(),
        shown.is_some()
    );
}
