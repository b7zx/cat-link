//! Runs Cat Link's page in the Chromium that's installed on this PC, in its own window and with an empty profile.
//! Everything goes through a pipe only the two programs have, so no port is open for others to find.
#![cfg(target_os = "linux")]

use base64::{Engine, engine::general_purpose::STANDARD};
use command_fds::{CommandFdExt, FdMapping};
use serde_json::{Value, json};
use std::{
    env, fmt,
    io::{self, BufRead, BufReader, PipeReader, PipeWriter, Write},
    net::{TcpStream, ToSocketAddrs},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

const HOST: &str = "https://catlink.invalid/";
const ORIGIN: &str = "https://catlink.invalid";
const VDO: &str = "https://vdo.ninja/";
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; font-src 'self'; frame-src https://vdo.ninja; base-uri 'none'; form-action 'none'";
const NAMES: &[&str] =
    &["chromium-browser", "chromium", "google-chrome-stable", "google-chrome", "brave-browser", "microsoft-edge-stable", "vivaldi-stable"];
const SWITCHES: &[&str] = &[
    "--remote-debugging-pipe",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-sync",
    "--disable-extensions",
    "--disable-component-update",
    "--password-store=basic",
    "--autoplay-policy=no-user-gesture-required",
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
    "--disable-background-timer-throttling",
    "--disable-features=WebRtcHideLocalIpsWithMdns,Translate",
];

#[derive(Debug, PartialEq)]
pub enum Event {
    Ready,
    /// Text from the page.
    Said(String),
    /// The window or the whole browser is gone.
    Closed,
}

#[derive(Debug)]
pub enum Error {
    Missing,
    Start(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Missing => write!(f, "Cat Link needs Chromium, Chrome, Brave, Edge or Vivaldi. Install one of them, then try again."),
            Self::Start(e) => write!(f, "The browser didn't start ({e})."),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Default)]
pub struct Options {
    /// Without a window. The sharing side needs none, and neither do tests.
    pub hidden: bool,
    /// Tell what the keyboard and mouse do in the window.
    pub hands: bool,
}

pub fn find() -> Option<PathBuf> {
    let folders: Vec<PathBuf> = env::split_paths(&env::var_os("PATH")?).collect();
    NAMES.iter().flat_map(|n| folders.iter().map(move |f| f.join(n))).find(|p| p.is_file())
}

/// Whether this network keeps VDO.Ninja's usual server out of reach, so its other one is needed.
pub fn needs_fallback() -> bool {
    let reaches = |a| TcpStream::connect_timeout(&a, Duration::from_millis(2500)).is_ok();
    !("wss.vdo.ninja", 443).to_socket_addrs().is_ok_and(|mut all| all.any(reaches))
}

/// Sends commands. Failures show up as a page that never gets ready.
struct Wire {
    pipe: PipeWriter,
    id: u64,
}

impl Wire {
    /// The answer comes back with the returned number.
    fn send(&mut self, session: &str, method: &str, params: Value) -> u64 {
        self.id += 1;
        let mut message = json!({ "id": self.id, "method": method, "params": params });
        if !session.is_empty() {
            message["sessionId"] = session.into();
        }
        let mut bytes = message.to_string().into_bytes();
        bytes.push(0);
        // A closed pipe is noticed by the reading side.
        let _ = self.pipe.write_all(&bytes);
        self.id
    }
}

#[derive(Default)]
struct Shared {
    main: Mutex<String>,
}

pub struct Browser {
    wire: Arc<Mutex<Wire>>,
    shared: Arc<Shared>,
    child: Child,
    _profile: TempDir,
}

impl Browser {
    pub fn open(options: Options) -> Result<(Self, Receiver<Event>), Error> {
        let program = find().ok_or(Error::Missing)?;
        let profile = tempfile::Builder::new().prefix("catlink-").tempdir().map_err(Error::Start)?;
        let (their_in, our_out) = io::pipe().map_err(Error::Start)?;
        let (our_in, their_out) = io::pipe().map_err(Error::Start)?;
        let mut command = Command::new(program);
        command.args(SWITCHES).arg(format!("--user-data-dir={}", profile.path().display()));
        if options.hidden {
            command.arg("--headless=new");
        }
        command.arg("--app=data:text/html,<title>Cat Link</title>").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command
            .fd_mappings(vec![
                FdMapping { parent_fd: their_in.into(), child_fd: 3 },
                FdMapping { parent_fd: their_out.into(), child_fd: 4 },
            ])
            .map_err(|e| Error::Start(io::Error::other(e)))?;
        let child = command.spawn().map_err(Error::Start)?;
        // Holds our copies of the browser's pipe ends, which would hide that it closed.
        drop(command);

        let wire = Arc::new(Mutex::new(Wire { pipe: our_out, id: 0 }));
        let shared = Arc::new(Shared::default());
        let (tell, events) = mpsc::channel();
        let reader = Reader { wire: wire.clone(), shared: shared.clone(), tell, page: Vec::new(), shimmed: None, hands: options.hands };
        thread::Builder::new().name("browser".into()).spawn(move || reader.run(our_in)).map_err(Error::Start)?;
        {
            let mut wire = wire.lock().unwrap();
            wire.send("", "Browser.setDownloadBehavior", json!({ "behavior": "deny" }));
            wire.send("", "Target.setAutoAttach", attach());
        }
        Ok((Self { wire, shared, child, _profile: profile }, events))
    }

    /// Text for the page. Only after `Event::Ready`.
    pub fn tell(&self, text: &str) {
        self.run(&format!("catlinkHear({})", Value::from(text)));
    }

    /// Runs a script in the page.
    pub fn run(&self, script: &str) {
        self.evaluate(script, false);
    }

    /// Catches the friend's input in this window. Browsers only allow that, and full screen, right after a click,
    /// so this counts as one.
    pub fn hold(&self, on: bool, relative: bool, whole: bool, keys: &[&str]) {
        self.evaluate(&format!("catlinkHands.hold({on}, {relative}, {whole}, {})", json!(keys)), true);
    }

    pub fn full(&self, on: bool) {
        self.evaluate(&format!("catlinkHands.full({on})"), true);
    }

    fn evaluate(&self, script: &str, clicked: bool) {
        let main = self.shared.main.lock().unwrap().clone();
        if !main.is_empty() {
            self.wire.lock().unwrap().send(
                &main,
                "Runtime.evaluate",
                json!({ "expression": script, "silent": true, "userGesture": clicked }),
            );
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.wire.lock().unwrap().send("", "Browser.close", json!({}));
        let asked = Instant::now();
        while asked.elapsed() < Duration::from_millis(1500) {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn attach() -> Value {
    json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true })
}

struct Reader {
    wire: Arc<Mutex<Wire>>,
    shared: Arc<Shared>,
    tell: Sender<Event>,
    /// The script contexts of our own page, the only ones that are listened to.
    page: Vec<i64>,
    /// The page may only load once this command is answered, or it could start without the shim.
    shimmed: Option<u64>,
    hands: bool,
}

impl Reader {
    fn run(mut self, pipe: PipeReader) {
        let mut pipe = BufReader::new(pipe);
        let mut bytes = Vec::new();
        while matches!(pipe.read_until(0, &mut bytes), Ok(n) if n > 0) {
            if bytes.last() == Some(&0) {
                bytes.pop();
            }
            if let Ok(message) = serde_json::from_slice::<Value>(&bytes) {
                self.hear(&message);
            }
            bytes.clear();
        }
        self.shared.main.lock().unwrap().clear();
        let _ = self.tell.send(Event::Closed);
    }

    fn send(&self, session: &str, method: &str, params: Value) -> u64 {
        self.wire.lock().unwrap().send(session, method, params)
    }

    fn main(&self) -> String {
        self.shared.main.lock().unwrap().clone()
    }

    fn hear(&mut self, message: &Value) {
        let session = message["sessionId"].as_str().unwrap_or("");
        let p = &message["params"];
        let ours = !session.is_empty() && session == self.main();
        if self.shimmed.is_some() && message["id"].as_u64() == self.shimmed {
            self.shimmed = None;
            self.send(session, "Page.navigate", json!({ "url": HOST }));
            return;
        }
        match message["method"].as_str().unwrap_or("") {
            "Target.attachedToTarget" => self.attached(p),
            "Target.detachedFromTarget" if p["sessionId"].as_str() == Some(&self.main()) => {
                self.shared.main.lock().unwrap().clear();
                let _ = self.tell.send(Event::Closed);
            }
            "Fetch.requestPaused" => self.serve(session, p),
            "Runtime.executionContextCreated" if ours => {
                let c = &p["context"];
                if c["origin"] == ORIGIN && c["auxData"]["isDefault"] == true {
                    self.page.extend(c["id"].as_i64());
                }
            }
            "Runtime.executionContextsCleared" if ours => self.page.clear(),
            "Runtime.bindingCalled" if ours && p["name"] == "catlinkSend" => {
                if !p["executionContextId"].as_i64().is_some_and(|id| self.page.contains(&id)) {
                    return;
                }
                let text = p["payload"].as_str().unwrap_or("");
                let _ = self.tell.send(if text == "ready" { Event::Ready } else { Event::Said(text.to_owned()) });
            }
            _ => {}
        }
    }

    fn attached(&mut self, p: &Value) {
        let (Some(session), Some(kind)) = (p["sessionId"].as_str(), p["targetInfo"]["type"].as_str()) else { return };
        let first = self.main().is_empty();
        match kind {
            "page" if first => {
                *self.shared.main.lock().unwrap() = session.to_owned();
                self.send(session, "Runtime.addBinding", json!({ "name": "catlinkSend" }));
                self.send(session, "Runtime.enable", json!({}));
                self.shimmed = Some(
                    self.prepare(session, &[include_str!("shim.js"), if self.hands { include_str!("hands.js") } else { "" }].concat()),
                );
            }
            // The page never opens windows, so this is somebody else's.
            "page" => {
                self.send("", "Target.closeTarget", json!({ "targetId": p["targetInfo"]["targetId"] }));
            }
            "iframe" => {
                self.prepare(session, include_str!("../../../src/intro.js"));
            }
            _ => {
                self.send(session, "Runtime.runIfWaitingForDebugger", json!({}));
            }
        }
    }

    fn prepare(&self, session: &str, script: &str) -> u64 {
        self.send(session, "Page.enable", json!({}));
        let added = self.send(session, "Page.addScriptToEvaluateOnNewDocument", json!({ "source": script }));
        self.send(
            session,
            "Fetch.enable",
            json!({ "patterns": [{ "urlPattern": format!("{HOST}*") }, { "urlPattern": "*", "resourceType": "Document" }] }),
        );
        self.send(session, "Target.setAutoAttach", attach());
        self.send(session, "Runtime.runIfWaitingForDebugger", json!({}));
        added
    }

    fn serve(&self, session: &str, p: &Value) {
        let (id, url) = (&p["requestId"], p["request"]["url"].as_str().unwrap_or(""));
        let file: Option<(&str, &[u8])> = match url.strip_prefix(HOST) {
            Some("") => Some(("text/html; charset=utf-8", include_bytes!("../../../src/page.html"))),
            Some("page.js") => Some(("text/javascript; charset=utf-8", include_bytes!("../../../src/page.js"))),
            Some("barlow.ttf") => Some(("font/ttf", include_bytes!("../../../src/Barlow-Bold.ttf"))),
            _ => None,
        };
        if let Some((kind, body)) = file {
            let header = |name: &str, value: &str| json!({ "name": name, "value": value });
            let headers = [header("Content-Type", kind), header("Cache-Control", "no-store"), header("Content-Security-Policy", POLICY)];
            self.send(
                session,
                "Fetch.fulfillRequest",
                json!({ "requestId": id, "responseCode": 200, "responseHeaders": headers, "body": STANDARD.encode(body) }),
            );
        } else if url.starts_with(VDO) {
            self.send(session, "Fetch.continueRequest", json!({ "requestId": id }));
        } else {
            self.send(session, "Fetch.failRequest", json!({ "requestId": id, "errorReason": "BlockedByClient" }));
        }
    }
}
