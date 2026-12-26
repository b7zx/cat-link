//! The encrypted line between the two PCs, on top of whatever carries the text.

use crate::{
    VERSION,
    codec::{self, HmacSha256, from64, keyed, sign, signed, to64},
    invite::Invite,
};
use aes::{
    Aes256, Block,
    cipher::{BlockCipherEncrypt, KeyInit},
};
use hmac::Mac;

const SLOW_MOST: usize = 60_000;
const FAST_MOST: usize = 6_000;

/// The same as version 2.3, so both can play together.
const SPEAKS: u8 = 2;

struct Pipe {
    aes: Aes256,
    mac: HmacSha256,
    count: u64,
    torn: bool,
}

impl Pipe {
    fn new(root: &[u8], who: &str) -> Self {
        Self {
            aes: Aes256::new(&sign(root, &format!("{who} encrypts")).into()),
            mac: keyed(&sign(root, &format!("{who} signs"))),
            count: 0,
            torn: false,
        }
    }

    /// AES in counter mode: the message number, four zero bytes, then the block number.
    fn mix(&self, number: u64, data: &mut [u8]) {
        for (i, part) in data.chunks_mut(16).enumerate() {
            let mut pad = [0; 16];
            pad[..8].copy_from_slice(&number.to_be_bytes());
            pad[12..].copy_from_slice(&(i as u32).to_be_bytes());
            let mut block = Block::from(pad);
            self.aes.encrypt_block(&mut block);
            part.iter_mut().zip(block.iter()).for_each(|(d, k)| *d ^= k);
        }
    }

    fn seal(&mut self, text: &str) -> String {
        self.count += 1;
        let mut body = text.as_bytes().to_vec();
        self.mix(self.count, &mut body);
        let signed = format!("{}\n{}", self.count, to64(&body));
        let tag = self.mac.clone().chain_update(&signed).finalize().into_bytes();
        format!("{} {}", signed.replace('\n', " "), to64(&tag[..16]))
    }

    fn open(&mut self, sealed: &str, most: usize, every_one: bool) -> Option<String> {
        if sealed.len() > most {
            return None;
        }
        let parts: Vec<&str> = sealed.split(' ').collect();
        let [number, body, tag] = parts[..] else { return None };
        if !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: u64 = number.parse().ok().filter(|n| *n > self.count)?;
        let tag = from64(tag).filter(|t| t.len() == 16)?;
        self.mac.clone().chain_update(format!("{number}\n{body}")).verify_truncated_left(&tag).ok()?;
        if every_one && n != self.count + 1 {
            self.torn = true;
            return None;
        }
        let mut body = from64(body)?;
        self.count = n;
        self.mix(n, &mut body);
        Some(String::from_utf8_lossy(&body).into_owned())
    }
}

/// The friend's first message.
pub struct Greeting {
    nonce: String,
    pub line: String,
}

impl Greeting {
    pub fn new(invite: &Invite, name: &str, resume_key: Option<&[u8; 32]>) -> Self {
        let nonce = to64(&codec::random::<32>());
        let who = to64(name.as_bytes());
        let proof = resume_key.map_or("-".into(), |k| to64(&sign(k, &format!("resume\n{nonce}"))));
        let tag = sign(&invite.key, &hello(invite, &nonce, &who, &proof, VERSION));
        let line = format!("h{SPEAKS} {nonce} {who} {proof} {VERSION} {}", to64(&tag));
        Self { nonce, line }
    }
}

fn hello(v: &Invite, nonce: &str, who: &str, proof: &str, version: &str) -> String {
    format!("friend {SPEAKS}\n{}\n{nonce}\n{who}\n{proof}\n{version}", v.id)
}

fn answer(v: &Invite, friend_nonce: &str, host_nonce: &str) -> String {
    format!("host {SPEAKS}\n{}\n{friend_nonce}\n{host_nonce}", v.id)
}

struct Hello<'a> {
    nonce: &'a str,
    who: &'a str,
    proof: &'a str,
    version: &'a str,
}

fn read_hello<'a>(v: &Invite, payload: &'a str) -> Option<Hello<'a>> {
    if payload.len() > 700 {
        return None;
    }
    let parts: Vec<&str> = payload.split(' ').collect();
    let [kind, nonce, who, proof, version, tag] = parts[..] else { return None };
    let fits = kind == format!("h{SPEAKS}") && nonce.len() == 43 && who.len() <= 200 && version.len() <= 20;
    (fits && signed(&v.key, &hello(v, nonce, who, proof, version), tag)).then_some(Hello { nonce, who, proof, version })
}

/// Whether this is a greeting in the version we speak, real or not.
pub fn greets(payload: &str) -> bool {
    payload.split(' ').next() == Some(&format!("h{SPEAKS}"))
}

/// Whether this greeting comes from somebody with the invite.
pub fn vouched(invite: &Invite, payload: &str) -> bool {
    read_hello(invite, payload).is_some()
}

