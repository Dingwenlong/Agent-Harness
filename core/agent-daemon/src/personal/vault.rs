//! Private Windows personal profile. The only public inputs used in paths are
//! opaque 128-bit slot IDs. Keep the lock alive for this profile's lifetime.
mod core;
pub(crate) mod secure;
pub(crate) use secure::prepare_tasks;
pub(super) use secure::project_file;

use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

type Outcome<T> = Result<T, &'static str>;
const FAIL: &str = "ERR_PLAN_VAULT";
const UNBOUND: &str = "ERR_PROFILE_UNBOUND";
const INDEX: &str = "profiles.index";
const LOCK: &str = "profile.lock";
const CANDIDATE: &str = "vault-candidate.item";
const RECOVERY: &str = "vault-previous.item";
const MAX: u64 = 1_048_576;

pub struct Vault {
    root: PathBuf,
    directory: File,
    _exclusive: File,
    writer: Mutex<()>,
    blocked: AtomicBool,
}

fn check_id(id: &str) -> Outcome<()> {
    if !(1..=96).contains(&id.len())
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(UNBOUND);
    }
    Ok(())
}
fn slot(id: &str) -> Outcome<String> {
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(FAIL);
    }
    Ok(format!("slot-{id}.bin"))
}
fn slot_id(name: &str) -> Outcome<&str> {
    let id = name
        .strip_prefix("slot-")
        .and_then(|s| s.strip_suffix(".bin"))
        .ok_or(FAIL)?;
    if slot(id)? != name {
        return Err(FAIL);
    }
    Ok(id)
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn entropy(root_id: &str, name: &str) -> String {
    format!("Centaurus/1/{root_id}/{name}")
}

fn bytes(path: &Path) -> Outcome<Option<Vec<u8>>> {
    let Some(file) = secure::existing(path)? else {
        return Ok(None);
    };
    let mut input = Vec::new();
    file.take(MAX + 1)
        .read_to_end(&mut input)
        .map_err(|_| FAIL)?;
    if input.is_empty() || input.len() as u64 > MAX {
        return Err(FAIL);
    }
    Ok(Some(input))
}
fn write_new(path: &Path, bytes: &[u8]) -> Outcome<()> {
    let mut f = secure::create(path)?;
    f.write_all(bytes).map_err(|_| FAIL)?;
    f.sync_all().map_err(|_| FAIL)
}
fn decrypt(root: &Path, identity: &str, physical: &str, logical: &str) -> Outcome<Option<Vec<u8>>> {
    bytes(&root.join(physical))?
        .map(|input| secure::dpapi(&input, entropy(identity, logical).as_bytes(), false))
        .transpose()
}

impl Vault {
    pub fn open() -> Outcome<Self> {
        Self::open_at(secure::location()?)
    }
    #[cfg(test)]
    pub fn open_test(root: &Path) -> Outcome<Self> {
        test_root(root)?;
        Self::open_at(root.to_path_buf())
    }
    fn open_at(root: PathBuf) -> Outcome<Self> {
        let directory = secure::root(&root, true)?;
        let lock = secure::lock(&root.join(LOCK))?;
        let v = Self {
            root,
            directory,
            _exclusive: lock,
            writer: Mutex::new(()),
            blocked: AtomicBool::new(false),
        };
        // Do not restore a stale index after a crash. The durable target wins.
        // A missing authoritative file alongside a recovery copy is ambiguous.
        if secure::existing(&v.root.join(RECOVERY))?.is_some() {
            let current = Zeroizing::new(v.read(INDEX)?.ok_or(UNBOUND)?);
            v.verify(INDEX, INDEX, &digest(&current))?;
            secure::remove(&v.root.join(RECOVERY))?;
        }
        secure::remove(&v.root.join(CANDIDATE))?;
        Ok(v)
    }
    pub fn root_identity(&self) -> Outcome<String> {
        let pinned = secure::file_id(&self.directory)?;
        if self.blocked.load(Ordering::Acquire)
            || secure::file_id(&secure::root(&self.root, false)?)? != pinned
        {
            return Err(FAIL);
        }
        Ok(pinned)
    }
    fn read(&self, name: &str) -> Outcome<Option<Vec<u8>>> {
        decrypt(&self.root, &self.root_identity()?, name, name)
    }
    pub fn load_index(&self) -> Outcome<Option<Vec<u8>>> {
        let current = self.read(INDEX)?;
        if current.is_none() {
            for entry in fs::read_dir(&self.root).map_err(|_| FAIL)? {
                if entry.map_err(|_| FAIL)?.file_name() != LOCK {
                    return Err(UNBOUND);
                }
            }
        }
        Ok(current)
    }
    pub fn save_index(&self, value: &[u8]) -> Outcome<()> {
        self.store(INDEX, value, true)
    }
    pub fn load_slot(&self, id: &str) -> Outcome<Vec<u8>> {
        self.read(&slot(id)?)?.ok_or(FAIL)
    }
    pub fn save_slot(&self, id: &str, value: &[u8]) -> Outcome<()> {
        self.store(&slot(id)?, value, false)
    }
    pub fn remove_slot(&self, id: &str) -> Outcome<()> {
        let _lock = self.writer.lock().map_err(|_| FAIL)?;
        self.root_identity()?;
        secure::remove(&self.root.join(slot(id)?))
    }
    pub fn slots(&self) -> Outcome<Vec<String>> {
        self.root_identity()?;
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.root).map_err(|_| FAIL)? {
            let name = entry
                .map_err(|_| FAIL)?
                .file_name()
                .into_string()
                .map_err(|_| FAIL)?;
            if name.starts_with("slot-") {
                ids.push(slot_id(&name)?.to_owned());
            }
        }
        Ok(ids)
    }

    fn store(&self, name: &str, plain: &[u8], replace: bool) -> Outcome<()> {
        let _lock = self.writer.lock().map_err(|_| FAIL)?;
        if plain.is_empty() || plain.len() as u64 > MAX / 2 {
            return Err(FAIL);
        }
        let root_id = self.root_identity()?;
        let sealed = secure::dpapi(plain, entropy(&root_id, name).as_bytes(), true)?;
        let destination = self.root.join(name);
        let stage = self.root.join(CANDIDATE);
        let previous = self.root.join(RECOVERY);
        let old = if replace {
            self.load_index()?
        } else {
            if secure::existing(&destination)?.is_some() {
                return Err(FAIL);
            }
            None
        };
        let old = old.map(Zeroizing::new);
        let hash = digest(plain);
        let result = (|| {
            if let Some(ref value) = old {
                let original = bytes(&destination)?.ok_or(FAIL)?;
                write_new(&previous, &original)?;
                let restored =
                    Zeroizing::new(decrypt(&self.root, &root_id, RECOVERY, name)?.ok_or(FAIL)?);
                if *restored != **value {
                    return Err(FAIL);
                }
            }
            write_new(&stage, &sealed)?;
            self.verify(CANDIDATE, name, &hash)?;
            secure::publish(&stage, &destination, old.is_some())?;
            if self.verify(name, name, &hash).is_err() {
                // The caller must reopen and reconcile. An old slot may already
                // have been rotated or revoked remotely: never re-enable it here.
                self.blocked.store(true, Ordering::Release);
                return Err(FAIL);
            }
            Ok(())
        })();
        if !self.blocked.load(Ordering::Acquire)
            && (secure::remove(&stage).is_err() || secure::remove(&previous).is_err())
        {
            self.blocked.store(true, Ordering::Release);
            return Err(FAIL);
        }
        result
    }

    fn verify(&self, physical: &str, logical: &str, hash: &str) -> Outcome<()> {
        let mut command = Command::new(std::env::current_exe().map_err(|_| FAIL)?);
        #[cfg(not(test))]
        command.arg("personal-vault-check");
        #[cfg(test)]
        command
            .args([
                "--exact",
                "--nocapture",
                "personal::vault::tests::vault_verifier",
            ])
            .env("CENTAURUS_TEST_VAULT_WORKER", "1");
        // Send only an object selector and verifier via the private pipe.
        let body = json!([self.root, self.root_identity()?, physical, logical, hash]).to_string();
        if body.len() > 4096 {
            return Err(FAIL);
        }
        let mut child = command
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| FAIL)?;
        let limit = Instant::now() + Duration::from_secs(15);
        if child
            .stdin
            .take()
            .is_some_and(|mut pipe| pipe.write_all(body.as_bytes()).is_ok())
        {
            while Instant::now() < limit {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        let mut out = String::new();
                        child
                            .stdout
                            .take()
                            .ok_or(FAIL)?
                            .take(4096)
                            .read_to_string(&mut out)
                            .map_err(|_| FAIL)?;
                        if status.success() && out.lines().any(|s| s == "confirmed-v1") {
                            return Ok(());
                        }
                        return Err(FAIL);
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(8)),
                    Err(_) => break,
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        Err(FAIL)
    }
}

