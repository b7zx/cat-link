//! Hands captured frames to the page. They are too big for the browser's pipe, so they go through a WebSocket
//! on this PC that only our page can open: it has to know a random name and to come from our address.

use catlink_core::codec;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
    },
    thread,
    time::Duration,
};

/// Frames on their way to the page. With more, they would only get old.
const MOST: u32 = 2;

#[derive(Default)]
struct Shared {
    stream: Mutex<Option<TcpStream>>,
    waiting: AtomicU32,
    over: AtomicBool,
}

#[derive(Clone)]
pub struct Feed(Arc<Shared>);

pub(crate) struct Door {
    pub port: u16,
    pub token: String,
    pub feed: Feed,
}

impl Door {
    pub fn open(origin: &'static str) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let (port, token) = (listener.local_addr()?.port(), codec::token());
        let feed = Feed(Arc::default());
        let (shared, path) = (feed.0.clone(), format!("GET /{token} HTTP/1.1"));
        thread::Builder::new().name("feed".into()).spawn(move || {
            for stream in listener.incoming() {
                if shared.over.load(SeqCst) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                // One at a time, so nobody can fill this PC with waiting connections.
                if let Ok(Some(stream)) = greet(stream, &path, origin) {
                    serve(stream, &shared);
                }
            }
        })?;
        Ok(Self { port, token, feed })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.feed.0.over.store(true, SeqCst);
        if let Some(stream) = self.feed.0.stream.lock().unwrap().take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        // Wakes the listener, so it notices.
        let _ = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), Duration::from_millis(200));
    }
}

/// Answers the browser's WebSocket greeting, or hangs up on anybody else.
fn greet(stream: TcpStream, path: &str, origin: &str) -> io::Result<Option<TcpStream>> {
    stream.set_read_timeout(Some(Duration::from_millis(1000)))?;
    stream.set_nodelay(true)?;
    let mut lines = BufReader::new((&stream).take(8192));
    let mut next = || {
        let mut line = String::new();
        lines.read_line(&mut line).map(|_| line.trim_end().to_owned())
    };
    if next()? != path {
        return Ok(None);
    }
    let (mut key, mut ours) = (None, false);
    loop {
        let line = next()?;
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(": ") else { return Ok(None) };
        match name.to_ascii_lowercase().as_str() {
            "origin" => ours = value == origin,
            "sec-websocket-key" => key = Some(value.to_owned()),
            _ => {}
        }
    }
    let (true, Some(key)) = (ours, key) else { return Ok(None) };
    let accept = crate::base64(&sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()));
    write!(
        &stream,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    )?;
    stream.set_read_timeout(None)?;
    // A page that hangs must not hold up the capture for long.
    stream.set_write_timeout(Some(Duration::from_millis(1000)))?;
    Ok(Some(stream))
}

/// Every message from the page is one frame taken.
fn serve(stream: TcpStream, shared: &Shared) {
    let Ok(mut reader) = stream.try_clone() else { return };
    shared.waiting.store(0, SeqCst);
    *shared.stream.lock().unwrap() = Some(stream);
    // The page sends single bytes: two for the head, four for the mask and the byte itself.
    let mut message = [0; 7];
    while reader.read_exact(&mut message).is_ok() && message[..2] == [0x82, 0x81] {
        let _ = shared.waiting.fetch_update(SeqCst, SeqCst, |n| Some(n.saturating_sub(1)));
    }
    shared.stream.lock().unwrap().take();
}

impl Feed {
    /// Whether the page would take a frame now. If not, preparing one is wasted.
    pub fn free(&self) -> bool {
        self.0.waiting.load(SeqCst) < MOST && self.0.stream.lock().unwrap().is_some()
    }

    /// Hands over a picture in NV12, `time` in microseconds. False if the page is busy or gone.
    pub fn frame(&self, width: u32, height: u32, time: f64, picture: &[u8]) -> bool {
        assert_eq!(picture.len(), (width * height * 3 / 2) as usize);
        if self.0.waiting.load(SeqCst) >= MOST {
            return false;
        }
        let mut stream = self.0.stream.lock().unwrap();
        let Some(s) = stream.as_mut() else { return false };
        let mut head = [0; 26];
        head[..2].copy_from_slice(&[0x82, 127]);
        head[2..10].copy_from_slice(&(picture.len() as u64 + 16).to_be_bytes());
        head[10..14].copy_from_slice(&width.to_le_bytes());
        head[14..18].copy_from_slice(&height.to_le_bytes());
        head[18..].copy_from_slice(&time.to_le_bytes());
        self.0.waiting.fetch_add(1, SeqCst);
        if s.write_all(&head).and_then(|()| s.write_all(picture)).is_err() {
            // Half a frame is on its way, so nothing after it would make sense.
            let _ = s.shutdown(std::net::Shutdown::Both);
            *stream = None;
            return false;
        }
        true
    }
}

/// WebSocket greetings want this old hash. It protects nothing here.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut state = [0x6745_2301u32, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let mut all = data.to_vec();
    all.push(0x80);
    while all.len() % 64 != 56 {
        all.push(0);
    }
    all.extend((data.len() as u64 * 8).to_be_bytes());
    for block in all.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (to, from) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *to = u32::from_be_bytes(*from);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => (b & c | !b & d, 0x5A82_7999),
                1 => (b ^ c ^ d, 0x6ED9_EBA1),
                2 => (b & c | b & d | c & d, 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d, e]) {
            *s = s.wrapping_add(v);
        }
    }
    let mut hash = [0; 20];
    for (to, from) in hash.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *to = from.to_be_bytes();
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn try_to_enter(door: &Door, path: &str, origin: &str) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, door.port)).unwrap();
        let greeting =
            format!("GET /{path} HTTP/1.1\r\nHost: x\r\nOrigin: {origin}\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n");
        stream.write_all(greeting.as_bytes()).unwrap();
        let mut answer = String::new();
        let _ = BufReader::new(stream).read_line(&mut answer);
        answer
    }

    #[test]
    fn sha1_matches_the_standard() {
        let hex = |data: &[u8]| sha1(data).iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
        assert_eq!(crate::base64(&sha1(b"dGhlIHNhbXBsZSBub25jZQ==258EAFA5-E914-47DA-95CA-C5AB0DC85B11")), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }

    #[test]
    fn only_our_page_gets_in() {
        let door = Door::open("https://ours").unwrap();
        assert_eq!(try_to_enter(&door, "wrong", "https://ours"), "");
        assert_eq!(try_to_enter(&door, &door.token, "https://theirs"), "");
        assert!(!door.feed.free());
        assert_eq!(try_to_enter(&door, &door.token, "https://ours"), "HTTP/1.1 101 Switching Protocols\r\n");
    }
}
