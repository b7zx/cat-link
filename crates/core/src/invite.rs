use crate::codec;

const ID_LETTERS: &str = "abcdefghjkmnpqrstuvwxyz23456789";
const PASSWORD_LETTERS: &str = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
pub const ID_LENGTH: usize = 12;
pub const PASSWORD_LENGTH: usize = 24;

#[derive(Clone)]
pub struct Invite {
    pub id: String,
    pub password: String,
    /// What VDO.Ninja gets. It says nothing about `key`.
    pub vdo_password: String,
    pub(crate) key: [u8; 32],
}

impl Invite {
    pub fn create() -> Self {
        Self::new(&codec::pick(ID_LETTERS, ID_LENGTH), &codec::pick(PASSWORD_LETTERS, PASSWORD_LENGTH))
    }

    /// Slow on purpose, so keep it off the interface thread.
    pub fn new(id: &str, password: &str) -> Self {
        let mut bits = [0; 64];
        pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), format!("catlink 1\n{id}").as_bytes(), 200_000, &mut bits);
        let mut key = [0; 32];
        key.copy_from_slice(&bits[32..]);
        let vdo_password = bits[..16].iter().map(|b| format!("{b:02x}")).collect();
        Self { id: id.to_owned(), password: password.to_owned(), vdo_password, key }
    }

    pub fn spaced(&self) -> String {
        space(&self.password)
    }
}

fn only(text: impl Iterator<Item = char>, letters: &str) -> String {
    text.filter(|c| letters.contains(*c)).collect()
}

pub fn clean_id(typed: &str) -> String {
    only(typed.chars().map(|c| c.to_ascii_lowercase()), ID_LETTERS)
}

pub fn clean_password(typed: &str) -> String {
    only(typed.chars().map(|c| c.to_ascii_uppercase()), PASSWORD_LETTERS)
}

pub fn space(password: &str) -> String {
    let letters: Vec<char> = password.chars().collect();
    letters.chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}

/// Finds the ID and password in a pasted invite.
pub fn read(text: &str) -> Option<(String, String)> {
    let (mut id, mut password) = (None, None);
    for (name, value) in text.lines().filter_map(|l| l.split_once(':')) {
        let name = name.trim().to_ascii_lowercase();
        if name.ends_with("stream id") {
            id = Some(clean_id(value));
        } else if name.ends_with("password") {
            password = Some(clean_password(value));
        }
    }
    Some((id?, password?)).filter(|(i, p)| i.len() == ID_LENGTH && p.len() == PASSWORD_LENGTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn created_invites_can_be_read_back() {
        let v = Invite::create();
        let text = format!("Join me!\nStream ID: {}\r\nPassword: {}\n", v.id, v.spaced());
        assert_eq!(read(&text), Some((v.id, v.password)));
    }

    #[test]
    fn incomplete_invites_are_refused() {
        assert_eq!(read(""), None);
        assert_eq!(read("Stream ID: abcdefghjkmn"), None);
        assert_eq!(read("Stream ID: abc\nPassword: ABCD"), None);
    }
}