#[cfg(test)]
fn test_root(root: &Path) -> Outcome<()> {
    if root.parent() != Some(std::env::temp_dir().as_path()) {
        return Err(FAIL);
    }
    check_id(root.file_name().and_then(|s| s.to_str()).ok_or(FAIL)?)
}

fn worker() -> Outcome<()> {
    let mut input = Vec::new();
    std::io::stdin()
        .take(4097)
        .read_to_end(&mut input)
        .map_err(|_| FAIL)?;
    if input.len() > 4096 {
        return Err(FAIL);
    }
    let (root, id, physical, logical, hash): (PathBuf, String, String, String, String) =
        serde_json::from_slice(&input).map_err(|_| FAIL)?;
    #[cfg(not(test))]
    if root != secure::location()? {
        return Err(FAIL);
    }
    #[cfg(test)]
    test_root(&root)?;
    if logical != INDEX {
        slot_id(&logical)?;
    }
    if physical != logical && physical != CANDIDATE {
        return Err(FAIL);
    }
    let directory = secure::root(&root, false)?;
    if secure::file_id(&directory)? != id {
        return Err(FAIL);
    }
    let value = Zeroizing::new(decrypt(&root, &id, &physical, &logical)?.ok_or(FAIL)?);
    if digest(&value) != hash {
        return Err(FAIL);
    }
    Ok(())
}

