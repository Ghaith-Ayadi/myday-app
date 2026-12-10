//! Sync without a Myday server (spec section 11, Q47, Q77, Q78). Each device writes append-only
//! change files, encrypted with a key only your devices have. The same files go to your own cloud
//! folder (iCloud Drive) and directly to your other devices over Wi-Fi; duplicates from two paths
//! are ignored by change id. Last writer wins for edits, rules and settings.
//!
//! The key is shared by QR code when pairing; the 24-word recovery phrase restores it.

use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const MAGIC: &[u8] = b"MYDAY1";
const QR_PREFIX: &str = "myday-pair:1:";

#[derive(Clone, PartialEq, Eq)]
pub struct SyncKey([u8; 32]);

impl std::fmt::Debug for SyncKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SyncKey({})", self.fingerprint())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SyncError {
    BadPhrase,
    BadQr,
    BadFile,
    /// The file was made with another key (another person's devices, or a reset).
    WrongKey,
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            SyncError::BadPhrase => "That recovery phrase is not valid",
            SyncError::BadQr => "That is not a Myday pairing code",
            SyncError::BadFile => "A change file is damaged",
            SyncError::WrongKey => "A change file was made with another key",
        };
        f.write_str(s)
    }
}

impl std::error::Error for SyncError {}

impl SyncKey {
    pub fn generate() -> SyncKey {
        let mut k = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut k);
        SyncKey(k)
    }

    pub fn from_bytes(b: [u8; 32]) -> SyncKey {
        SyncKey(b)
    }

    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The 24-word recovery phrase (BIP-39 English words).
    pub fn phrase(&self) -> String {
        bip39::Mnemonic::from_entropy(&self.0).expect("32 bytes is valid entropy").to_string()
    }

    pub fn from_phrase(phrase: &str) -> Result<SyncKey, SyncError> {
        let normalized = phrase.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let m = bip39::Mnemonic::parse_normalized(&normalized).map_err(|_| SyncError::BadPhrase)?;
        let e = m.to_entropy();
        let k: [u8; 32] = e.try_into().map_err(|_| SyncError::BadPhrase)?;
        Ok(SyncKey(k))
    }

    /// What the pairing QR code holds: the key and the name of the device showing it.
    pub fn qr_payload(&self, device_name: &str) -> String {
        let b = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        format!("{QR_PREFIX}{}:{}", b.encode(self.0), b.encode(device_name.as_bytes()))
    }

    pub fn from_qr(payload: &str) -> Result<(SyncKey, String), SyncError> {
        let rest = payload.trim().strip_prefix(QR_PREFIX).ok_or(SyncError::BadQr)?;
        let (k, n) = rest.split_once(':').ok_or(SyncError::BadQr)?;
        let b = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let key: [u8; 32] = b.decode(k).map_err(|_| SyncError::BadQr)?.try_into().map_err(|_| SyncError::BadQr)?;
        let name = String::from_utf8(b.decode(n).map_err(|_| SyncError::BadQr)?).map_err(|_| SyncError::BadQr)?;
        Ok((SyncKey(key), name))
    }

    /// A short, safe-to-show id for the key, so two devices can confirm they share it.
    pub fn fingerprint(&self) -> String {
        let h = Sha256::digest([b"myday-fingerprint".as_slice(), &self.0].concat());
        h[..4].iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("")
    }

    /// Proof, for one request on the local network, that the sender holds this key:
    /// `<device>.<unix ms>.<hmac>`. The receiver checks it with `check_lan_proof` before it says
    /// anything about its files. The key itself is never sent.
    pub fn lan_proof(&self, device: &str, method: &str, path: &str, at_ms: i64) -> String {
        format!("{device}.{at_ms}.{}", self.lan_mac(device, method, path, at_ms))
    }

    /// The device a proof names, when the proof was made with this key for this request within the
    /// last ten minutes (clocks on two devices differ a little). None otherwise.
    pub fn check_lan_proof(&self, proof: &str, method: &str, path: &str, now_ms: i64) -> Option<String> {
        let mut parts = proof.trim().rsplitn(3, '.');
        let (mac, at, device) = (parts.next()?, parts.next()?.parse::<i64>().ok()?, parts.next()?);
        if device.is_empty() || device.len() > 64 || !device.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return None;
        }
        if (now_ms - at).abs() > 10 * 60_000 {
            return None;
        }
        let want = self.lan_mac(device, method, path, at);
        let same = mac.len() == want.len() && mac.bytes().zip(want.bytes()).fold(0u8, |d, (a, b)| d | (a ^ b)) == 0;
        same.then(|| device.to_string())
    }

    fn lan_mac(&self, device: &str, method: &str, path: &str, at_ms: i64) -> String {
        // A key of its own for this purpose, derived from the sync key.
        let auth = Sha256::digest([b"myday-lan-auth".as_slice(), &self.0].concat());
        hmac_sha256(&auth, format!("{method}\n{path}\n{at_ms}\n{device}").as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The id other devices use to find this sync group on the network, without the key.
    pub fn group_id(&self) -> String {
        let h = Sha256::digest([b"myday-group".as_slice(), &self.0].concat());
        h[..8].iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// HMAC-SHA256 (RFC 2104), from the SHA-256 this crate already has.
fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let (mut inner, mut outer) = ([0x36u8; 64], [0x5cu8; 64]);
    for i in 0..64 {
        inner[i] ^= k[i];
        outer[i] ^= k[i];
    }
    let first = Sha256::digest([&inner[..], msg].concat());
    Sha256::digest([&outer[..], &first[..]].concat()).into()
}

/// One change. `kind`: event | fix | override | rule | setting | ai_label | delete.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub id: String,
    pub device_id: String,
    /// Unix ms when the change was made; the later one wins for the same `target`.
    pub at: i64,
    pub kind: String,
    /// What the change is about, for last-writer-wins (a rule id, a setting key).
    #[serde(default)]
    pub target: Option<String>,
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeFile {
    pub v: u32,
    pub device_id: String,
    pub seq: u64,
    pub created: i64,
    pub changes: Vec<Change>,
}

impl ChangeFile {
    /// `<device>-<seq>.myday`, so a folder listing says what is new.
    pub fn file_name(&self) -> String {
        file_name(&self.device_id, self.seq)
    }
}

pub fn file_name(device_id: &str, seq: u64) -> String {
    format!("{device_id}-{seq:010}.myday")
}

/// Reads (device, seq) back from a file name.
pub fn parse_file_name(name: &str) -> Option<(String, u64)> {
    let stem = name.strip_suffix(".myday")?;
    let (device, seq) = stem.rsplit_once('-')?;
    Some((device.to_string(), seq.parse().ok()?))
}

/// Whether `name` is a change file's name and nothing else: `<device>-<seq>.myday` made of letters,
/// digits, dashes and underscores. A name that arrives from another device (or from anything on the
/// network claiming to be one) is joined to a folder path, so it must not be able to leave that
/// folder: no separators, no `..`, no leading dot.
pub fn safe_file_name(name: &str) -> bool {
    name.len() <= 120
        && !name.starts_with('.')
        && name.strip_suffix(".myday").is_some_and(|stem| !stem.is_empty() && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        && parse_file_name(name).is_some()
}

pub fn encrypt(key: &SyncKey, file: &ChangeFile) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new(key.0.as_slice().into());
    let mut nonce = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut nonce);
    let plain = serde_json::to_vec(file).expect("change files serialize");
    let name = file.file_name();
    let ct = cipher.encrypt(XNonce::from_slice(&nonce), Payload { msg: &plain, aad: name.as_bytes() }).expect("encryption does not fail");
    [MAGIC, &nonce, &ct].concat()
}

/// Decrypts a file; `name` must be the name it was stored under (it is authenticated).
pub fn decrypt(key: &SyncKey, name: &str, bytes: &[u8]) -> Result<ChangeFile, SyncError> {
    if bytes.len() < MAGIC.len() + 24 + 16 || &bytes[..MAGIC.len()] != MAGIC {
        return Err(SyncError::BadFile);
    }
    let nonce = &bytes[MAGIC.len()..MAGIC.len() + 24];
    let ct = &bytes[MAGIC.len() + 24..];
    let cipher = XChaCha20Poly1305::new(key.0.as_slice().into());
    let plain = cipher.decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad: name.as_bytes() }).map_err(|_| SyncError::WrongKey)?;
    serde_json::from_slice(&plain).map_err(|_| SyncError::BadFile)
}

