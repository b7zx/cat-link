//! Joins a friend's game in a Chromium window.

use catlink_chromium::{self as chromium, Browser, Error, Options};
use catlink_core::{
    invite::Invite,
    keymap,
    visit::{Event, Visit, Way},
};
use std::{
    sync::mpsc::RecvTimeoutError,
    thread,
    time::{Duration, Instant},
};

/// Enough for a sharp picture in 1080p. With 70 megabits, frames took 14 ms longer to arrive in a real game.
pub const USUAL_KBPS: u32 = 25_000;

/// Plays until it's over. `watch` sees the browser and where things are, a few times a second or more.
pub fn run(
    name: &str,
    invite: Invite,
    fallback: bool,
    options: Options,
    // In kilobits a second, 0 for as much as the host wants to send.
    most: u32,
    mut log: impl FnMut(&str),
    mut watch: impl FnMut(&Browser, Way),
) -> Result<Way, Error> {
    let (browser, events) = Browser::open(Options { hands: true, ..options })?;
    // Without Tab, so Alt+Tab still switches windows on this PC.
    let keys: Vec<&str> = keymap::codes().filter(|c| *c != "Tab").collect();
    let mut visit = Visit::new(name, invite, fallback);
    let mut last_words: Option<Instant> = None;
    let mut wait = 50.0;
    loop {
        match events.recv_timeout(Duration::from_secs_f64(wait / 1000.0)) {
            Ok(chromium::Event::Ready) => {
                browser.tell(&format!("limit\t{most}"));
                visit.open();
                browser.run("document.hasFocus() && chrome.webview.postMessage('front\\t1')");
            }
            Ok(chromium::Event::Said(text)) if last_words.is_none() => visit.from_page(&text),
            Ok(chromium::Event::Said(text)) if text == "do\tleave" => return Ok(visit.way()),
            Ok(chromium::Event::Said(_)) | Err(RecvTimeoutError::Timeout) => {}
            Ok(chromium::Event::Closed) | Err(RecvTimeoutError::Disconnected) => {
                log("the window closed");
                return Ok(visit.way());
            }
        }
        wait = visit.tick();
        for event in visit.events() {
            match event {
                Event::Page(text) => browser.tell(&text),
                Event::Hold(h) => browser.hold(h.on, h.relative, h.whole, &keys),
                Event::Full(on) => browser.full(on),
                Event::Log(text) => log(&text),
                Event::Way { way, head, detail } => {
                    log(&format!("visit: {way:?} {head}"));
                    // Once inside, the visit itself says what's going on.
                    if !matches!(way, Way::In | Way::Lost) && !head.is_empty() {
                        browser.tell(&format!("show\t{head}\t{detail}\t\t\t\tleave:Leave"));
                    }
                    if way.ended() {
                        last_words = Some(Instant::now());
                        if head.is_empty() {
                            // Time for the goodbye to get out.
                            thread::sleep(Duration::from_millis(150));
                            return Ok(way);
                        }
                        browser.full(false);
                    }
                }
            }
        }
        watch(&browser, visit.way());
        if last_words.is_some_and(|t| t.elapsed() > Duration::from_secs(6)) {
            return Ok(visit.way());
        }
    }
}