/// Dedicated process entry point. Never open the desktop, launch auth or
/// participate in normal RPC on this path. No plaintext leaves this process.
pub fn verify_worker() -> bool {
    worker().is_ok() && writeln!(std::io::stdout(), "confirmed-v1").is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn vault_verifier() {
        if std::env::var_os("CENTAURUS_TEST_VAULT_WORKER").is_some() {
            assert!(verify_worker());
        }
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!(
                    "vault-{}-{}",
                    std::process::id(),
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                )))
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            test_root(&self.0).unwrap();
            if let Ok(items) = fs::read_dir(&self.0) {
                for entry in items {
                    fs::remove_file(entry.unwrap().path()).unwrap();
                }
                fs::remove_dir(&self.0).unwrap();
            }
        }
    }

    const ID: &str = "abcdabcdabcdabcdabcdabcdabcdabcd";
    const OTHER: &str = "efabefabefabefabefabefabefabefab";
    #[test]
    fn isolated_roundtrip_lock_and_slot_substitution() {
        let temp = Temp::new();
        let v = Vault::open_test(&temp.0).unwrap();
        assert!(Vault::open_test(&temp.0).is_err());
        assert!(v.load_index().unwrap().is_none());
        v.save_index(b"first").unwrap();
        v.save_index(b"second").unwrap();
        v.save_slot(ID, b"synthetic-sensitive").unwrap();
        assert!(v.save_slot(ID, b"change").is_err());
        assert!(v.save_slot("../other", b"synthetic").is_err());
        assert_eq!(v.load_slot(ID).unwrap(), b"synthetic-sensitive");
        assert_eq!(v.slots().unwrap(), vec![ID.to_owned()]);
        assert!(!bytes(&temp.0.join(slot(ID).unwrap()))
            .unwrap()
            .unwrap()
            .windows(19)
            .any(|b| b == b"synthetic-sensitive"));
        let source = temp.0.join(slot(ID).unwrap());
        let alternate = temp.0.join(slot(OTHER).unwrap());
        fs::hard_link(&source, &alternate).unwrap();
        assert!(v.load_slot(ID).is_err());
        fs::remove_file(&alternate).unwrap();
        fs::rename(&source, &alternate).unwrap();
        assert!(v.load_slot(OTHER).is_err());
        v.remove_slot(OTHER).unwrap();
        v.remove_slot(OTHER).unwrap();
        drop(v);
        let v = Vault::open_test(&temp.0).unwrap();
        assert_eq!(v.load_index().unwrap().unwrap(), b"second");
        fs::write(temp.0.join(INDEX), b"corrupt").unwrap();
        assert!(v.load_index().is_err());
        assert!(v.save_index(b"overwrite").is_err());
    }
    #[test]
    fn interrupted_index_writes_cannot_resurrect_an_old_binding() {
        let temp = Temp::new();
        let v = Vault::open_test(&temp.0).unwrap();
        v.save_index(b"before").unwrap();
        let old = bytes(&temp.0.join(INDEX)).unwrap().unwrap();
        v.save_index(b"disabled").unwrap();
        drop(v);
        write_new(&temp.0.join(RECOVERY), &old).unwrap();
        write_new(&temp.0.join(CANDIDATE), &old).unwrap();
        let reopened = Vault::open_test(&temp.0).unwrap();
        assert_eq!(reopened.load_index().unwrap().unwrap(), b"disabled");
        assert!(!temp.0.join(CANDIDATE).exists());
        assert!(!temp.0.join(RECOVERY).exists());
        drop(reopened);
        write_new(&temp.0.join(RECOVERY), &old).unwrap();
        fs::remove_file(temp.0.join(INDEX)).unwrap();
        assert!(Vault::open_test(&temp.0).is_err());
    }

    #[test]
    fn personal_core_checks_file_identity_owner_and_schema() {
        let temp = Temp::new();
        let v = Vault::open_test(&temp.0).unwrap();
        v.save_index(b"intent").unwrap();
        let key = v.ensure_core("owner", "init", None).unwrap();
        assert_eq!(v.ensure_core("owner", "init", Some(&key)).unwrap(), key);
        assert!(v.ensure_core("foreign", "init", Some(&key)).is_err());
        assert!(v.ensure_core("owner", "other", Some(&key)).is_err());
        assert!(v.ensure_core("owner", "init", Some("wrong")).is_err());
        v.with_core("owner", "init", &key, |db| {
            db.execute_batch("DROP TRIGGER personal_home_keep;")
                .unwrap();
            Ok(())
        })
        .unwrap();
        assert!(v.ensure_core("owner", "init", Some(&key)).is_err());
        fs::remove_file(temp.0.join("agent_local.db")).unwrap();
        assert!(v.ensure_core("owner", "init", Some(&key)).is_err());
        assert!(!temp.0.join("agent_local.db").exists());
    }
}