/// Whether somebody with the invite uses the web page from before version 2, which can't play any more.
pub fn outdated(v: &Invite, payload: &str) -> bool {
    let parts: Vec<&str> = payload.split(' ').collect();
    let ["h", nonce, who, proof, tag] = parts[..] else { return false };
    payload.len() <= 600 && signed(&v.key, &format!("friend\n{}\n{nonce}\n{who}\n{proof}", v.id), tag)
}

pub struct Link {
    pub name: String,
    pub version: String,
    /// What the host answers to the greeting.
    pub reply: String,
    pub proven: bool,
    pub resumed: bool,
    pub resume_key: [u8; 32],
    friend_nonce: String,
    friend_quit: [u8; 32],
    slow_in: Pipe,
    slow_out: Pipe,
    fast_in: Pipe,
    fast_out: Pipe,
}

impl Link {
    fn new(v: &Invite, friend_nonce: &str, host_nonce: &str, host: bool) -> Self {
        let root = sign(&v.key, &format!("session {SPEAKS}\n{}\n{friend_nonce}\n{host_nonce}", v.id));
        let (me, them) = if host { ("host", "friend") } else { ("friend", "host") };
        Self {
            name: String::new(),
            version: String::new(),
            reply: String::new(),
            proven: false,
            resumed: false,
            resume_key: sign(&root, "resume"),
            friend_nonce: friend_nonce.to_owned(),
            friend_quit: sign(&root, "friend quits"),
            slow_in: Pipe::new(&root, them),
            slow_out: Pipe::new(&root, me),
            fast_in: Pipe::new(&root, &format!("{them} fast")),
            fast_out: Pipe::new(&root, &format!("{me} fast")),
        }
    }

    /// The host's side. A repeated greeting is not a new link; check with `greeted_by` first.
    pub fn greet(v: &Invite, payload: &str, resume_key: Option<&[u8; 32]>) -> Option<Self> {
        let hello = read_hello(v, payload)?;
        let mine = to64(&codec::random::<32>());
        let mut link = Self::new(v, hello.nonce, &mine, true);
        link.name = Some(codec::words(hello.who, 24)).filter(|n| !n.is_empty()).unwrap_or("Someone".into());
        link.version = codec::clean(hello.version, 20);
        link.reply = format!("h{SPEAKS} {mine} {}", to64(&sign(&v.key, &answer(v, hello.nonce, &mine))));
        link.resumed = resume_key.is_some_and(|k| signed(k, &format!("resume\n{}", hello.nonce), hello.proof));
        Some(link)
    }

    pub fn greeted_by(&self, payload: &str) -> bool {
        payload.split(' ').nth(1) == Some(&self.friend_nonce)
    }

    /// The friend's side.
    pub fn meet(v: &Invite, mine: &Greeting, payload: &str) -> Option<Self> {
        if payload.len() > 200 {
            return None;
        }
        let parts: Vec<&str> = payload.split(' ').collect();
        let [kind, nonce, tag] = parts[..] else { return None };
        let fits = kind == format!("h{SPEAKS}") && nonce.len() == 43;
        (fits && signed(&v.key, &answer(v, &mine.nonce, nonce), tag)).then(|| Self::new(v, &mine.nonce, nonce, false))
    }

    /// For messages that all have to arrive, in order.
    pub fn seal(&mut self, text: &str) -> String {
        format!("b {}", self.slow_out.seal(text))
    }

    pub fn open(&mut self, payload: &str) -> Option<String> {
        self.slow_in.open(payload.strip_prefix("b ")?, SLOW_MOST, true)
    }

    /// A message went missing, so this link can't go on.
    pub fn torn(&self) -> bool {
        self.slow_in.torn
    }

    /// For messages that may get lost.
    pub fn seal_fast(&mut self, text: &str) -> String {
        self.fast_out.seal(text)
    }

    pub fn open_fast(&mut self, payload: &str) -> Option<String> {
        self.fast_in.open(payload, FAST_MOST, false)
    }

    /// Works even when earlier messages went missing.
    pub fn quit(&self) -> String {
        format!("q {}", to64(&self.friend_quit))
    }

