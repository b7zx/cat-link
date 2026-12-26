#![cfg(any(target_os = "linux", windows))]
//! The friend's side decides how much the host sends: `cargo test --test bitrate -- --ignored --nocapture`

use catlink::{play, practice::Practice};
use catlink_chromium::{Options, needs_fallback};
use catlink_core::{invite::Invite, visit::Way};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

/// The highest rate seen with a picture that's hard to send.
fn highest(most: u32) -> u32 {
    let (invite, fallback) = (Invite::create(), needs_fallback());
    let _host = Practice::start(invite.clone(), fallback).unwrap();
    let (rate, since) = (Cell::new(0), Cell::new(None::<Instant>));
    let options = Options { hidden: true, ..Options::default() };
    let way = play::run(
        "Test",
        invite,
        fallback,
        options,
        most,
        |t| {
            if let Some((before, _)) = t.split_once(" kb/s") {
                println!("{most}: {t}");
                rate.set(rate.get().max(before.rsplit(' ').next().unwrap().parse().unwrap()));
            }
        },
        |browser, way| {
            if way == Way::In && since.get().is_none() {
                since.set(Some(Instant::now()));
                browser.run("setTimeout(() => { chrome.webview.postMessage('front\\t1'); for (const k of ['keydown', 'keyup']) dispatchEvent(new KeyboardEvent(k, { code: 'KeyN', cancelable: true })) }, 1500)");
            }
            if since.get().is_some_and(|t| t.elapsed() > Duration::from_secs(16)) {
                browser.run("chrome.webview.postMessage('do\\tleave')");
            }
        },
    );
    assert_eq!(way.unwrap(), Way::Done);
    rate.get()
}

#[test]
#[ignore = "goes through VDO.Ninja"]
fn the_friend_can_ask_for_less() {
    let (free, limited) = (highest(0), highest(8_000));
    println!("without a limit {free} kb/s, asked for 8000: {limited} kb/s");
    assert!(limited < 9_500 && free > 14_000);
}
