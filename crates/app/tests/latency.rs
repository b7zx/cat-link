#![cfg(any(target_os = "linux", windows))]
//! Opens a window and measures how much time the friend's side adds:
//! `cargo test --test latency -- --ignored --nocapture`

use catlink::{play, practice::Practice};
use catlink_chromium::{Options, needs_fallback};
use catlink_core::{invite::Invite, visit::Way};

#[test]
#[ignore = "opens a window and goes through VDO.Ninja"]
fn how_long_the_friends_side_takes() {
    let (invite, fallback) = (Invite::create(), needs_fallback());
    let _host = Practice::start(invite.clone(), fallback).unwrap();
    let way = play::run(
        "Test",
        invite,
        fallback,
        Options { hidden: std::env::var_os("CATLINK_HIDDEN").is_some(), ..Options::default() },
        play::USUAL_KBPS,
        |t| {
            if t.starts_with("video:") || t.starts_with("screen:") {
                println!("{t}");
            } else if let Some((_, result)) = t.split_once("RESULT ") {
                println!("{result}");
            }
        },
        |browser, way| {
            if way == Way::In {
                browser.run(include_str!("latency.js"));
                if std::env::var_os("CATLINK_OVERLAY").is_some() {
                    browser.run("document.getElementById('numbers').hidden = false");
                }
            }
        },
    );
    assert_eq!(way.unwrap(), Way::Done);
}
