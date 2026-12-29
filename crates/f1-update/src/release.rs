//! The signed manifest of a release, and the keys that sign and check it.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const APP: &str = "jjab-f1";
pub const MANIFEST: &str = "manifest.json";
pub const SIGNATURE: &str = "manifest.sig";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub app: String,
    pub version: String,
    pub files: Vec<File>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct File {
    pub platform: String,
    pub name: String,
    pub size: u64,
    /// Lower-case hex.
    pub sha256: String,
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim().as_bytes();
    if text.len() != 2 * N {
        return None;
    }
    let mut out = [0; N];
    for (o, pair) in out.iter_mut().zip(text.chunks(2)) {
        let digit = |c: u8| (c as char).to_digit(16);
        *o = (digit(pair[0])? * 16 + digit(pair[1])?) as u8;
    }
    Some(out)
}

/// The key in the text of `release-key.pub`; lines starting with `#` are notes.
pub fn public_key(text: &str) -> Option<[u8; 32]> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))?;
    let key = unhex::<32>(line)?;
    VerifyingKey::from_bytes(&key).ok()?;
    Some(key)
}

/// Whether `signature` (hex) signs exactly `manifest` under `key`.
pub fn verify(key: &[u8; 32], manifest: &[u8], signature: &str) -> bool {
    let (Ok(key), Some(signature)) = (VerifyingKey::from_bytes(key), unhex::<64>(signature)) else {
        return false;
    };
    key.verify_strict(manifest, &Signature::from_bytes(&signature))
        .is_ok()
}

/// A new key pair: private and public, in hex.
pub fn generate() -> Result<(String, String), String> {
    let mut seed = [0; 32];
    getrandom::getrandom(&mut seed).map_err(|e| format!("no randomness: {e}"))?;
    let key = SigningKey::from_bytes(&seed);
    Ok((hex(&seed), hex(&key.verifying_key().to_bytes())))
}

/// The signature of `manifest` and the public key that checks it.
pub fn sign(private: &str, manifest: &[u8]) -> Result<(String, [u8; 32]), String> {
    let seed = unhex::<32>(private).ok_or("the private key must be 64 hex digits")?;
    let key = SigningKey::from_bytes(&seed);
    Ok((
        hex(&key.sign(manifest).to_bytes()),
        key.verifying_key().to_bytes(),
    ))
}

/// The manifest entry of a file's contents.
pub fn entry(platform: &str, name: &str, data: &[u8]) -> File {
    File {
        platform: platform.into(),
        name: name.into(),
        size: data.len() as u64,
        sha256: hex(&Sha256::digest(data)),
    }
}
