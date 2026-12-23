//! The signed history. Each entry carries the fingerprint of the one before it and a signature, so
//! an entry that is changed, removed or slipped in later no longer fits.

use crate::db::{all, now, one, run};
use crate::error::{Fail, Result};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;
use talo_engine::package::hex;

/// Who did something: a person, and the assistant they did it through, if any.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Actor {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub seq: i64,
    pub at: i64,
    pub actor: String,
    pub name: String,
    pub via: Option<String>,
    pub action: String,
    pub file: Option<String>,
    pub detail: Value,
    pub previous: String,
    pub hash: String,
    pub signature: String,
}

impl Entry {
    fn fingerprint(&self) -> String {
        // A list has one way to be written, so the fingerprint does not depend on field order.
        let body =
            serde_json::json!([self.seq, self.at, self.actor, self.name, self.via, self.action, self.file, self.detail, self.previous]);
        hex(&Sha256::digest(body.to_string()))
    }
    pub fn read(r: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
        let detail: String = r.get("detail")?;
        Ok(Entry {
            seq: r.get("seq")?,
            at: r.get("at")?,
            actor: r.get("actor")?,
            name: r.get("name")?,
            via: r.get("via")?,
            action: r.get("action")?,
            file: r.get("file")?,
            detail: serde_json::from_str(&detail).unwrap_or(Value::Null),
            previous: r.get("previous")?,
            hash: r.get("hash")?,
            signature: r.get("signature")?,
        })
    }
}

/// Reads the signing key, or makes one the first time.
pub fn load_key(path: &Path) -> Result<SigningKey> {
    if let Ok(bytes) = std::fs::read(path) {
        let bytes: [u8; 32] =
            bytes.try_into().map_err(|_| Fail::invalid(format!("{} is damaged. Restore it from a backup.", path.display())))?;
        return Ok(SigningKey::from_bytes(&bytes));
    }
    let bytes: [u8; 32] = rand::random();
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    std::io::Write::write_all(&mut open.open(path)?, &bytes)?;
    Ok(SigningKey::from_bytes(&bytes))
}

pub fn public(key: &SigningKey) -> String {
    B64.encode(key.verifying_key().as_bytes())
}

pub fn head(db: &Connection) -> Result<(i64, String)> {
    Ok(one(db, "SELECT seq, hash FROM record ORDER BY seq DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))?.unwrap_or((0, String::new())))
}

/// Adds an entry. Call it in the same transaction as the thing it records.
pub fn add(db: &Connection, key: &SigningKey, who: &Actor, action: &str, file: Option<&str>, detail: Value) -> Result<()> {
    let (seq, previous) = head(db)?;
    let mut e = Entry {
        seq: seq + 1,
        at: now(),
        actor: who.id.clone(),
        name: who.name.clone(),
        via: who.via.clone(),
        action: action.into(),
        file: file.map(Into::into),
        detail,
        previous,
        hash: String::new(),
        signature: String::new(),
    };
    e.hash = e.fingerprint();
    e.signature = B64.encode(key.sign(e.hash.as_bytes()).to_bytes());
    run(
        db,
        "INSERT INTO record VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        (e.seq, e.at, &e.actor, &e.name, &e.via, &e.action, &e.file, e.detail.to_string(), &e.previous, &e.hash, &e.signature),
    )
    .map(drop)
}

/// Checks a run of entries. Returns how many are sound, or a sentence about the first that is not.
pub fn verify(entries: impl Iterator<Item = Entry>, public_key: &str) -> std::result::Result<usize, String> {
    let key = B64
        .decode(public_key)
        .ok()
        .and_then(|b| b.try_into().ok())
        .and_then(|b| VerifyingKey::from_bytes(&b).ok())
        .ok_or("The public key is not valid")?;
    let (mut previous, mut n) = (None::<(i64, String)>, 0);
    for e in entries {
        let (seq, hash) = previous.unwrap_or((e.seq - 1, e.previous.clone()));
        if n == 0 && e.seq == 1 && !e.previous.is_empty() {
            return Err("The first entry does not start the history".into());
        }
        if e.seq != seq + 1 || e.previous != hash {
            return Err(format!("Entries are missing or out of order at number {}", seq + 1));
        }
        if e.fingerprint() != e.hash {
            return Err(format!("Entry {} was changed after it was written", e.seq));
        }
        let signature = B64
            .decode(&e.signature)
            .ok()
            .and_then(|s| Signature::from_slice(&s).ok())
            .ok_or(format!("Entry {} has no valid signature", e.seq))?;
        key.verify(e.hash.as_bytes(), &signature).map_err(|_| format!("Entry {} was not signed by this TALO", e.seq))?;
        previous = Some((e.seq, e.hash));
        n += 1;
    }
    Ok(n)
}

pub fn entries(db: &Connection, file: Option<&str>, before: i64, limit: i64) -> Result<Vec<Entry>> {
    all(
        db,
        "SELECT * FROM record WHERE (?1 IS NULL OR file = ?1) AND seq < ?2 ORDER BY seq DESC LIMIT ?3",
        (file, before, limit),
        Entry::read,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_change_to_the_history_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::open(&dir.path().join("t.db")).unwrap();
        let key = load_key(&dir.path().join("key")).unwrap();
        assert_eq!(load_key(&dir.path().join("key")).unwrap().to_bytes(), key.to_bytes());
        let who = Actor { id: "u1".into(), name: "Maya".into(), via: None };
        for i in 0..5 {
            add(&db, &key, &who, "edited", Some("f1"), serde_json::json!({"n": i, "text": "caf\u{e9}"})).unwrap();
        }
        let read = || all(&db, "SELECT * FROM record ORDER BY seq", [], Entry::read).unwrap();
        let check = |e: Vec<Entry>| verify(e.into_iter(), &public(&key));
        assert_eq!(check(read()), Ok(5));
        // A part of the history can be checked on its own.
        assert_eq!(check(read().split_off(2)), Ok(3));
        let mut e = read();
        e[2].detail = serde_json::json!({"n": 99});
        assert!(check(e).unwrap_err().contains("Entry 3 was changed"));
        let mut e = read();
        e.remove(1);
        assert!(check(e).unwrap_err().contains("missing"));
        let other = SigningKey::from_bytes(&[7; 32]);
        let mut e = read();
        e[4].name = "Someone else".into();
        e[4].hash = e[4].fingerprint();
        e[4].signature = B64.encode(other.sign(e[4].hash.as_bytes()).to_bytes());
        assert!(check(e).unwrap_err().contains("not signed by this TALO"));
    }
}
