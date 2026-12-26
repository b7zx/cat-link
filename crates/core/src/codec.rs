use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use unicode_general_category::{GeneralCategory as Kind, get_general_category};

pub(crate) type HmacSha256 = Hmac<Sha256>;

pub fn to64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn from64(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

/// Text from the other PC, decoded and made safe to show.
pub fn words(encoded: &str, most: usize) -> String {
    from64(encoded).map(|b| clean(&String::from_utf8_lossy(&b), most)).unwrap_or_default()
}

/// Drops invisible characters and cuts the text to `most` characters.
pub fn clean(raw: &str, most: usize) -> String {
    let hidden = |c: &char| {
        matches!(get_general_category(*c), Kind::Control | Kind::Format | Kind::PrivateUse | Kind::LineSeparator | Kind::ParagraphSeparator)
    };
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