    pub fn quits(&self, payload: &str) -> bool {
        // Compared through HMAC, so timing says nothing about the secret.
        let same = |given: &str| signed(b"quit", given, &to64(&sign(b"quit", &to64(&self.friend_quit))));
        self.proven && payload.strip_prefix("q ").is_some_and(same)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite() -> Invite {
        Invite::new("abcdefghjkmn", "ABCDEFGHJKMNPQRSTUVWXYZ2")
    }

    fn pair(v: &Invite) -> (Link, Link) {
        let g = Greeting::new(v, "Zoë", None);
        let host = Link::greet(v, &g.line, None).unwrap();
        let friend = Link::meet(v, &g, &host.reply).unwrap();
        (host, friend)
    }

    include!("vectors.rs");

    #[test]
    fn matches_python_and_openssl() {
        let v = invite();
        assert_eq!(v.vdo_password, VDO_PASSWORD);
        assert_eq!(to64(&v.key), KEY);
        let mut pipe = Pipe::new(&[7; 32], "host");
        assert_eq!(pipe.seal(TEXT), SEALED_1);
        assert_eq!(pipe.seal(TEXT), SEALED_2);
        let mut other = Pipe::new(&[7; 32], "host");
        assert_eq!(other.open(SEALED_1, SLOW_MOST, true).as_deref(), Some(TEXT));
    }

    #[test]
    fn both_sides_understand_each_other() {
        let (mut host, mut friend) = pair(&invite());
        assert_eq!((host.name.as_str(), host.version.as_str()), ("Zoë", VERSION));
        for text in ["", "ready", &"long ".repeat(5000)] {
            let sent = friend.seal(text);
            assert_eq!(host.open(&sent).as_deref(), Some(text));
            let sent = host.seal_fast("a 1");
            assert_eq!(friend.open_fast(&sent).as_deref(), Some("a 1"));
        }
    }

    #[test]
    fn repeated_changed_and_reflected_messages_are_refused() {
        let (mut host, mut friend) = pair(&invite());
        let sent = friend.seal("one");
        assert!(friend.open(&sent).is_none());
        let (rest, last) = sent.split_at(sent.len() - 2);
        let changed = format!("{rest}{}", if last == "AA" { "BA" } else { "AA" });
        assert!(host.open(&changed).is_none());
        assert!(host.open(&sent).is_some());
        assert!(host.open(&sent).is_none());
        assert!(!host.torn());
    }

    #[test]
    fn a_gap_tears_the_slow_line_but_not_the_fast_one() {
        let (mut host, mut friend) = pair(&invite());
        friend.seal("lost");
        let next = friend.seal("next");
        assert!(host.open(&next).is_none() && host.torn());
        let old = friend.seal_fast("old");
        let new = friend.seal_fast("new");
        assert_eq!(host.open_fast(&new).as_deref(), Some("new"));
        assert!(host.open_fast(&old).is_none());
    }

    #[test]
    fn only_the_right_invite_gets_in() {
        let (v, wrong) = (invite(), Invite::new("abcdefghjkmn", "ZZCDEFGHJKMNPQRSTUVWXYZ2"));
        let g = Greeting::new(&wrong, "Eve", None);
        assert!(!vouched(&v, &g.line) && Link::greet(&v, &g.line, None).is_none());
        let g = Greeting::new(&v, "Zoë", None);
        let fake = Link::greet(&wrong, &Greeting::new(&wrong, "Eve", None).line, None).unwrap();
        assert!(Link::meet(&v, &g, &fake.reply).is_none());
    }

    #[test]
    fn a_friend_can_come_back_and_quit() {
        let v = invite();
        let (mut host, friend) = pair(&v);
        assert!(!host.quits(&friend.quit()));
        host.proven = true;
        assert!(host.quits(&friend.quit()));
        assert!(!host.quits("q AAAA"));
        let again = Greeting::new(&v, "Zoë", Some(&friend.resume_key));
        assert!(Link::greet(&v, &again.line, Some(&host.resume_key)).unwrap().resumed);
        assert!(!Link::greet(&v, &again.line, Some(&[0; 32])).unwrap().resumed);
        assert!(!Link::greet(&v, &again.line, None).unwrap().resumed);
        assert!(!host.greeted_by(&again.line));
    }

    #[test]
    fn it_speaks_the_language_of_2_3() {
        let v = invite();
        let mine = Greeting { nonce: FRIEND_NONCE.into(), line: String::new() };
        let mut friend = Link::meet(&v, &mine, REPLY_2_3).unwrap();
        assert_eq!(friend.seal("ready"), FRIEND_READY);
        assert_eq!(friend.seal_fast("t 5 0"), FRIEND_FAST);
        assert_eq!(friend.open(HOST_SAYS_IN).as_deref(), Some("in"));
        assert_eq!(friend.open_fast(HOST_FAST).as_deref(), Some("a 0 0 -1 -1"));
        assert_eq!((to64(&friend.resume_key).as_str(), friend.quit().as_str()), (RESUME_KEY, QUIT));
        let host = Link::greet(&v, HELLO_2_3, None).unwrap();
        assert_eq!((host.name.as_str(), host.version.as_str()), ("Zoë", "2.3.0"));
    }

    #[test]
    fn the_old_web_page_is_recognized_but_not_let_in() {
        let v = invite();
        assert!(outdated(&v, OLD_PAGE) && !vouched(&v, OLD_PAGE));
        assert!(!outdated(&v, HELLO_2_3) && vouched(&v, HELLO_2_3));
    }
}
