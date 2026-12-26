#[cfg(any(target_os = "linux", windows))]
fn main() {
    use catlink::{play, practice::Practice};
    use catlink_chromium::{Options, needs_fallback};
    use catlink_core::invite::{self, Invite};
    use std::{process::exit, time::Instant};

    let began = Instant::now();
    let log = move |text: &str| println!("{:>7.2} s  {text}", began.elapsed().as_secs_f64());
    let mode = std::env::args().nth(1).unwrap_or_default();
    #[cfg(windows)]
    if matches!(mode.as_str(), "" | "share") {
        return catlink::share::run();
    }
    let (invite, practice) = match mode.as_str() {
        "practice" => (Invite::create(), true),
        "join" => {
            println!("Paste the invite and press Enter:");
            let (mut text, mut found) = (String::new(), None);
            for line in std::io::stdin().lines().map_while(Result::ok) {
                text.push_str(&line);
                text.push('\n');
                found = invite::read(&text);
                if found.is_some() {
                    break;
                }
            }
            let Some((id, password)) = found else {
                eprintln!("That isn't a whole invite. It has a Stream ID and a Password.");
                exit(1);
            };
            (Invite::new(&id, &password), false)
        }
        _ => {
            #[cfg(windows)]
            eprintln!("cat-link share [LINES] [FPS]   share a program, for example with 1080 60");
            eprintln!("cat-link practice   try out playing with a drawn picture\ncat-link join NAME   join a friend, who sees that name");
            exit(2);
        }
    };
    // In any order: a name, a way to the screen on Linux, and the most megabits a second.
    let (mut name, mut screen, mut most) = ("Friend".to_owned(), None, play::USUAL_KBPS);
    for word in std::env::args().skip(2) {
        match (word.as_str(), word.parse::<u32>()) {
            ("x11", _) => screen = Some("x11"),
            ("wayland", _) => screen = Some("wayland"),
            (_, Ok(megabits)) => most = megabits.min(1000) * 1000,
            _ => name = word,
        }
    }
    let fallback = needs_fallback();
    if fallback {
        log("VDO.Ninja's usual server doesn't answer here, using its other one");
    }
    let host = practice.then(|| Practice::start(invite.clone(), fallback)).transpose();
    let way = host.and_then(|host| {
        let way = play::run(&name, invite, fallback, Options { screen, ..Options::default() }, most, log, |_, _| {})?;
        if let Some(host) = &host {
            let seen = host.seen.lock().unwrap();
            let count = |what: &str| seen.iter().filter(|s| s.starts_with(what)).count();
            let mut keys: Vec<&str> = seen.iter().filter_map(|s| s.strip_suffix(" down")).collect();
            keys.sort_unstable();
            keys.dedup();
            println!("\nArrived: {} pointer places, {} captured movements, {} wheel turns", count("at "), count("slide "), count("wheel "));
            println!("Pressed: {}", if keys.is_empty() { "nothing".into() } else { keys.join(", ") });
        }
        Ok(way)
    });
    match way {
        Ok(way) => log(&format!("finished: {way:?}")),
        Err(e) => {
            eprintln!("{e}");
            exit(1);
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {
    eprintln!("The Rust version doesn't run on this system yet.");
}
