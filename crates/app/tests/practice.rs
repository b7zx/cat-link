#![cfg(any(target_os = "linux", windows))]
//! Needs Chromium and the internet: `cargo test -- --ignored`

use catlink::{play, practice::Practice};
use catlink_chromium::{Options, needs_fallback};
use catlink_core::{invite::Invite, visit::Way};
use std::time::{Duration, Instant};

#[test]
#[ignore = "goes through VDO.Ninja"]
fn input_in_the_window_reaches_the_host() {
    let (invite, fallback) = (Invite::create(), needs_fallback());
    let host = Practice::start(invite.clone(), fallback).unwrap();
    let seen = host.seen.clone();
    let has = move |what: &str| seen.lock().unwrap().iter().any(|s| s.starts_with(what));
    let key = |kind: &str, code: &str| format!("dispatchEvent(new KeyboardEvent('key{kind}', {{ code: '{code}', cancelable: true }}));");
    // Each step waits until the one before it arrived.
    let steps = [
        ("KeyW down", format!("chrome.webview.postMessage('front\\t1'); {}", key("down", "KeyW"))),
        ("KeyW up", key("up", "KeyW")),
        ("at ", "dispatchEvent(new PointerEvent('pointerrawupdate', { clientX: innerWidth / 2, clientY: innerHeight / 2 }))".into()),
        (
            "Mouse2 down",
            "dispatchEvent(new MouseEvent('mousedown', { button: 2, clientX: innerWidth / 2, clientY: innerHeight / 2 }))".into(),
        ),
        ("Mouse2 up", "dispatchEvent(new MouseEvent('mouseup', { button: 2 }))".into()),
        ("wheel 0 -120", "dispatchEvent(new WheelEvent('wheel', { deltaY: 100, wheelDeltaY: -120, cancelable: true }))".into()),
        // From here on the practice game captures the mouse, and only a captured mouse slides.
        ("KeyM down", key("down", "KeyM")),
        ("slide 7 -3", "dispatchEvent(new PointerEvent('pointerrawupdate', { movementX: 7, movementY: -3 }))".into()),
        ("KeyA down", key("down", "KeyA")),
        ("let go", ["ControlLeft", "ShiftLeft", "F9"].map(|c| key("down", c)).concat()),
    ];
    let overlay = std::cell::Cell::new(false);
    let (mut at, mut tried, began) = (0, None::<Instant>, Instant::now());
    let way = play::run(
        "Test",
        invite,
        fallback,
        Options { hidden: true, ..Options::default() },
        play::USUAL_KBPS,
        |t| {
            println!("{:>6} ms  {t}", began.elapsed().as_millis());
            overlay.set(overlay.get() || t.contains("overlay true") && t.contains(" fps") && t.contains("Mbit/s"));
        },
        |browser, way| {
            assert!(began.elapsed() < Duration::from_secs(15), "stuck at step {at}, {way:?}");
            if way != Way::In {
                return;
            }
            if at < steps.len() && tried.is_some() && has(steps[at].0) {
                println!("{:>6} ms  arrived: {}", began.elapsed().as_millis(), steps[at].0);
                at += 1;
                tried = None;
            }
            // Input only counts once the picture is there, so the first step may need more tries.
            if tried.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) {
                tried = Some(Instant::now());
                browser.run(match steps.get(at) {
                    Some(step) => &step.1,
                    None if overlay.get() => "chrome.webview.postMessage('do\\tleave')",
                    None => {
                        "{ const n = document.getElementById('numbers');
                        if (n.hidden) dispatchEvent(new KeyboardEvent('keydown', { code: 'F10', ctrlKey: true, shiftKey: true, cancelable: true }));
                        chrome.webview.postMessage('note\\toverlay ' + n.checkVisibility() + ' ' + n.textContent); }"
                    }
                });
            }
        },
    );
    assert_eq!((way.unwrap(), at), (Way::Done, steps.len()));
}
