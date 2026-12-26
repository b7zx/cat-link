# Dependencies

Every outside crate is code we have to trust and keep updated, so there are as few as possible.

## Rules

- A new crate needs a reason in this file. If the job is small and not about security, we write it ourselves.
- We don't write our own encryption. Mistakes there go unnoticed, and reviewed code gets fixed when a problem is found.
- Features we don't use are switched off.
- `Cargo.lock` is committed. Before each release, check it against the [OSV database](https://osv.dev) or with `cargo audit`.
- No crate can be proven safe for good. What counts is that we hear about problems and can update quickly.

## What we use

| Crate | Why |
| --- | --- |
| `aes` | Encrypts messages |
| `sha2`, `hmac` | Sign messages and derive keys |
| `pbkdf2` | Makes the key from the invite's password |
| `getrandom` | Random numbers from the system |
| `serde_json` | Talks to Chromium |
| `windows`, `windows-core` | Only on Windows: capture, sound, input and windows. Made by Microsoft from their own descriptions of Windows, so the compiler checks every call. The alternative is writing hundreds of declarations by hand, where one wrong number corrupts memory. |

They bring some smaller crates with them. `cargo tree` shows all of them.

On Windows, Cat Link uses Edge, which every PC has, or Chrome. On Linux it uses the installed Chromium, Chrome, Brave, Edge or Vivaldi.

The browser does the video, sound and connection. It is by far the largest thing we rely on, and it gets its own updates.

## Quantum computers

**Our own messages** (input and control) use AES-256 and HMAC-SHA256 with a key made from the invite. There is no public-key exchange in them, which is what quantum computers are expected to break. The known quantum attack on the rest only speeds up guessing. An invite's password has about 119 bits, and each guess costs 200,000 rounds of PBKDF2.

The invite is the only secret. Anyone who gets hold of it and has recorded the traffic can read these messages later, with or without a quantum computer.

**Video and sound** are encrypted by the browser. Chromium 154 connecting to itself chose X25519MLKEM768, which is quantum-safe (measured on 2026-12-26). Both PCs need a browser that supports it, otherwise they may fall back to a classical exchange. Cat Link doesn't check this yet.

Changing our message format breaks playing with version 2.3, so a new one needs a new version number in the greeting.