/// A new unique id for a change or event.
pub fn new_id() -> String {
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Of several changes to the same target, the latest wins; changes without a target all apply.
/// Changes already seen (by id) are dropped.
pub fn to_apply(seen: &dyn Fn(&str) -> bool, mut changes: Vec<Change>) -> Vec<Change> {
    changes.retain(|c| !seen(&c.id));
    changes.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    let mut out: Vec<Change> = Vec::new();
    for c in changes {
        if let Some(t) = &c.target {
            out.retain(|o| !(o.kind == c.kind && o.target.as_ref() == Some(t)));
        }
        if !out.iter().any(|o| o.id == c.id) {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(id: &str, at: i64, target: Option<&str>) -> Change {
        Change { id: id.into(), device_id: "mac".into(), at, kind: "setting".into(), target: target.map(Into::into), data: serde_json::json!({"v": at}) }
    }

    #[test]
    fn round_trip_and_wrong_key() {
        let k = SyncKey::generate();
        let f = ChangeFile { v: 1, device_id: "mac-1".into(), seq: 7, created: 1, changes: vec![change("a", 1, None)] };
        let bytes = encrypt(&k, &f);
        assert_eq!(decrypt(&k, &f.file_name(), &bytes).unwrap(), f);
        assert_eq!(decrypt(&SyncKey::generate(), &f.file_name(), &bytes), Err(SyncError::WrongKey));
        // A renamed file does not decrypt: names are authenticated.
        assert_eq!(decrypt(&k, "mac-1-0000000008.myday", &bytes), Err(SyncError::WrongKey));
        assert_eq!(parse_file_name(&f.file_name()), Some(("mac-1".into(), 7)));
    }

    #[test]
    fn hmac_matches_the_published_test_vectors() {
        let hex = |b: [u8; 32]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        // RFC 4231, test cases 1, 2 and 6 (a key longer than the block).
        assert_eq!(hex(hmac_sha256(&[0x0b; 20], b"Hi There")), "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7");
        assert_eq!(hex(hmac_sha256(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        assert_eq!(hex(hmac_sha256(&[0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First")), "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54");
    }

    #[test]
    fn a_lan_proof_holds_for_one_request_one_key_and_ten_minutes() {
        let (k, other) = (SyncKey::generate(), SyncKey::generate());
        let now = 1_800_000_000_000;
        let p = k.lan_proof("iphone-0a1b2c3d4e5f", "GET", "/files", now);
        assert_eq!(k.check_lan_proof(&p, "GET", "/files", now + 30_000).as_deref(), Some("iphone-0a1b2c3d4e5f"));
        // Another key, another request, another device name, or too old: refused.
        assert_eq!(other.check_lan_proof(&p, "GET", "/files", now), None);
        assert_eq!(k.check_lan_proof(&p, "GET", "/files/x-0000000001.myday", now), None);
        assert_eq!(k.check_lan_proof(&p, "PUT", "/files", now), None);
        assert_eq!(k.check_lan_proof(&p.replace("iphone-0a", "iphone-0b"), "GET", "/files", now), None);
        assert_eq!(k.check_lan_proof(&p, "GET", "/files", now + 11 * 60_000), None);
        for junk in ["", "a.b", "dev.notanumber.abc", "../x.1.abc", ".1.abc"] {
            assert_eq!(k.check_lan_proof(junk, "GET", "/files", now), None, "{junk}");
        }
    }

    #[test]
    fn only_plain_change_file_names_are_safe() {
        assert!(safe_file_name("mac-1a2b3c4d5e6f-0000000007.myday"));
        assert!(safe_file_name(&file_name("iphone-0a1b2c3d4e5f", 12)));
        for bad in ["../../x-0000000001.myday", "/tmp/x-1.myday", "a/b-1.myday", "a\\b-1.myday", ".hidden-1.myday", "..-1.myday", "mac-1.myday.tmp", "mac-x.myday", "mac 1-2.myday", ""] {
            assert!(!safe_file_name(bad), "{bad}");
        }
    }

    #[test]
    fn phrase_and_qr_restore_the_key() {
        let k = SyncKey::generate();
        assert_eq!(k.phrase().split(' ').count(), 24);
        assert_eq!(SyncKey::from_phrase(&k.phrase().to_uppercase()).unwrap(), k);
        assert_eq!(SyncKey::from_phrase("not a phrase"), Err(SyncError::BadPhrase));
        let (k2, name) = SyncKey::from_qr(&k.qr_payload("Ayadi's MacBook")).unwrap();
        assert_eq!((k2, name.as_str()), (k.clone(), "Ayadi's MacBook"));
        assert_eq!(k.fingerprint().len(), 8);
    }

    #[test]
    fn duplicates_are_ignored_and_last_writer_wins() {
        let seen = |id: &str| id == "old";
        let out = to_apply(&seen, vec![change("old", 0, None), change("b", 5, Some("theme")), change("a", 3, Some("theme")), change("c", 1, None), change("c", 1, None)]);
        let ids: Vec<&str> = out.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "b"]);
    }
}
