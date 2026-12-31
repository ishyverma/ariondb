//! Encryption and the keyring.
//!
//! ```text
//! passphrase --Argon2id--> master key --unlocks--> KEYS file --holds--> one random key per scope
//! ```
//! Every record is sealed with its scope's key *before* it reaches the storage engine,
//! so the log, the tables and any copy of them contain only ciphertext. Destroying one
//! 32-byte scope key therefore makes all of that scope's data unreadable at once.
use crate::engine::atomic_write;
use crate::error::{corrupt, Error, Result};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const MAGIC: &[u8; 8] = b"ARIONKY1";
const NONCE: usize = 24;

pub(crate) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|e| Error::Io(std::io::Error::other(e.to_string())))?;
    Ok(b)
}

#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub(crate) struct Key([u8; 32]);

impl Key {
    pub fn generate() -> Result<Key> {
        Ok(Key(random()?))
    }
    /// `context` is authenticated but not stored: ciphertext moved to another record
    /// key will not decrypt.
    pub fn seal(&self, context: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
        let nonce = random::<NONCE>()?;
        let ct = XChaCha20Poly1305::new((&self.0).into())
            .encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad: context })
            .map_err(|_| corrupt("encryption failed"))?;
        let mut out = Vec::with_capacity(NONCE + ct.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        Ok(out)
    }
    pub fn open(&self, context: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        if sealed.len() < NONCE {
            return Err(corrupt("encrypted record is too short"));
        }
        let (nonce, ct) = sealed.split_at(NONCE);
        XChaCha20Poly1305::new((&self.0).into())
            .decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad: context })
            .map(Zeroizing::new)
            .map_err(|_| corrupt("record failed authentication"))
    }
    pub fn mac(&self, data: &[u8]) -> blake3::Hash {
        blake3::keyed_hash(&self.0, data)
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct ScopeKey {
    pub id: u64,
    pub key: Key,
}

#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct Contents {
    pub scopes: BTreeMap<String, ScopeKey>,
    pub next_scope: u64,
    pub audit_key: Key,
    /// (entries, hash of the last one) when the keyring was last saved. Lets us notice
    /// an audit log that was cut short.
    pub audit_head: (u64, [u8; 32]),
}

pub(crate) struct Keyring {
    path: PathBuf,
    salt: [u8; 16],
    master: Key,
    pub contents: Contents,
}

fn derive(passphrase: &str, salt: &[u8]) -> Result<Key> {
    let mut k = [0; 32];
    argon2::Argon2::default()
        .hash_password_into(passphrase.as_bytes(), salt, &mut k)
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let key = Key(k);
    k.zeroize();
    Ok(key)
}

impl Keyring {
    pub fn open(dir: &Path, passphrase: &str) -> Result<Keyring> {
        let path = dir.join("KEYS");
        let raw = match std::fs::read(&path) {
            Ok(r) => r,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if dir.join("MANIFEST").exists() {
                    return Err(corrupt("KEYS file is missing"));
                }
                let salt = random()?;
                let contents =
                    Contents { scopes: BTreeMap::new(), next_scope: 1, audit_key: Key::generate()?, audit_head: (0, [0; 32]) };
                let mut k = Keyring { path, salt, master: derive(passphrase, &salt)?, contents };
                k.save()?;
                return Ok(k);
            }
            Err(e) => return Err(e.into()),
        };
        if raw.len() < 24 || &raw[..8] != MAGIC {
            return Err(corrupt("KEYS file is damaged"));
        }
        let salt: [u8; 16] = raw[8..24].try_into().unwrap();
        let master = derive(passphrase, &salt)?;
        let plain = master.open(&raw[..24], &raw[24..]).map_err(|_| Error::WrongKey)?;
        let contents = postcard::from_bytes(&plain).map_err(|_| corrupt("KEYS cannot be decoded"))?;
        Ok(Keyring { path, salt, master, contents })
    }

    pub fn save(&mut self) -> Result<()> {
        let plain = Zeroizing::new(postcard::to_allocvec(&self.contents).map_err(|e| corrupt(e.to_string()))?);
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&self.salt);
        let sealed = self.master.seal(&out, &plain)?;
        out.extend_from_slice(&sealed);
        atomic_write(&self.path, &out)
    }

    /// Changes the keyring on disk first; memory only follows if that worked.
    pub fn update<T>(&mut self, f: impl FnOnce(&mut Contents) -> T) -> Result<T> {
        let before = self.contents.clone();
        let out = f(&mut self.contents);
        if let Err(e) = self.save() {
            self.contents = before;
            // The new file may already be in place if only the final directory sync
            // failed, so try to put the old one back.
            let _ = self.save();
            return Err(e);
        }
        Ok(out)
    }
}
