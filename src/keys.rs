//! The API keys and tokens, kept as one entry of the OS credential store.
//!
//! The OS asks the user before an application reads a Keychain entry another build of it
//! wrote, once per entry. With every key in an entry of its own that was one question per key;
//! with one entry for all of them it is one question, and the entry is read once per run.
//! The entry holds a JSON object: the old service name of each key and the key.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use rune::credentials::Credentials as Store;

/// The one entry that holds every key.
pub const VAULT: &str = "app.cedarhub.keys";
const ACCOUNT: &str = "CedarHub";

/// The entries older versions kept, one per key. They are read once, when there is no vault
/// yet, and are left as they are afterwards.
pub const LEGACY: [&str; 5] = [
    "app.cedarhub.openai.api-key",
    "app.cedarhub.anthropic.api-key",
    crate::leonardo::SERVICE,
    crate::generate::ELEVENLABS_SERVICE,
    crate::telegram::SERVICE,
];

/// One stored key.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn secret(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// The keys of CedarHub. Clones share one store and one copy of the keys in memory.
#[derive(Clone)]
pub struct Credentials {
    store: Store,
    /// The vault as read; `None` until the first use.
    held: Arc<Mutex<Option<BTreeMap<String, String>>>>,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credentials(..)")
    }
}

impl Credentials {
    /// The credential store of the OS (macOS: the Keychain).
    pub fn system() -> Credentials {
        Credentials { store: Store::system(), held: Arc::default() }
    }

    /// A store in memory, for tests and headless runs.
    pub fn memory() -> Credentials {
        Credentials { store: Store::memory(), held: Arc::default() }
    }

    /// Over a store that may hold entries already (tests of the move from the old entries).
    pub fn over(store: Store) -> Credentials {
        Credentials { store, held: Arc::default() }
    }

    /// Runs `f` on the keys, reading the vault first when this is the first use. Blocks.
    fn with<T>(&self, f: impl FnOnce(&mut BTreeMap<String, String>) -> Result<T, String>) -> Result<T, String> {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if held.is_none() {
            *held = Some(self.load()?);
        }
        f(held.as_mut().expect("loaded above"))
    }

    fn load(&self) -> Result<BTreeMap<String, String>, String> {
        if let Some(found) = self.store.read(VAULT).map_err(|e| e.to_string())? {
            return serde_json::from_slice(found.secret()).map_err(|_| "The stored keys cannot be read: the entry is damaged.".to_string());
        }
        // No vault yet: take what the old entries hold, once.
        let mut keys = BTreeMap::new();
        for service in LEGACY {
            if let Ok(Some(found)) = self.store.read(service) {
                keys.insert(service.to_string(), String::from_utf8_lossy(found.secret()).into_owned());
            }
        }
        if !keys.is_empty() {
            self.save(&keys)?;
        }
        Ok(keys)
    }

    fn save(&self, keys: &BTreeMap<String, String>) -> Result<(), String> {
        if keys.is_empty() {
            return self.store.delete(VAULT).map_err(|e| e.to_string());
        }
        let text = serde_json::to_vec(keys).map_err(|e| e.to_string())?;
        self.store.write(VAULT, ACCOUNT, &text).map_err(|e| e.to_string())
    }

    /// The key stored under `service`, or `None`. Blocks on the first use; call it off the UI thread.
    pub fn read(&self, service: &str) -> Result<Option<Secret>, String> {
        self.with(|keys| Ok(keys.get(service).cloned().map(Secret)))
    }

    /// Stores `secret` under `service`, replacing what it held. A failed write changes nothing.
    pub fn write(&self, service: &str, _account: &str, secret: &[u8]) -> Result<(), String> {
        let secret = String::from_utf8(secret.to_vec()).map_err(|_| "A key must be text.".to_string())?;
        self.with(|keys| {
            let before = keys.insert(service.to_string(), secret);
            self.save(keys).inspect_err(|_| match before {
                Some(old) => drop(keys.insert(service.to_string(), old)),
                None => drop(keys.remove(service)),
            })
        })
    }

    /// Removes the key stored under `service`, and the entry an older version kept for it.
    pub fn delete(&self, service: &str) -> Result<(), String> {
        self.with(|keys| {
            let Some(old) = keys.remove(service) else { return Ok(()) };
            self.save(keys).inspect_err(|_| drop(keys.insert(service.to_string(), old)))
        })?;
        // The old entry would keep the key the user asked to remove.
        if LEGACY.contains(&service) {
            let _ = self.store.delete(service);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_keys_live_in_one_entry() {
        let store = Store::memory();
        let keys = Credentials::over(store.clone());
        assert!(keys.read(LEGACY[0]).unwrap().is_none());
        assert!(store.read(VAULT).unwrap().is_none(), "nothing is written by reading");
        keys.write(LEGACY[0], "x", b"sk-one").unwrap();
        keys.write(LEGACY[2], "x", b"leo-two").unwrap();
        assert!(store.read(LEGACY[0]).unwrap().is_none(), "no entry per key");
        let vault = store.read(VAULT).unwrap().unwrap();
        let held: BTreeMap<String, String> = serde_json::from_slice(vault.secret()).unwrap();
        assert_eq!(held.len(), 2);
        // Another run reads the same keys from the one entry.
        let again = Credentials::over(store.clone());
        assert_eq!(again.read(LEGACY[2]).unwrap().unwrap().secret(), b"leo-two");
        again.delete(LEGACY[0]).unwrap();
        again.delete(LEGACY[2]).unwrap();
        assert!(store.read(VAULT).unwrap().is_none(), "an empty vault is removed");
    }

    #[test]
    fn old_entries_move_into_the_vault_once() {
        let store = Store::memory();
        store.write(LEGACY[1], "api-key", b"sk-ant-old").unwrap();
        store.write(LEGACY[4], "api-key", b"123:token").unwrap();
        let keys = Credentials::over(store.clone());
        assert_eq!(keys.read(LEGACY[1]).unwrap().unwrap().secret(), b"sk-ant-old");
        assert!(store.read(VAULT).unwrap().is_some());
        assert!(store.read(LEGACY[1]).unwrap().is_some(), "the old entry is left alone");
        // With a vault in place the old entries are not looked at again.
        store.write(LEGACY[0], "api-key", b"sk-late").unwrap();
        assert!(Credentials::over(store.clone()).read(LEGACY[0]).unwrap().is_none());
        // Removing a key removes its old entry too.
        keys.delete(LEGACY[1]).unwrap();
        assert!(store.read(LEGACY[1]).unwrap().is_none());
        assert!(keys.read(LEGACY[1]).unwrap().is_none());
        assert_eq!(keys.read(LEGACY[4]).unwrap().unwrap().secret(), b"123:token");
    }

    #[test]
    fn a_damaged_vault_is_not_replaced() {
        let store = Store::memory();
        store.write(VAULT, ACCOUNT, b"not json").unwrap();
        let keys = Credentials::over(store.clone());
        assert!(keys.read(LEGACY[0]).is_err());
        assert!(keys.write(LEGACY[0], "x", b"sk").is_err());
        assert_eq!(store.read(VAULT).unwrap().unwrap().secret(), b"not json");
    }
}
