use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

pub(crate) type HmacSha256 = Hmac<Sha256>;

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 for links, without padding.
pub fn to64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let n = part.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - part.len()));
        for i in 0..=part.len() {
            text.push(LETTERS[(n >> (18 - 6 * i) & 63) as usize].into());
        }
    }
    text
}

/// Every text has exactly one way to write it; all others are refused.
pub fn from64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3 + 2);
    for part in text.as_bytes().chunks(4) {
        if part.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for i in 0..4 {
            let value = match part.get(i) {
                None => 0,
                Some(c @ b'A'..=b'Z') => c - b'A',
                Some(c @ b'a'..=b'z') => c - b'a' + 26,
                Some(c @ b'0'..=b'9') => c - b'0' + 52,
                Some(b'-') => 62,
                Some(b'_') => 63,
                Some(_) => return None,
            };
            n = n << 6 | u32::from(value);
        }
        let three = n.to_be_bytes();
        let (now, rest) = three[1..].split_at(part.len() - 1);
        if rest.iter().any(|b| *b != 0) {
            return None;
        }
        bytes.extend(now);
    }
    Some(bytes)
}

/// Unicode's format, private use, and line and paragraph separator characters, first and last of each run.
const HIDDEN: &[(char, char)] = &[
    ('\u{ad}', '\u{ad}'),
    ('\u{600}', '\u{605}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{6dd}', '\u{6dd}'),
    ('\u{70f}', '\u{70f}'),
    ('\u{890}', '\u{891}'),
    ('\u{8e2}', '\u{8e2}'),
    ('\u{180e}', '\u{180e}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{2028}', '\u{202e}'),
    ('\u{2060}', '\u{2064}'),
    ('\u{2066}', '\u{206f}'),
    ('\u{e000}', '\u{f8ff}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{fff9}', '\u{fffb}'),
    ('\u{110bd}', '\u{110bd}'),
    ('\u{110cd}', '\u{110cd}'),
    ('\u{13430}', '\u{1343f}'),
    ('\u{1bca0}', '\u{1bca3}'),
    ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0001}', '\u{e0001}'),
    ('\u{e0020}', '\u{e007f}'),
    ('\u{f0000}', '\u{ffffd}'),
    ('\u{100000}', '\u{10fffd}'),
];

/// Text from the other PC, decoded and made safe to show.
pub fn words(encoded: &str, most: usize) -> String {
    from64(encoded).map(|b| clean(&String::from_utf8_lossy(&b), most)).unwrap_or_default()
}

/// Drops invisible characters and cuts the text to `most` characters.
pub fn clean(raw: &str, most: usize) -> String {
    let hidden = |c: &char| c.is_control() || HIDDEN.iter().any(|(first, last)| (first..=last).contains(&c));
    raw.chars().filter(|c| !hidden(c)).take(most).collect::<String>().trim().to_owned()
}

pub(crate) fn keyed(key: &[u8]) -> HmacSha256 {
    HmacSha256::new_from_slice(key).expect("HMAC takes keys of any length")
}

pub(crate) fn sign(key: &[u8], message: &str) -> [u8; 32] {
    keyed(key).chain_update(message).finalize().into_bytes().into()
}

/// Compares in constant time.
pub(crate) fn signed(key: &[u8], message: &str, encoded: &str) -> bool {
    from64(encoded).is_some_and(|tag| keyed(key).chain_update(message).verify_slice(&tag).is_ok())
}

pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system has no random numbers");
    bytes
}

pub const TOKEN_LENGTH: usize = 22;

/// A name nobody can guess.
pub fn token() -> String {
    to64(&random::<16>())
}

pub(crate) fn pick(alphabet: &str, count: usize) -> String {
    let letters = alphabet.as_bytes();
    // Bytes past the last whole multiple would make some letters likelier.
    let limit = 256 - 256 % letters.len();
    let mut text = String::with_capacity(count);
    while text.len() < count {
        let [byte] = random::<1>();
        if usize::from(byte) < limit {
            text.push(letters[usize::from(byte) % letters.len()].into());
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_drops_invisible_characters_and_cuts() {
        assert_eq!(clean(" a\u{202e}b\u{0}\nc\u{200b} ", 24), "abc");
        assert_eq!(clean("żółw 🐈 cat", 6), "żółw 🐈");
    }

    #[test]
    fn base64_matches_the_standard() {
        // From RFC 4648, without padding.
        for (plain, coded) in
            [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("foob", "Zm9vYg"), ("fooba", "Zm9vYmE"), ("foobar", "Zm9vYmFy")]
        {
            assert_eq!(to64(plain.as_bytes()), coded);
            assert_eq!(from64(coded).unwrap(), plain.as_bytes());
        }
        assert_eq!(to64(&[0xfb, 0xff, 0xfe]), "-__-");
        let all: Vec<u8> = (0..=255).collect();
        for from in 0..4 {
            assert_eq!(from64(&to64(&all[from..])).unwrap(), all[from..]);
        }
        for bad in ["Z", "Zg==", "Zh", "Zm9", "Zm+v", "Zm/v", "Zm 9", "Zm9vZ", "é"] {
            assert_eq!(from64(bad), None, "{bad}");
        }
    }

    #[test]
    fn words_survive_bad_input() {
        assert_eq!(words("not base64!", 10), "");
        assert_eq!(words(&to64("Zoë".as_bytes()), 10), "Zoë");
    }

    #[test]
    fn signed_refuses_short_and_changed_tags() {
        let tag = sign(b"key", "text");
        assert!(signed(b"key", "text", &to64(&tag)));
        assert!(!signed(b"key", "other", &to64(&tag)));
        assert!(!signed(b"key", "text", &to64(&tag[..16])));
        assert!(!signed(b"key", "text", ""));
    }
}
